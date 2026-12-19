//! One request's speech as it plays: the sentences ("pieces") generated so
//! far, a cursor that seek and previous/next move, and a rodio `Source` that
//! reads from it.
//!
//! Pieces are generated at the chosen speed, as Parrot always has. Changing
//! the speed discards them and regenerates from the current piece. Pieces
//! stay in memory, so going back to an earlier sentence replays it without
//! generating it again.

use std::num::NonZero;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::Duration;

use rodio::Source;

/// Samples crossfaded where one piece joins the next (10 ms at 24 kHz).
/// Matches the crossfade the Kokoro model uses between its sub-chunks
/// (`model_families/kokoro/model.rs`).
pub const CROSSFADE_SAMPLES: usize = 240;

/// Samples the source copies out of the timeline per lock.
const READ_BLOCK: usize = 240;

/// Seconds of audio per character at 1x, for pieces not generated yet
/// before any piece has been measured.
const FALLBACK_SECS_PER_CHAR: f32 = 0.072;

/// "Previous" restarts the current sentence when it has played longer than this.
pub const RESTART_THRESHOLD_SECS: f32 = 2.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cursor {
    /// The piece being played; `pieces.len()` once playback has ended.
    pub piece: usize,
    /// Samples of `piece` already played.
    pub offset: usize,
    /// The piece was entered from the previous one, so its first samples are
    /// crossfaded with that piece's tail.
    pub blend: bool,
}

/// What one read from the timeline produced.
#[derive(Debug, PartialEq, Eq)]
pub enum Read {
    Samples,
    /// The piece to play next isn't generated yet.
    Waiting,
    Ended,
}

/// Where playback is, in seconds of audio at the current speed.
#[derive(Clone, Debug, PartialEq)]
pub struct Position {
    pub played: f32,
    /// End of the generated audio from the cursor onward.
    pub buffered: f32,
    /// Estimated length, exact once every piece is generated.
    pub total: f32,
    pub total_exact: bool,
    pub piece: usize,
    pub pieces: usize,
    /// The current piece is not generated yet.
    pub preparing: bool,
}

pub struct Timeline {
    pub texts: Vec<String>,
    pub pieces: Vec<Option<Vec<f32>>>,
    pub cursor: Cursor,
    pub sample_rate: u32,
    pub speed: f32,
    /// Bumped by a speed change: a piece generated for an older epoch is dropped.
    pub epoch: u64,
    /// Set when generation failed.
    pub error: Option<String>,
    /// Set when the request is over, to stop the generator.
    pub closed: bool,
}

impl Timeline {
    pub fn new(texts: Vec<String>, speed: f32, sample_rate: u32) -> Self {
        let pieces = vec![None; texts.len()];
        Self {
            texts,
            pieces,
            cursor: Cursor::default(),
            sample_rate,
            speed,
            epoch: 0,
            error: None,
            closed: false,
        }
    }

    /// Samples of `index` that play before the next piece takes over: all of
    /// the last piece, the rest up to the tail crossfaded into the next one.
    fn play_end(&self, index: usize) -> usize {
        let len = self.pieces[index].as_ref().map_or(0, Vec::len);
        if index + 1 < self.pieces.len() {
            len.saturating_sub(CROSSFADE_SAMPLES)
        } else {
            len
        }
    }

    /// Copies up to `max` samples from the cursor into `out` (cleared first)
    /// and advances the cursor.
    pub fn read(&mut self, out: &mut Vec<f32>, max: usize) -> Read {
        out.clear();
        let partial = |out: &Vec<f32>, otherwise: Read| {
            if out.is_empty() {
                otherwise
            } else {
                Read::Samples
            }
        };
        while out.len() < max {
            let Cursor {
                piece,
                offset,
                blend,
            } = self.cursor;
            if piece >= self.pieces.len() {
                return partial(out, Read::Ended);
            }
            let Some(current) = self.pieces[piece].as_ref() else {
                return partial(out, Read::Waiting);
            };

            if blend {
                let tail = piece
                    .checked_sub(1)
                    .and_then(|prev| Some((prev, self.pieces[prev].as_ref()?)))
                    .map(|(prev, samples)| &samples[self.play_end(prev).min(samples.len())..])
                    .unwrap_or(&[]);
                let blend_len = tail.len().min(current.len());
                if offset < blend_len {
                    let t = (offset + 1) as f32 / (blend_len + 1) as f32;
                    out.push(tail[offset] * (1.0 - t) + current[offset] * t);
                    self.cursor.offset += 1;
                    continue;
                }
            }

            let end = self.play_end(piece);
            if offset < end {
                let take = (end - offset).min(max - out.len());
                out.extend_from_slice(&current[offset..offset + take]);
                self.cursor.offset += take;
                continue;
            }

            let next = piece + 1;
            if next < self.pieces.len() && self.pieces[next].is_none() {
                return partial(out, Read::Waiting);
            }
            self.cursor = Cursor {
                piece: next,
                offset: 0,
                blend: true,
            };
        }
        Read::Samples
    }

    /// Samples per character, measured on the generated pieces.
    fn samples_per_char(&self) -> f32 {
        let (samples, chars) = self
            .pieces
            .iter()
            .zip(&self.texts)
            .filter_map(|(piece, text)| Some((piece.as_ref()?.len(), text.chars().count())))
            .fold((0, 0), |(s, c), (ps, pc)| (s + ps, c + pc));
        if samples > 0 && chars > 0 {
            samples as f32 / chars as f32
        } else {
            FALLBACK_SECS_PER_CHAR * self.sample_rate as f32 / self.speed.max(0.1)
        }
    }

    /// Length of each piece on the timeline in samples, estimated for pieces
    /// not generated yet.
    fn lengths(&self) -> Vec<f32> {
        let per_char = self.samples_per_char();
        (0..self.pieces.len())
            .map(|i| match self.pieces[i] {
                Some(_) => self.play_end(i) as f32,
                None => {
                    let estimate = self.texts[i].chars().count() as f32 * per_char;
                    if i + 1 < self.pieces.len() {
                        (estimate - CROSSFADE_SAMPLES as f32).max(0.0)
                    } else {
                        estimate
                    }
                }
            })
            .collect()
    }

    /// Start of each piece in seconds, plus the total length as the last entry.
    fn starts(&self) -> Vec<f32> {
        let rate = self.sample_rate as f32;
        let mut at = 0.0;
        let mut starts = vec![0.0];
        for len in self.lengths() {
            at += len / rate;
            starts.push(at);
        }
        starts
    }

    pub fn position(&self) -> Position {
        let starts = self.starts();
        let count = self.pieces.len();
        let total = starts[count];
        let piece = self.cursor.piece.min(count);
        let played = if piece >= count {
            total
        } else {
            (starts[piece] + self.cursor.offset as f32 / self.sample_rate as f32)
                .min(starts[piece + 1].max(starts[piece]))
        };
        let mut buffered_to = piece;
        while buffered_to < count && self.pieces[buffered_to].is_some() {
            buffered_to += 1;
        }
        Position {
            played,
            buffered: starts[buffered_to].max(played),
            total,
            total_exact: self.pieces.iter().all(Option::is_some),
            piece: piece.min(count.saturating_sub(1)),
            pieces: count,
            preparing: piece < count && self.pieces[piece].is_none(),
        }
    }

    /// Seconds of the current piece already played.
    fn played_in_piece(&self) -> f32 {
        self.cursor.offset as f32 / self.sample_rate as f32
    }

    /// The piece playing at `secs` on the timeline.
    pub fn piece_at(&self, secs: f32) -> usize {
        let starts = self.starts();
        let count = self.pieces.len();
        (0..count)
            .rev()
            .find(|&i| secs >= starts[i])
            .unwrap_or(0)
            .min(count.saturating_sub(1))
    }

    /// Restarts playback at the start of `index`.
    pub fn seek_to_piece(&mut self, index: usize) {
        let index = index.min(self.pieces.len().saturating_sub(1));
        self.cursor = Cursor {
            piece: index,
            offset: 0,
            blend: false,
        };
    }

    /// The piece previous/next moves to: previous restarts the current piece
    /// when more than `RESTART_THRESHOLD_SECS` of it has played. `None` when
    /// there is nowhere to go.
    pub fn skip_target(&self, delta: i32) -> Option<usize> {
        let count = self.pieces.len();
        let piece = self.cursor.piece.min(count.saturating_sub(1));
        if delta < 0 {
            if self.played_in_piece() > RESTART_THRESHOLD_SECS || piece == 0 {
                Some(piece)
            } else {
                Some(piece - 1)
            }
        } else if delta > 0 && piece + 1 < count {
            Some(piece + 1)
        } else {
            None
        }
    }

    /// Discards the generated audio and restarts the current piece, to be
    /// generated again at `speed`.
    pub fn set_speed(&mut self, speed: f32) {
        self.speed = speed;
        self.epoch += 1;
        self.pieces.iter_mut().for_each(|piece| *piece = None);
        let current = self.cursor.piece;
        self.seek_to_piece(current);
    }

    /// The piece to generate next: the first missing one from the cursor on,
    /// then the earlier ones so the whole text ends up in history.
    pub fn next_to_generate(&self) -> Option<usize> {
        let from = self.cursor.piece.min(self.pieces.len());
        (from..self.pieces.len())
            .chain(0..from)
            .find(|&i| self.pieces[i].is_none())
    }

    /// Stores a generated piece unless the speed changed since it was started.
    pub fn store(&mut self, index: usize, epoch: u64, samples: Vec<f32>, sample_rate: u32) {
        if epoch == self.epoch && index < self.pieces.len() {
            self.sample_rate = sample_rate;
            self.pieces[index] = Some(samples);
        }
    }

    pub fn all_generated(&self) -> bool {
        self.pieces.iter().all(Option::is_some)
    }

    /// All pieces back to back, as history stores them, once all are generated.
    pub fn full_audio(&self) -> Option<Vec<f32>> {
        self.all_generated()
            .then(|| self.pieces.iter().flatten().flatten().copied().collect())
    }
}

/// A timeline shared by the source, the generator and the commands.
pub struct SharedTimeline {
    pub timeline: Mutex<Timeline>,
    /// Notified when a piece is stored, the cursor moves or the speed changes.
    pub changed: Condvar,
    /// Bumped on every jump of the cursor, so the source drops what it read ahead.
    jumps: AtomicU64,
}

impl SharedTimeline {
    pub fn new(timeline: Timeline) -> Self {
        Self {
            timeline: Mutex::new(timeline),
            changed: Condvar::new(),
            jumps: AtomicU64::new(0),
        }
    }

    pub fn lock(&self) -> std::sync::MutexGuard<'_, Timeline> {
        self.timeline.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Runs `f` on the timeline. When it returns true the cursor jumped, so
    /// the source drops the samples it read ahead.
    pub fn jump(&self, f: impl FnOnce(&mut Timeline) -> bool) {
        let mut timeline = self.lock();
        if f(&mut timeline) {
            self.jumps.fetch_add(1, Ordering::SeqCst);
        }
        drop(timeline);
        self.changed.notify_all();
    }
}

/// Plays a shared timeline, outputting silence while the piece it needs is
/// being generated. Ends when the cursor passes the last piece.
pub struct TimelineSource {
    shared: std::sync::Arc<SharedTimeline>,
    buffer: Vec<f32>,
    pos: usize,
    seen_jumps: u64,
    sample_rate: NonZero<u32>,
}

impl TimelineSource {
    pub fn new(shared: std::sync::Arc<SharedTimeline>) -> Self {
        let sample_rate = NonZero::new(shared.lock().sample_rate).unwrap_or(NonZero::<u32>::MIN);
        let seen_jumps = shared.jumps.load(Ordering::SeqCst);
        Self {
            shared,
            buffer: Vec::with_capacity(READ_BLOCK),
            pos: 0,
            seen_jumps,
            sample_rate,
        }
    }
}

impl Iterator for TimelineSource {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.shared.jumps.load(Ordering::SeqCst) != self.seen_jumps {
            self.buffer.clear();
            self.pos = 0;
        }
        if self.pos >= self.buffer.len() {
            let mut timeline = self.shared.lock();
            self.seen_jumps = self.shared.jumps.load(Ordering::SeqCst);
            match timeline.read(&mut self.buffer, READ_BLOCK) {
                Read::Ended => return None,
                Read::Waiting => self.buffer.resize(READ_BLOCK, 0.0),
                Read::Samples => {}
            }
            self.pos = 0;
        }
        let sample = self.buffer[self.pos];
        self.pos += 1;
        Some(sample)
    }
}

impl Source for TimelineSource {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> NonZero<u16> {
        NonZero::<u16>::MIN
    }

    fn sample_rate(&self) -> NonZero<u32> {
        self.sample_rate
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

/// Which caption page of a piece shows when `fraction` of it has played,
/// each page getting its share of the audio by character count.
pub fn caption_index(captions: &[String], fraction: f32) -> usize {
    let total = captions.iter().map(|c| c.chars().count()).sum::<usize>() as f32;
    if total == 0.0 {
        return 0;
    }
    let mut chars_so_far = 0;
    for (i, caption) in captions.iter().enumerate() {
        chars_so_far += caption.chars().count();
        if fraction < chars_so_far as f32 / total {
            return i;
        }
    }
    captions.len().saturating_sub(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 1000;

    fn timeline(lens: &[usize]) -> Timeline {
        let texts = lens.iter().map(|_| "abcd".to_string()).collect();
        let mut timeline = Timeline::new(texts, 1.0, RATE);
        for (i, &len) in lens.iter().enumerate() {
            timeline.store(i, 0, vec![(i + 1) as f32; len], RATE);
        }
        timeline
    }

    fn read_all(timeline: &mut Timeline) -> Vec<f32> {
        let mut all = Vec::new();
        let mut out = Vec::new();
        while timeline.read(&mut out, 100) == Read::Samples {
            all.extend_from_slice(&out);
        }
        all
    }

    #[test]
    fn plays_pieces_back_to_back_with_one_crossfade_per_join() {
        let mut t = timeline(&[1000, 1000, 1000]);
        let audio = read_all(&mut t);
        assert_eq!(audio.len(), 3000 - 2 * CROSSFADE_SAMPLES);
        assert_eq!(audio[0], 1.0);
        // Inside the first crossfade, between the two pieces' values.
        let join = 1000 - CROSSFADE_SAMPLES;
        assert!(audio[join + CROSSFADE_SAMPLES / 2] > 1.0);
        assert!(audio[join + CROSSFADE_SAMPLES / 2] < 2.0);
        assert_eq!(*audio.last().unwrap(), 3.0);
        assert_eq!(t.read(&mut Vec::new(), 10), Read::Ended);
    }

    #[test]
    fn waits_for_a_piece_that_is_not_generated() {
        let mut t = Timeline::new(vec!["a".into(), "b".into()], 1.0, RATE);
        t.store(0, 0, vec![1.0; 500], RATE);
        let mut out = Vec::new();
        let mut played = 0;
        loop {
            match t.read(&mut out, 100) {
                Read::Samples => played += out.len(),
                Read::Waiting => break,
                Read::Ended => panic!("ended before the second piece"),
            }
        }
        // The tail is held back to crossfade into the missing piece.
        assert_eq!(played, 500 - CROSSFADE_SAMPLES);
        t.store(1, 0, vec![2.0; 500], RATE);
        assert_eq!(read_all(&mut t).len(), 500);
    }

    #[test]
    fn position_counts_played_buffered_and_estimated_audio() {
        let mut t = Timeline::new(vec!["abcd".into(); 3], 1.0, RATE);
        t.store(0, 0, vec![0.0; 2000], RATE);
        let mut out = Vec::new();
        t.read(&mut out, 500);
        let p = t.position();
        assert_eq!(p.played, 0.5);
        assert_eq!(p.piece, 0);
        assert_eq!(p.pieces, 3);
        assert!(!p.preparing);
        assert!(!p.total_exact);
        // Only the first piece is generated: buffered ends where it hands over.
        let first = (2000 - CROSSFADE_SAMPLES) as f32 / RATE as f32;
        assert!((p.buffered - first).abs() < 1e-4);
        // The others are estimated at the measured 500 samples per character.
        assert!(p.total > 5.0 && p.total < 6.0, "{}", p.total);

        t.store(1, 0, vec![0.0; 1000], RATE);
        t.store(2, 0, vec![0.0; 1000], RATE);
        let p = t.position();
        assert!(p.total_exact);
        let exact = (4000 - 2 * CROSSFADE_SAMPLES) as f32 / RATE as f32;
        assert!((p.total - exact).abs() < 1e-4);
        assert!((p.buffered - exact).abs() < 1e-4);
    }

    #[test]
    fn previous_restarts_the_piece_after_two_seconds() {
        let mut t = timeline(&[5000, 5000, 5000]);
        t.seek_to_piece(1);
        let mut out = Vec::new();
        t.read(&mut out, 1000);
        assert_eq!(t.skip_target(-1), Some(0));
        t.read(&mut out, 1500);
        assert_eq!(t.skip_target(-1), Some(1));
        assert_eq!(t.skip_target(1), Some(2));
        t.seek_to_piece(2);
        assert_eq!(t.skip_target(1), None);
        t.seek_to_piece(0);
        assert_eq!(t.skip_target(-1), Some(0));
    }

    #[test]
    fn seek_restarts_a_piece_without_crossfading_into_it() {
        let mut t = timeline(&[1000, 1000]);
        t.seek_to_piece(1);
        let audio = read_all(&mut t);
        assert_eq!(audio, vec![2.0; 1000]);
    }

    #[test]
    fn finds_the_piece_at_a_time() {
        let t = timeline(&[1240, 1240, 1000]);
        assert_eq!(t.piece_at(0.0), 0);
        assert_eq!(t.piece_at(0.99), 0);
        assert_eq!(t.piece_at(1.0), 1);
        assert_eq!(t.piece_at(2.5), 2);
        assert_eq!(t.piece_at(99.0), 2);
    }

    #[test]
    fn speed_change_discards_audio_and_restarts_the_current_piece() {
        let mut t = timeline(&[1000, 1000, 1000]);
        t.seek_to_piece(1);
        t.read(&mut Vec::new(), 300);
        t.set_speed(1.5);
        assert_eq!(t.cursor.piece, 1);
        assert_eq!(t.cursor.offset, 0);
        assert!(t.position().preparing);
        assert_eq!(t.next_to_generate(), Some(1));
        // A piece generated at the old speed is dropped.
        t.store(1, 0, vec![9.0; 10], RATE);
        assert!(t.pieces[1].is_none());
        t.store(1, 1, vec![9.0; 10], RATE);
        assert_eq!(t.next_to_generate(), Some(2));
        t.store(2, 1, vec![9.0; 10], RATE);
        assert_eq!(t.next_to_generate(), Some(0));
    }

    #[test]
    fn full_audio_needs_every_piece() {
        let mut t = Timeline::new(vec!["a".into(), "b".into()], 1.0, RATE);
        t.store(0, 0, vec![1.0; 3], RATE);
        assert_eq!(t.full_audio(), None);
        t.store(1, 0, vec![2.0; 2], RATE);
        assert_eq!(t.full_audio(), Some(vec![1.0, 1.0, 1.0, 2.0, 2.0]));
    }

    #[test]
    fn source_outputs_silence_while_waiting_and_ends_after_the_last_piece() {
        let shared = std::sync::Arc::new(SharedTimeline::new(Timeline::new(
            vec!["a".into()],
            1.0,
            RATE,
        )));
        let mut source = TimelineSource::new(shared.clone());
        assert_eq!(source.next(), Some(0.0));
        shared.jump(|t| {
            t.store(0, 0, vec![0.5; 10], RATE);
            true
        });
        let rest: Vec<f32> = source.collect();
        assert_eq!(rest, vec![0.5; 10]);
    }

    #[test]
    fn caption_follows_the_share_of_characters() {
        let captions = vec!["aaaa".to_string(), "bb".to_string(), "cc".to_string()];
        assert_eq!(caption_index(&captions, 0.0), 0);
        assert_eq!(caption_index(&captions, 0.49), 0);
        assert_eq!(caption_index(&captions, 0.5), 1);
        assert_eq!(caption_index(&captions, 0.8), 2);
        assert_eq!(caption_index(&captions, 1.0), 2);
        assert_eq!(caption_index(&[], 0.5), 0);
    }
}
