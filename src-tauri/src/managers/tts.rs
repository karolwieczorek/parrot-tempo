use crate::model_families::kokoro::phonemizer::voice_lang;
use crate::model_families::{self, LoadContext, SpeechEngine};
use anyhow::{anyhow, Result};
use cpal::traits::{DeviceTrait, HostTrait};
use log::{debug, error, info};
use rodio::{DeviceSinkBuilder, MixerDeviceSink, Player};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Condvar, Mutex, TryLockError};
use std::thread;
use std::time::{Duration, Instant, SystemTime};
use tauri::{AppHandle, Emitter, Manager};

use crate::managers::history::HistoryManager;
use crate::managers::model::{EngineType, ModelManager};
use crate::managers::playback::{caption_index, SharedTimeline, Timeline, TimelineSource};
use crate::overlay::{
    emit_overlay_progress, hide_speaking_overlay, show_overlay_caption, show_speaking_overlay,
};
use crate::settings::{get_settings, AppSettings, ModelUnloadTimeout};
use crate::text_normalization::normalize_text_for_tts;

/// The built-in default model.
pub const MODEL_ID: &str = "kokoro";
const ENGINE_LOCK_POLL_INTERVAL: Duration = Duration::from_millis(2);

#[derive(Clone, Debug, Serialize)]
pub struct ModelStateEvent {
    pub event_type: String,
    pub error: Option<String>,
}

/// Tells the frontend the model started loading, loaded, failed or unloaded.
fn emit_model_state(app: &AppHandle, event_type: &str, error: Option<String>) {
    let _ = app.emit(
        "model-state-changed",
        ModelStateEvent {
            event_type: event_type.to_string(),
            error,
        },
    );
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TtsLifecycleState {
    Idle = 0,
    Processing = 1,
    Speaking = 2,
    Paused = 3,
}

/// What speech is doing, as other modules see it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadingPhase {
    Idle,
    Preparing,
    Speaking,
    Paused,
}

struct ActiveSink {
    request_id: u64,
    sink: Arc<Player>,
}

pub struct TTSManager {
    engine: Arc<Mutex<Option<TtsEngine>>>,
    loaded_model_id: Arc<Mutex<Option<String>>>,
    /// The voices of the model that loaded last, kept after it unloads.
    known_voices: Arc<Mutex<Vec<String>>>,
    /// The text read last, for reading it again.
    last_text: Mutex<Option<String>>,
    app_handle: AppHandle,
    model_manager: Arc<ModelManager>,
    is_loading: Arc<Mutex<bool>>,
    loading_condvar: Arc<Condvar>,
    generation: Arc<AtomicU64>,
    active_request: Arc<AtomicU64>,
    lifecycle_state: Arc<AtomicU8>,
    current_sink: Arc<Mutex<Option<ActiveSink>>>,
    current_playback: Arc<Mutex<Option<ActivePlayback>>>,
    last_activity: Arc<AtomicU64>,
    shutdown_signal: Arc<AtomicBool>,
    espeak_ng_path: Option<PathBuf>,
    espeak_ng_data_path: Option<PathBuf>,
}

impl Drop for TTSManager {
    fn drop(&mut self) {
        self.shutdown_signal.store(true, Ordering::Relaxed);
    }
}

impl TTSManager {
    pub fn new(
        app_handle: &AppHandle,
        model_manager: Arc<ModelManager>,
        espeak_paths: (Option<PathBuf>, Option<PathBuf>),
    ) -> Result<Self> {
        let engine = Arc::new(Mutex::new(None));
        let is_loading = Arc::new(Mutex::new(false));
        let loading_condvar = Arc::new(Condvar::new());
        let generation = Arc::new(AtomicU64::new(0));
        let active_request = Arc::new(AtomicU64::new(0));
        let lifecycle_state = Arc::new(AtomicU8::new(TtsLifecycleState::Idle as u8));
        let current_sink = Arc::new(Mutex::new(None));
        let last_activity = Arc::new(AtomicU64::new(now_ms()));
        let shutdown_signal = Arc::new(AtomicBool::new(false));
        let loaded_model_id = Arc::new(Mutex::new(None));

        // Spawn idle watcher thread
        {
            let engine_clone = Arc::clone(&engine);
            let loaded_model_id_clone = Arc::clone(&loaded_model_id);
            let app_handle_clone = app_handle.clone();
            let last_activity_clone = Arc::clone(&last_activity);
            let shutdown_signal_clone = Arc::clone(&shutdown_signal);
            let active_request_clone = Arc::clone(&active_request);

            thread::spawn(move || {
                loop {
                    thread::sleep(Duration::from_secs(10));

                    if shutdown_signal_clone.load(Ordering::Relaxed) {
                        break;
                    }

                    // Speech in progress counts as activity, so the timeout runs from when
                    // speech last ended and a long read is never unloaded partway through.
                    if active_request_clone.load(Ordering::SeqCst) != 0 {
                        last_activity_clone.store(now_ms(), Ordering::Relaxed);
                        continue;
                    }

                    let settings = get_settings(&app_handle_clone);
                    let timeout_seconds = settings.model_unload_timeout.to_seconds();

                    if let Some(limit_seconds) = timeout_seconds {
                        // Immediate unloading happens when playback finishes or is cancelled
                        if settings.model_unload_timeout == ModelUnloadTimeout::Immediately {
                            continue;
                        }

                        let last = last_activity_clone.load(Ordering::Relaxed);
                        let now = now_ms();

                        if now.saturating_sub(last) > limit_seconds * 1000 {
                            let is_loaded = engine_is_loaded(&engine_clone);
                            if is_loaded {
                                *engine_clone.lock().unwrap() = None;
                                *loaded_model_id_clone.lock().unwrap() = None;
                                emit_model_state(&app_handle_clone, "unloaded", None);
                                info!("TTS model unloaded due to inactivity");
                            }
                        }
                    }
                }
                debug!("TTS idle watcher thread shutting down gracefully");
            });
        }

        Ok(Self {
            engine,
            loaded_model_id,
            known_voices: Arc::new(Mutex::new(Vec::new())),
            last_text: Mutex::new(None),
            app_handle: app_handle.clone(),
            model_manager,
            is_loading,
            loading_condvar,
            generation,
            active_request,
            lifecycle_state,
            current_sink,
            current_playback: Arc::new(Mutex::new(None)),
            last_activity,
            shutdown_signal,
            espeak_ng_path: espeak_paths.0,
            espeak_ng_data_path: espeak_paths.1,
        })
    }

    /// Begins a new TTS request when idle.
    /// If a request is already active, this toggles it off and returns `None`.
    pub fn begin_request_or_toggle_stop(&self) -> Option<u64> {
        if self.active_request.load(Ordering::SeqCst) != 0 {
            self.stop();
            return None;
        }

        let request_id = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        self.active_request.store(request_id, Ordering::SeqCst);
        self.set_lifecycle_state(TtsLifecycleState::Processing);
        // The Stop shortcut works from here on.
        crate::shortcut::reading_changed(&self.app_handle);
        Some(request_id)
    }

    pub fn is_request_active(&self, request_id: u64) -> bool {
        self.generation.load(Ordering::SeqCst) == request_id
            && self.active_request.load(Ordering::SeqCst) == request_id
    }

    pub fn stop_if_request_active(&self, request_id: u64) -> bool {
        let is_active_request = self.active_request.load(Ordering::SeqCst) == request_id;
        if !is_active_request {
            return false;
        }

        if self
            .generation
            .compare_exchange(
                request_id,
                request_id.wrapping_add(1),
                Ordering::SeqCst,
                Ordering::SeqCst,
            )
            .is_err()
        {
            return false;
        }

        clear_active_request_if_owned(&self.active_request, request_id);
        self.transition_to_idle_and_stop_sink();
        debug!("TTS playback stopped for request {}", request_id);
        true
    }

    /// Kick off model loading in the background. No-op if already loading or loaded.
    pub fn initiate_model_load(&self) {
        let mut is_loading = self.is_loading.lock().unwrap();
        if *is_loading || engine_is_loaded(&self.engine) {
            return;
        }
        *is_loading = true;

        let engine = Arc::clone(&self.engine);
        let is_loading_arc = Arc::clone(&self.is_loading);
        let condvar = Arc::clone(&self.loading_condvar);
        let app_handle = self.app_handle.clone();
        let model_manager = Arc::clone(&self.model_manager);
        let loaded_model_id = Arc::clone(&self.loaded_model_id);
        let known_voices = Arc::clone(&self.known_voices);
        let model_id = selected_model_id(&self.app_handle);
        let espeak_ng_path = self.espeak_ng_path.clone();
        let espeak_ng_data_path = self.espeak_ng_data_path.clone();

        thread::spawn(move || {
            // Resolve human-readable name from ModelManager; fall back to ID if missing.
            let model_info = model_manager.get_model_info(&model_id);
            let model_name = model_info
                .as_ref()
                .map(|info| info.name.clone())
                .unwrap_or_else(|| model_id.clone());
            let engine_type = model_info
                .as_ref()
                .map(|info| info.engine_type.clone())
                .unwrap_or(EngineType::Kokoro);

            let model_dir = match model_info
                .as_ref()
                .map(|info| model_manager.model_dir(info))
                .filter(|dir| dir.is_dir())
                .ok_or_else(|| format!("{model_name} isn't downloaded"))
            {
                Ok(dir) => dir,
                Err(e) => {
                    error!("{}", e);
                    let _ = app_handle.emit("tts-error", e.clone());
                    *is_loading_arc.lock().unwrap() = false;
                    condvar.notify_all();
                    return;
                }
            };

            info!("Loading {} model from {:?}", model_name, model_dir);
            emit_model_state(&app_handle, "loading_started", None);
            let load_result = model_families::family_for(&engine_type).load(&LoadContext {
                model_dir: &model_dir,
                espeak_bin: espeak_ng_path.clone(),
                espeak_data: espeak_ng_data_path.clone(),
            });

            let load_error = match load_result {
                Err(e) => {
                    let engine_error = format!(
                        "Failed to load {} from {}: {}",
                        model_name,
                        model_dir.display(),
                        e
                    );
                    error!("{}", engine_error);
                    *engine.lock().unwrap() = None;
                    *loaded_model_id.lock().unwrap() = None;
                    Some(engine_error)
                }
                Ok(mut loaded) => {
                    info!("Warming up {} pipeline (espeak-ng + ORT)...", model_name);
                    let warmup_voice = loaded.default_voice();
                    let _ = loaded.synthesize("Hello.", &warmup_voice, 1.0);
                    *known_voices.lock().unwrap() = tidy_voices(loaded.list_voices());
                    *engine.lock().unwrap() = Some(loaded);
                    *loaded_model_id.lock().unwrap() = Some(model_id.clone());
                    None
                }
            };

            if let Some(error_msg) = load_error {
                hide_speaking_overlay(&app_handle);
                emit_model_state(&app_handle, "loading_failed", Some(error_msg.clone()));
                let _ = app_handle.emit("tts-error", error_msg);
            } else {
                info!("{} model loaded successfully", model_name);
                emit_model_state(&app_handle, "loaded", None);
            }
            *is_loading_arc.lock().unwrap() = false;
            condvar.notify_all();
        });
    }

    /// Stop any in-progress TTS playback or processing.
    pub fn stop(&self) {
        let request_id = self.active_request.swap(0, Ordering::SeqCst);
        if request_id != 0 {
            self.generation.fetch_add(1, Ordering::SeqCst);
        }
        self.transition_to_idle_and_stop_sink();
        debug!("TTS playback stopped");
    }

    pub fn is_model_loaded(&self) -> bool {
        engine_is_loaded(&self.engine)
    }

    /// Whether a model is loaded, for the tray menu. Unlike
    /// `is_model_loaded` this stays true while a sentence is synthesized,
    /// when the engine is out of its slot.
    pub fn has_loaded_model(&self) -> bool {
        self.loaded_model_id
            .lock()
            .map(|id| id.is_some())
            .unwrap_or(false)
    }

    /// The voices of the model that loaded last, sorted. Empty until a model
    /// has loaded.
    pub fn known_voices(&self) -> Vec<String> {
        self.known_voices
            .lock()
            .map(|voices| voices.clone())
            .unwrap_or_default()
    }

    /// The text read last, even if its reading was stopped.
    pub fn last_text(&self) -> Option<String> {
        self.last_text.lock().ok()?.clone()
    }

    /// Sets the text "Read last text again" reads. Speaking sets it too.
    pub fn remember_text(&self, text: &str) {
        if let Ok(mut last_text) = self.last_text.lock() {
            *last_text = Some(text.to_string());
        }
        crate::tray_menu::refresh(&self.app_handle);
    }

    /// Returns all available Kokoro voices in sorted order.
    /// Triggers loading when needed and waits for the load cycle to finish.
    pub fn get_available_voices(&self) -> Result<Vec<String>> {
        if !self.is_model_loaded() {
            self.initiate_model_load();
            self.wait_for_pending_model_load()?;
        }

        if !engine_is_loaded(&self.engine) {
            return Err(anyhow!(
                "Kokoro model is not loaded. Install model files and try again."
            ));
        }

        let voices = collect_available_voices(&self.engine);

        if voices.is_empty() {
            return Err(anyhow!("No Kokoro voices were found in the loaded model."));
        }

        Ok(voices)
    }

    /// Returns the loaded model's id, `None` when nothing is loaded.
    pub fn get_current_model(&self) -> Option<String> {
        if self.is_model_loaded() {
            self.loaded_model_id.lock().unwrap().clone()
        } else {
            None
        }
    }

    /// Unload the engine from memory and emit a model-state-changed event.
    pub fn unload_model(&self) {
        *self.engine.lock().unwrap() = None;
        *self.loaded_model_id.lock().unwrap() = None;
        emit_model_state(&self.app_handle, "unloaded", None);
        info!("TTS model unloaded");
    }

    /// Unloads the model immediately if the ModelUnloadTimeout setting is set to Immediately.
    pub fn maybe_unload_immediately(&self, context: &str) {
        let settings = get_settings(&self.app_handle);
        if settings.model_unload_timeout == ModelUnloadTimeout::Immediately
            && self.is_model_loaded()
        {
            info!("Immediately unloading TTS model after {}", context);
            self.unload_model();
        }
    }

    /// Pause/resume active speech.
    /// Returns `true` when playback is paused, `false` when resumed.
    pub fn toggle_pause(&self) -> Result<bool> {
        let sink_guard = self.current_sink.lock().unwrap();
        let Some(active_sink) = sink_guard.as_ref() else {
            return Err(anyhow!("No active TTS playback"));
        };
        let player = &active_sink.sink;

        match self.current_lifecycle_state() {
            TtsLifecycleState::Speaking => {
                player.pause();
                self.set_lifecycle_state(TtsLifecycleState::Paused);
                Ok(true)
            }
            TtsLifecycleState::Paused => {
                player.play();
                self.set_lifecycle_state(TtsLifecycleState::Speaking);
                Ok(false)
            }
            _ => Err(anyhow!("TTS playback is not in a pausable state")),
        }
    }

    /// Synthesize and play for a previously-started request.
    pub fn speak(&self, text: String, request_id: u64) {
        // Record activity timestamp for idle watcher
        self.last_activity.store(now_ms(), Ordering::Relaxed);
        self.remember_text(&text);

        let engine = Arc::clone(&self.engine);
        let is_loading = Arc::clone(&self.is_loading);
        let condvar = Arc::clone(&self.loading_condvar);
        let generation = Arc::clone(&self.generation);
        let active_request = Arc::clone(&self.active_request);
        let lifecycle_state = Arc::clone(&self.lifecycle_state);
        let current_sink = Arc::clone(&self.current_sink);
        let current_playback = Arc::clone(&self.current_playback);
        let app_handle = self.app_handle.clone();

        thread::spawn(move || {
            let started_at = Instant::now();

            // Ends this request with an error the user sees.
            let fail = |message: &str| {
                error!("{message}");
                if set_idle_and_cleanup_for_request(
                    &generation,
                    &active_request,
                    request_id,
                    &lifecycle_state,
                    &current_sink,
                    &app_handle,
                ) {
                    let _ = app_handle.emit("tts-error", message);
                }
            };

            {
                let mut loading = is_loading.lock().unwrap();
                while *loading {
                    loading = condvar.wait(loading).unwrap();
                }
            }

            if !request_is_active(&generation, &active_request, request_id) {
                return;
            }

            if !engine_is_loaded(&engine) {
                // The loader has already reported why the model isn't loaded.
                set_idle_and_cleanup_for_request(
                    &generation,
                    &active_request,
                    request_id,
                    &lifecycle_state,
                    &current_sink,
                    &app_handle,
                );
                return;
            }

            let tts_settings = get_settings(&app_handle);
            let tts_speed = tts_settings.tts_speed;
            let normalized_text = normalize_text_for_tts(&text);

            debug!(
                "Prepared {} input chars into {} chars for TTS",
                text.len(),
                normalized_text.len()
            );

            let selected_voice = resolve_voice(&tts_settings, &collect_available_voices(&engine));

            let chunks = split_for_playback(&normalized_text, sentence_language(&selected_voice));
            if chunks.is_empty() {
                fail("No readable text found for TTS.");
                return;
            }

            let stream = match open_output_stream(&app_handle) {
                Ok(s) => s,
                Err(e) => {
                    fail(&e);
                    return;
                }
            };

            let player = Player::connect_new(stream.mixer());
            player.pause();
            let shared_sink = Arc::new(player);

            {
                let mut sink_guard = current_sink.lock().unwrap();
                if !request_is_active(&generation, &active_request, request_id) {
                    return;
                }
                *sink_guard = Some(ActiveSink {
                    request_id,
                    sink: shared_sink.clone(),
                });
            }

            debug!(
                "TTS split into {} chunks ({} chars) (voice={})",
                chunks.len(),
                chunks.iter().map(|c| c.len()).sum::<usize>(),
                selected_voice
            );

            let timeline = Arc::new(SharedTimeline::new(Timeline::new(
                chunks,
                tts_speed,
                KOKORO_SAMPLE_RATE,
            )));
            *current_playback.lock().unwrap() = Some(ActivePlayback {
                request_id,
                timeline: Arc::clone(&timeline),
            });

            // Generates the pieces in the background, from wherever
            // playback is, until every piece exists or the request ends.
            let generator = {
                let timeline = Arc::clone(&timeline);
                let engine = Arc::clone(&engine);
                let generation = Arc::clone(&generation);
                let voice = selected_voice.clone();
                thread::spawn(move || {
                    generate_pieces(&timeline, &engine, &voice, &generation, request_id)
                })
            };

            // Ends this request after a stop or a newer request replaced it.
            let abandon = || {
                close_timeline(&timeline);
                shared_sink.stop();
                clear_active_request_if_owned(&active_request, request_id);
                clear_sink_if_owned_by_request(&current_sink, request_id);
            };

            // Wait for the first piece.
            loop {
                if !request_is_active(&generation, &active_request, request_id) {
                    abandon();
                    return;
                }
                let guard = timeline.lock();
                if let Some(err) = guard.error.clone() {
                    drop(guard);
                    close_timeline(&timeline);
                    fail(&err);
                    return;
                }
                if !guard.position().preparing {
                    break;
                }
                let _ = timeline.changed.wait_timeout(guard, OVERLAY_TICK);
            }

            shared_sink.append(TimelineSource::new(Arc::clone(&timeline)));
            if !request_is_active(&generation, &active_request, request_id) {
                abandon();
                return;
            }
            lifecycle_state.store(TtsLifecycleState::Speaking as u8, Ordering::SeqCst);
            crate::tray_menu::refresh(&app_handle);
            let first_caption = current_caption(&timeline.lock());
            show_speaking_overlay(&app_handle, Some(first_caption.clone()));
            crate::shortcut::reading_changed(&app_handle);
            shared_sink.play();
            info!(
                "TTS playback started in {}ms",
                started_at.elapsed().as_millis()
            );

            // Follows playback to show captions and progress in the overlay.
            {
                let timeline = Arc::clone(&timeline);
                let lifecycle_state = Arc::clone(&lifecycle_state);
                let generation = Arc::clone(&generation);
                let app_handle = app_handle.clone();
                thread::spawn(move || {
                    follow_playback(
                        &timeline,
                        &lifecycle_state,
                        &generation,
                        request_id,
                        &app_handle,
                        first_caption,
                    )
                });
            }

            while !shared_sink.empty() {
                if !request_is_active(&generation, &active_request, request_id) {
                    abandon();
                    return;
                }
                let error = timeline.lock().error.clone();
                if let Some(err) = error {
                    close_timeline(&timeline);
                    fail(&err);
                    return;
                }
                thread::sleep(Duration::from_millis(10));
            }

            if request_is_active(&generation, &active_request, request_id) {
                clear_active_request_if_owned(&active_request, request_id);
                lifecycle_state.store(TtsLifecycleState::Idle as u8, Ordering::SeqCst);
                clear_sink_if_owned_by_request(&current_sink, request_id);
                end_speech_ui(&app_handle);
                let total_secs = timeline.lock().position().total;
                info!(
                    "TTS playback finished in {}ms ({:.2}s audio)",
                    started_at.elapsed().as_millis(),
                    total_secs
                );

                // Pieces skipped over may still be generating; history
                // keeps the whole text.
                let audio = wait_for_full_audio(&timeline, &generation, request_id);
                close_timeline(&timeline);
                let _ = generator.join();

                // Save to history, unless its database couldn't be opened.
                if let Some((samples, sample_rate)) = audio.filter(|(s, _)| !s.is_empty()) {
                    if let Some(history_manager) = app_handle.try_state::<Arc<HistoryManager>>() {
                        if let Err(e) =
                            history_manager.save_synthesis(samples, text.clone(), sample_rate)
                        {
                            error!("Failed to save TTS history entry: {}", e);
                        }
                    }
                }

                if let Some(manager) = app_handle.try_state::<Arc<TTSManager>>() {
                    manager.maybe_unload_immediately("playback");
                }
            } else {
                close_timeline(&timeline);
                clear_active_request_if_owned(&active_request, request_id);
                clear_sink_if_owned_by_request(&current_sink, request_id);
            }
        });
    }

    /// The timeline of the request that is playing, if any.
    fn active_timeline(&self) -> Option<Arc<SharedTimeline>> {
        let guard = self.current_playback.lock().ok()?;
        let playback = guard.as_ref()?;
        (playback.request_id != 0
            && self.active_request.load(Ordering::SeqCst) == playback.request_id)
            .then(|| Arc::clone(&playback.timeline))
    }

    /// Restarts playback at the start of the sentence playing at `seconds`.
    pub fn seek_to(&self, seconds: f32) -> Result<()> {
        let timeline = self
            .active_timeline()
            .ok_or_else(|| anyhow!("No active TTS playback"))?;
        timeline.jump(|t| {
            let piece = t.piece_at(seconds);
            t.seek_to_piece(piece);
            true
        });
        Ok(())
    }

    /// Moves to the next (`delta` > 0) or previous sentence. Previous
    /// restarts the current sentence when it has played for a while.
    pub fn skip_sentence(&self, delta: i32) -> Result<()> {
        let timeline = self
            .active_timeline()
            .ok_or_else(|| anyhow!("No active TTS playback"))?;
        timeline.jump(|t| match t.skip_target(delta) {
            Some(piece) => {
                t.seek_to_piece(piece);
                true
            }
            None => false,
        });
        Ok(())
    }

    /// Applies a new speed to the speech that is playing: its audio is
    /// generated again at that speed from the current sentence on.
    pub fn set_speed(&self, speed: f32) {
        if let Some(timeline) = self.active_timeline() {
            timeline.jump(|t| {
                if (t.speed - speed).abs() < 1e-3 {
                    return false;
                }
                t.set_speed(speed);
                true
            });
        }
    }

    /// Where speech is, for the tray icon: idle, preparing (a request is
    /// active but nothing plays yet), speaking or paused.
    pub fn reading_phase(&self) -> ReadingPhase {
        let active = self.active_request.load(Ordering::SeqCst) != 0;
        match self.current_lifecycle_state() {
            TtsLifecycleState::Speaking => ReadingPhase::Speaking,
            TtsLifecycleState::Paused => ReadingPhase::Paused,
            _ if active => ReadingPhase::Preparing,
            _ => ReadingPhase::Idle,
        }
    }

    fn current_lifecycle_state(&self) -> TtsLifecycleState {
        match self.lifecycle_state.load(Ordering::SeqCst) {
            1 => TtsLifecycleState::Processing,
            2 => TtsLifecycleState::Speaking,
            3 => TtsLifecycleState::Paused,
            _ => TtsLifecycleState::Idle,
        }
    }

    fn set_lifecycle_state(&self, state: TtsLifecycleState) {
        self.lifecycle_state.store(state as u8, Ordering::SeqCst);
        crate::tray_menu::refresh(&self.app_handle);
    }

    fn transition_to_idle_and_stop_sink(&self) {
        self.active_request.store(0, Ordering::SeqCst);
        self.set_lifecycle_state(TtsLifecycleState::Idle);

        if let Ok(mut sink_guard) = self.current_sink.lock() {
            if let Some(active_sink) = sink_guard.take() {
                active_sink.sink.stop();
            }
        }

        end_speech_ui(&self.app_handle);
    }

    fn wait_for_pending_model_load(&self) -> Result<()> {
        let deadline = Instant::now() + Duration::from_secs(30);
        let mut loading = self.is_loading.lock().unwrap_or_else(|p| p.into_inner());
        while *loading {
            let now = Instant::now();
            if now >= deadline {
                return Err(anyhow!(
                    "Timed out while waiting for Kokoro model loading to finish."
                ));
            }

            let remaining = deadline.saturating_duration_since(now);
            let (next_loading, wait_result) = self
                .loading_condvar
                .wait_timeout(loading, remaining)
                .unwrap_or_else(|p| p.into_inner());
            loading = next_loading;

            if wait_result.timed_out() && *loading {
                return Err(anyhow!(
                    "Timed out while waiting for Kokoro model loading to finish."
                ));
            }
        }

        Ok(())
    }
}

/// The request whose speech is playing, for seek, skip and speed changes.
struct ActivePlayback {
    request_id: u64,
    timeline: Arc<SharedTimeline>,
}

/// Kokoro's output rate, until the first piece says otherwise.
const KOKORO_SAMPLE_RATE: u32 = 24000;

/// Stops the generator and the overlay updater of a timeline.
fn close_timeline(timeline: &SharedTimeline) {
    timeline.lock().closed = true;
    timeline.changed.notify_all();
}

/// Runs on a dedicated thread: synthesizes the timeline's missing pieces,
/// the current one first, at the timeline's speed. A piece started before a
/// speed change is dropped when it's done. Exits once the request is stopped
/// or replaced, the timeline is closed, or synthesis fails.
fn generate_pieces(
    timeline: &SharedTimeline,
    engine: &Arc<Mutex<Option<TtsEngine>>>,
    voice: &str,
    generation: &AtomicU64,
    request_id: u64,
) {
    let alive = || generation.load(Ordering::SeqCst) == request_id;
    loop {
        let (index, text, speed, epoch, count) = {
            let mut guard = timeline.lock();
            loop {
                if !alive() || guard.closed || guard.error.is_some() {
                    return;
                }
                if let Some(index) = guard.next_to_generate() {
                    break (
                        index,
                        guard.texts[index].clone(),
                        guard.speed,
                        guard.epoch,
                        guard.texts.len(),
                    );
                }
                guard = timeline
                    .changed
                    .wait_timeout(guard, OVERLAY_TICK)
                    .unwrap_or_else(|p| p.into_inner())
                    .0;
            }
        };

        // Take the engine out of its slot so the mutex is released during
        // the synthesize() call, letting a new request take it right after
        // a cancel.
        let Some(mut kokoro_engine) = take_engine_while(engine, alive) else {
            return;
        };
        let synth_start = Instant::now();
        let result = kokoro_engine.synthesize(&text, voice, speed);
        return_engine_to_slot(engine, kokoro_engine);

        let mut guard = timeline.lock();
        match result {
            Ok(synthesis) => {
                let audio_secs = synthesis.samples.len() as f32 / synthesis.sample_rate as f32;
                let synth_secs = synth_start.elapsed().as_secs_f32();
                debug!(
                    "TTS chunk {}/{} synthesized at {}x in {}ms ({:.2}s audio, rtf={:.2})",
                    index + 1,
                    count,
                    speed,
                    (synth_secs * 1000.0) as u64,
                    audio_secs,
                    synth_secs / audio_secs.max(0.001),
                );
                guard.store(index, epoch, synthesis.samples, synthesis.sample_rate);
            }
            Err(err) => {
                if guard.epoch == epoch {
                    guard.error = Some(format!("TTS synthesis failed: {}", err));
                }
            }
        }
        drop(guard);
        timeline.changed.notify_all();
    }
}

/// Waits for every piece to be generated, then returns the whole audio and
/// its sample rate. `None` if the request was replaced or generation failed.
fn wait_for_full_audio(
    timeline: &SharedTimeline,
    generation: &AtomicU64,
    request_id: u64,
) -> Option<(Vec<f32>, u32)> {
    let deadline = Instant::now() + Duration::from_secs(60);
    let mut guard = timeline.lock();
    loop {
        if let Some(audio) = guard.full_audio() {
            return Some((audio, guard.sample_rate));
        }
        if guard.error.is_some()
            || generation.load(Ordering::SeqCst) != request_id
            || Instant::now() >= deadline
        {
            return None;
        }
        guard = timeline
            .changed
            .wait_timeout(guard, OVERLAY_TICK)
            .unwrap_or_else(|p| p.into_inner())
            .0;
    }
}

/// Playback progress for the overlay's progress line and seek bar.
#[derive(Clone, Debug, PartialEq, Serialize)]
struct PlaybackProgress {
    /// Seconds played, at the current speed.
    played: f32,
    /// End of the generated audio from the current sentence on, in seconds.
    buffered: f32,
    /// Estimated length in seconds, exact when `total_exact`.
    total: f32,
    total_exact: bool,
    /// The sentence playing, from 0.
    piece: usize,
    pieces: usize,
    speed: f32,
    /// The current sentence is being generated, after a speed change.
    preparing: bool,
    paused: bool,
}

/// The caption page showing at the cursor.
fn current_caption(timeline: &Timeline) -> String {
    let count = timeline.texts.len();
    if count == 0 {
        return String::new();
    }
    let piece = timeline.cursor.piece.min(count - 1);
    let captions = caption_pages(&timeline.texts[piece]);
    let fraction = if timeline.cursor.piece >= count {
        1.0
    } else {
        match timeline.pieces[piece].as_ref() {
            Some(samples) if !samples.is_empty() => {
                timeline.cursor.offset as f32 / samples.len() as f32
            }
            _ => 0.0,
        }
    };
    captions
        .get(caption_index(&captions, fraction))
        .cloned()
        .unwrap_or_default()
}

/// Runs on a dedicated thread. Follows the timeline's cursor and sends the
/// overlay its caption and progress whenever they change.
///
/// Exits when the request ends.
fn follow_playback(
    timeline: &SharedTimeline,
    lifecycle_state: &AtomicU8,
    generation: &AtomicU64,
    request_id: u64,
    app_handle: &AppHandle,
    first_caption: String,
) {
    let mut last_caption = first_caption;
    let mut last_progress: Option<PlaybackProgress> = None;
    loop {
        if generation.load(Ordering::SeqCst) != request_id {
            return;
        }
        let state = lifecycle_state.load(Ordering::SeqCst);
        if state == TtsLifecycleState::Idle as u8 {
            return;
        }
        let (progress, caption) = {
            let guard = timeline.lock();
            if guard.closed {
                return;
            }
            let position = guard.position();
            let progress = PlaybackProgress {
                played: position.played,
                buffered: position.buffered,
                total: position.total,
                total_exact: position.total_exact,
                piece: position.piece,
                pieces: position.pieces,
                speed: guard.speed,
                preparing: position.preparing,
                paused: state == TtsLifecycleState::Paused as u8,
            };
            (progress, current_caption(&guard))
        };
        if caption != last_caption {
            show_overlay_caption(app_handle, &caption);
            last_caption = caption;
        }
        if last_progress.as_ref() != Some(&progress) {
            emit_overlay_progress(app_handle, &progress);
            last_progress = Some(progress);
        }
        thread::sleep(OVERLAY_TICK);
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

pub type TtsEngine = Box<dyn SpeechEngine>;

fn engine_is_loaded(engine: &Arc<Mutex<Option<TtsEngine>>>) -> bool {
    engine.lock().map(|guard| guard.is_some()).unwrap_or(false)
}

fn collect_available_voices(engine: &Arc<Mutex<Option<TtsEngine>>>) -> Vec<String> {
    let mut voices = Vec::new();

    let guard = engine.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(engine) = guard.as_ref() {
        voices.extend(engine.list_voices());
    }
    drop(guard);

    tidy_voices(voices)
}

/// Sorts voice names and drops duplicates and blank ones.
fn tidy_voices(mut voices: Vec<String>) -> Vec<String> {
    voices.sort_unstable();
    voices.dedup();
    voices.retain(|voice| !voice.trim().is_empty());
    voices
}

fn request_is_active(
    generation: &Arc<AtomicU64>,
    active_request: &Arc<AtomicU64>,
    request_id: u64,
) -> bool {
    generation.load(Ordering::SeqCst) == request_id
        && active_request.load(Ordering::SeqCst) == request_id
}

/// Take the engine out of its slot so synthesis can proceed without holding the mutex.
/// Returns `None` if the request was cancelled while waiting.
/// The caller is responsible for putting the engine back after synthesis.
#[cfg(test)]
fn take_engine_for_active_request(
    engine_slot: &Arc<Mutex<Option<TtsEngine>>>,
    generation: &Arc<AtomicU64>,
    active_request: &Arc<AtomicU64>,
    request_id: u64,
) -> Option<TtsEngine> {
    take_engine_while(engine_slot, || {
        request_is_active(generation, active_request, request_id)
    })
}

/// Take the engine out of its slot, waiting while another worker has it.
/// Returns `None` once `alive` returns false.
fn take_engine_while(
    engine_slot: &Arc<Mutex<Option<TtsEngine>>>,
    alive: impl Fn() -> bool,
) -> Option<TtsEngine> {
    loop {
        if !alive() {
            return None;
        }

        match engine_slot.try_lock() {
            Ok(mut guard) => {
                if let Some(engine) = guard.take() {
                    return Some(engine);
                }
                // Engine was taken by another worker; wait for it to be put back.
                drop(guard);
                thread::sleep(ENGINE_LOCK_POLL_INTERVAL);
            }
            Err(TryLockError::WouldBlock) => thread::sleep(ENGINE_LOCK_POLL_INTERVAL),
            Err(TryLockError::Poisoned(poisoned)) => return poisoned.into_inner().take(),
        }
    }
}

/// Put the engine back into its slot after synthesis.
fn return_engine_to_slot(engine_slot: &Arc<Mutex<Option<TtsEngine>>>, engine: TtsEngine) {
    match engine_slot.lock() {
        Ok(mut guard) => *guard = Some(engine),
        Err(poisoned) => *poisoned.into_inner() = Some(engine),
    }
}

fn set_idle_and_cleanup_for_request(
    generation: &Arc<AtomicU64>,
    active_request: &Arc<AtomicU64>,
    request_id: u64,
    lifecycle_state: &Arc<AtomicU8>,
    current_sink: &Arc<Mutex<Option<ActiveSink>>>,
    app_handle: &AppHandle,
) -> bool {
    if generation.load(Ordering::SeqCst) != request_id
        || active_request.load(Ordering::SeqCst) != request_id
    {
        clear_active_request_if_owned(active_request, request_id);
        clear_sink_if_owned_by_request(current_sink, request_id);
        return false;
    }

    clear_active_request_if_owned(active_request, request_id);
    lifecycle_state.store(TtsLifecycleState::Idle as u8, Ordering::SeqCst);
    clear_sink_if_owned_by_request(current_sink, request_id);
    end_speech_ui(app_handle);
    true
}

/// Hides the overlay, releases the play/pause and Stop shortcuts and updates
/// the tray menu, however speech ends.
fn end_speech_ui(app_handle: &AppHandle) {
    hide_speaking_overlay(app_handle);
    crate::shortcut::reading_changed(app_handle);
    crate::tray_menu::refresh(app_handle);
}

fn clear_active_request_if_owned(active_request: &Arc<AtomicU64>, request_id: u64) {
    let _ = active_request.compare_exchange(request_id, 0, Ordering::SeqCst, Ordering::SeqCst);
}

/// The voice that reads with these settings: the chosen voice when
/// `available_voices` has it, else the default voice for the chosen language
/// (the system's when that is "auto").
pub fn resolve_voice(settings: &AppSettings, available_voices: &[String]) -> String {
    let language = if settings.selected_language == "auto" {
        tauri_plugin_os::locale().map(|locale| locale.replace('_', "-"))
    } else {
        Some(settings.selected_language.clone())
    };
    select_kokoro_voice_for_text(
        language.as_deref(),
        settings.selected_kokoro_voice.as_deref(),
        available_voices,
    )
}

fn select_kokoro_voice_for_text(
    language_hint: Option<&str>,
    selected_voice_override: Option<&str>,
    available_voices: &[String],
) -> String {
    if let Some(preferred_voice) =
        resolve_preferred_voice_selection(selected_voice_override, available_voices)
    {
        return preferred_voice;
    }

    let preferred_language = normalize_kokoro_language_code(language_hint).unwrap_or("en-us");

    select_voice_for_language(preferred_language, available_voices)
}

fn resolve_preferred_voice_selection(
    preferred_voice: Option<&str>,
    available_voices: &[String],
) -> Option<String> {
    let preferred = preferred_voice?.trim();
    if preferred.is_empty() {
        return None;
    }

    available_voices
        .iter()
        .find(|voice| voice.eq_ignore_ascii_case(preferred))
        .cloned()
}

/// The first voice for `language`, else the first English voice, else the
/// first voice. `available_voices` is sorted and de-duplicated.
fn select_voice_for_language(language: &str, available_voices: &[String]) -> String {
    voice_prefixes_for_language(language)
        .iter()
        .chain(voice_prefixes_for_language("en-us"))
        .find_map(|prefix| available_voices.iter().find(|v| v.starts_with(prefix)))
        .or(available_voices.first())
        .cloned()
        .unwrap_or_else(|| "af_heart".to_string())
}

/// Voice name prefixes to try for `language`, in order: the default voice
/// where there is one, then any voice for the language in alphabetical order.
fn voice_prefixes_for_language(language: &str) -> &'static [&'static str] {
    match language {
        "en-gb" => &["bm_lewis", "bf_", "bm_"],
        "es" => &["ef_", "em_"],
        "fr" => &["ff_"],
        "hi" => &["hf_", "hm_"],
        "it" => &["if_", "im_"],
        "ja" => &["jf_", "jm_"],
        "pt-br" => &["pf_", "pm_"],
        "cmn" => &["zf_", "zm_"],
        _ => &["af_heart", "af_", "am_"],
    }
}

fn normalize_kokoro_language_code(language: Option<&str>) -> Option<&'static str> {
    let raw = language?.trim();
    if raw.is_empty() {
        return None;
    }

    let normalized = raw.to_ascii_lowercase().replace('_', "-");
    let base = normalized.split('-').next().unwrap_or_default();

    if matches!(normalized.as_str(), "en-gb" | "en-uk") {
        return Some("en-gb");
    }
    if matches!(
        normalized.as_str(),
        "zh-hans"
            | "zh-hant"
            | "zh-cn"
            | "zh-tw"
            | "zh-hk"
            | "cmn"
            | "cmn-hans"
            | "cmn-hant"
            | "yue"
            | "yue-hk"
    ) {
        return Some("cmn");
    }
    if normalized == "pt-br" {
        return Some("pt-br");
    }

    match base {
        "en" => Some("en-us"),
        "es" => Some("es"),
        "fr" => Some("fr"),
        "hi" => Some("hi"),
        "it" => Some("it"),
        "ja" | "jp" => Some("ja"),
        "pt" => Some("pt-br"),
        "zh" => Some("cmn"),
        _ => None,
    }
}

fn clear_sink_if_owned_by_request(current_sink: &Arc<Mutex<Option<ActiveSink>>>, request_id: u64) {
    if let Ok(mut sink_guard) = current_sink.lock() {
        let is_owned = sink_guard
            .as_ref()
            .map(|active_sink| active_sink.request_id == request_id)
            .unwrap_or(false);
        if !is_owned {
            return;
        }

        if let Some(active_sink) = sink_guard.take() {
            active_sink.sink.stop();
        }
    }
}

/// The selected model id, falling back to the built-in Kokoro model.
pub fn selected_model_id(app_handle: &AppHandle) -> String {
    let selected = get_settings(app_handle).selected_model;
    if selected.is_empty() {
        MODEL_ID.to_string()
    } else {
        selected
    }
}

fn open_output_stream(app_handle: &AppHandle) -> std::result::Result<MixerDeviceSink, String> {
    let settings = get_settings(app_handle);
    let selected_name = settings
        .selected_output_device
        .clone()
        .unwrap_or_else(|| "default".to_string());

    if selected_name != "default" {
        let host = cpal::default_host();
        if let Ok(devices) = host.output_devices() {
            for device in devices {
                let Ok(desc) = device.description() else {
                    continue;
                };
                if desc.name() == selected_name {
                    return DeviceSinkBuilder::from_device(device)
                        .and_then(|builder| builder.open_stream())
                        .map_err(|e| format!("Failed to open selected output device: {}", e));
                }
            }
            error!(
                "Selected output device '{}' not found. Falling back to default.",
                selected_name
            );
        }
    }

    DeviceSinkBuilder::from_default_device()
        .and_then(|builder| builder.open_stream())
        .map_err(|e| format!("Failed to open default audio output: {}", e))
}

/// Longest first chunk. About 1 s of synthesis on an M1 Max with the uint8 model.
const FIRST_CHUNK_MAX_CHARS: usize = 80;

/// sentencex language code for a voice, e.g. "af_heart" -> "en", "zf_xiaobei" -> "zh".
fn sentence_language(voice: &str) -> &'static str {
    match voice_lang(voice) {
        "en-us" | "en-gb" => "en",
        "pt-br" => "pt",
        "cmn" => "zh",
        lang => lang,
    }
}

/// Splits text into sentences to synthesize one at a time, as kokoro.js does.
/// A chunk may be at most as long as the text queued before it (or
/// `FIRST_CHUNK_MAX_CHARS`), so playback never waits for synthesis while
/// synthesis runs at least twice as fast as playback.
fn split_for_playback(text: &str, lang: &str) -> Vec<String> {
    let mut chunks = Vec::new();
    let mut queued_chars = 0;
    for sentence in sentencex::segment(lang, text) {
        let mut rest = sentence.trim();
        while !rest.is_empty() {
            let budget = queued_chars.max(FIRST_CHUNK_MAX_CHARS);
            let end = clause_end(rest, budget).unwrap_or(rest.len());
            let chunk = rest[..end].trim();
            queued_chars += chunk.chars().count();
            chunks.push(chunk.to_string());
            rest = rest[end..].trim_start();
        }
    }
    chunks
}

/// When `text` is longer than `budget` characters, returns the byte index just
/// after its last clause boundary within `budget`, trying Kokoro's split points
/// in order (`:;`, then `,—`), as kokoro's `waterfall_last` does. ASCII marks
/// count only before a space, so "3,5" and "10:30" stay whole.
fn clause_end(text: &str, budget: usize) -> Option<usize> {
    let limit = text.char_indices().nth(budget)?.0;
    [":;：；", ",—，、"].into_iter().find_map(|marks| {
        text[..limit].char_indices().rev().find_map(|(i, ch)| {
            let end = i + ch.len_utf8();
            let boundary = marks.contains(ch)
                && (!ch.is_ascii() || text[end..].starts_with(char::is_whitespace));
            boundary.then_some(end)
        })
    })
}

/// Most characters the overlay shows at once: about two lines of its text
/// box (see SpeakingOverlay.css). Longer chunks are shown as several captions.
const CAPTION_MAX_CHARS: usize = 100;

/// Splits a chunk into captions that fit the overlay, breaking between words
/// into captions of similar length.
fn caption_pages(text: &str) -> Vec<String> {
    let total = text.chars().count();
    let target = total.div_ceil(total.div_ceil(CAPTION_MAX_CHARS).max(1));
    let mut captions = Vec::new();
    let mut caption = String::new();
    for word in text.split_whitespace() {
        if !caption.is_empty() {
            caption.push(' ');
        }
        caption.push_str(word);
        if caption.chars().count() >= target {
            captions.push(std::mem::take(&mut caption));
        }
    }
    if !caption.is_empty() {
        captions.push(caption);
    }
    captions
}

/// How often the overlay follows playback.
const OVERLAY_TICK: Duration = Duration::from_millis(50);

#[cfg(test)]
mod tests {
    use super::{
        caption_pages, normalize_kokoro_language_code, request_is_active,
        select_kokoro_voice_for_text, select_voice_for_language, sentence_language,
        split_for_playback, take_engine_for_active_request, CAPTION_MAX_CHARS,
        FIRST_CHUNK_MAX_CHARS,
    };
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::Duration;

    fn words(text: &str) -> Vec<&str> {
        text.split_whitespace().collect()
    }

    #[test]
    fn speaks_one_sentence_per_chunk() {
        let chunks = split_for_playback("First sentence. Second sentence? Third!", "en");
        assert_eq!(chunks, ["First sentence.", "Second sentence?", "Third!"]);
    }

    #[test]
    fn keeps_abbreviations_and_numbers_inside_sentences() {
        let chunks = split_for_playback(
            "Dr. Smith paid $3.50 for it! Then he left at 7 p.m. on Jan. 5.",
            "en",
        );
        assert_eq!(
            chunks,
            [
                "Dr. Smith paid $3.50 for it!",
                "Then he left at 7 p.m. on Jan. 5."
            ]
        );
    }

    #[test]
    fn splits_cjk_and_hindi_sentences() {
        assert_eq!(
            split_for_playback("政府宣布了新的经济措施。明年开始实施！", "zh"),
            ["政府宣布了新的经济措施。", "明年开始实施！"]
        );
        assert_eq!(
            split_for_playback("सरकार ने घोषणा की। यह अच्छा है।", "hi").len(),
            2
        );
    }

    #[test]
    fn long_first_sentence_splits_at_its_last_clause_within_budget() {
        let text = "I am a computer architect and SoC designer, working across architecture, \
                    systems, and VLSI design for emerging AI workloads.";
        let chunks = split_for_playback(text, "en");
        assert!(chunks.len() > 1);
        assert!(chunks[0].chars().count() <= FIRST_CHUNK_MAX_CHARS);
        assert!(chunks[0].ends_with(','), "{:?}", chunks[0]);
        assert_eq!(words(&chunks.join(" ")), words(text));
    }

    #[test]
    fn later_chunks_grow_with_the_text_queued_before_them() {
        let text = format!(
            "Hi there. {}",
            "This clause has some words, and so does this one, ".repeat(8) + "the end."
        );
        let chunks = split_for_playback(&text, "en");
        let mut queued = 0;
        for chunk in &chunks {
            let len = chunk.chars().count();
            assert!(len <= queued.max(FIRST_CHUNK_MAX_CHARS), "{chunk:?}");
            queued += len;
        }
        assert_eq!(words(&chunks.join(" ")), words(&text));
    }

    #[test]
    fn does_not_split_inside_numbers_or_times() {
        let text = format!(
            "{} 3,5 and 10:30 {}.",
            "word ".repeat(15),
            "word ".repeat(15)
        );
        for chunk in split_for_playback(&text, "en") {
            assert!(
                !chunk.ends_with("3,") && !chunk.ends_with("10:"),
                "{chunk:?}"
            );
        }
    }

    #[test]
    fn splits_cjk_clauses_without_spaces() {
        let text = format!("{}，{}。", "经".repeat(70), "济".repeat(30));
        let chunks = split_for_playback(&text, "zh");
        assert_eq!(chunks[0], format!("{}，", "经".repeat(70)));
    }

    #[test]
    fn empty_or_whitespace_text_yields_no_chunks() {
        assert!(split_for_playback("", "en").is_empty());
        assert!(split_for_playback("   \n\t ", "en").is_empty());
    }

    #[test]
    fn maps_voices_to_sentence_languages() {
        assert_eq!(sentence_language("af_heart"), "en");
        assert_eq!(sentence_language("bf_emma"), "en");
        assert_eq!(sentence_language("pf_dora"), "pt");
        assert_eq!(sentence_language("zf_xiaobei"), "zh");
        assert_eq!(sentence_language("jf_alpha"), "ja");
        assert_eq!(sentence_language("hf_alpha"), "hi");
    }

    /// Models the single-engine pipeline: chunks are synthesized one after
    /// another while earlier ones play, audio length is proportional to chunk
    /// length, and synthesis takes `rtf` times the audio length. Returns total
    /// seconds the player waits for a chunk after playback has started.
    fn simulated_playback_stall_secs(chunks: &[String], rtf: f32) -> f32 {
        const AUDIO_SECS_PER_CHAR: f32 = 0.072;
        let mut synth_done = 0.0_f32;
        let ready_at: Vec<f32> = chunks
            .iter()
            .map(|chunk| {
                synth_done += rtf * chunk.len() as f32 * AUDIO_SECS_PER_CHAR;
                synth_done
            })
            .collect();
        let mut playhead = ready_at[0];
        let mut stall = 0.0;
        for (chunk, ready) in chunks.iter().zip(ready_at) {
            if ready > playhead {
                stall += ready - playhead;
                playhead = ready;
            }
            playhead += chunk.len() as f32 * AUDIO_SECS_PER_CHAR;
        }
        stall
    }

    // Text and timings from the issue #1 / #7 repro: Kokoro ran at rtf ~0.8-0.9,
    // and the 180-char third chunk left a ~3s silence.
    const MULTI_PARAGRAPH_TEXT: &str = "The first paragraph is short, but it has commas, semicolons; and a question? It also ends with a period.

The second paragraph keeps going, with more clauses, more commas, and more pauses, so that the text is split into many segments before phonemization.

Finally, the third paragraph closes the test. If you can hear this sentence, playback reached the end!";

    #[test]
    fn multi_paragraph_playback_does_not_stall_at_near_realtime_synthesis() {
        let chunks = split_for_playback(MULTI_PARAGRAPH_TEXT, "en");
        assert_eq!(words(&chunks.join(" ")), words(MULTI_PARAGRAPH_TEXT));
        for rtf in [0.3, 0.4, 0.5] {
            let stall = simulated_playback_stall_secs(&chunks, rtf);
            assert!(
                stall < 0.25,
                "rtf={rtf}: player stalled {stall:.2}s with chunks {chunks:?}"
            );
        }
    }

    #[test]
    fn long_text_playback_does_not_stall_at_near_realtime_synthesis() {
        let text = MULTI_PARAGRAPH_TEXT.repeat(6);
        let chunks = split_for_playback(&text, "en");
        for rtf in [0.3, 0.4, 0.5] {
            let stall = simulated_playback_stall_secs(&chunks, rtf);
            assert!(stall < 0.25, "rtf={rtf}: player stalled {stall:.2}s");
        }
    }

    #[test]
    fn selects_french_voice_when_available() {
        let voices = vec![
            "af_heart".to_string(),
            "ff_siwis".to_string(),
            "bf_emma".to_string(),
        ];
        let selected = select_kokoro_voice_for_text(Some("fr"), None, &voices);
        assert_eq!(selected, "ff_siwis");
    }

    #[test]
    fn normalizes_all_kokoro_supported_languages() {
        assert_eq!(normalize_kokoro_language_code(Some("en-US")), Some("en-us"));
        assert_eq!(normalize_kokoro_language_code(Some("en-GB")), Some("en-gb"));
        assert_eq!(normalize_kokoro_language_code(Some("es-AR")), Some("es"));
        assert_eq!(normalize_kokoro_language_code(Some("fr-CA")), Some("fr"));
        assert_eq!(normalize_kokoro_language_code(Some("hi-IN")), Some("hi"));
        assert_eq!(normalize_kokoro_language_code(Some("it-IT")), Some("it"));
        assert_eq!(normalize_kokoro_language_code(Some("ja-JP")), Some("ja"));
        assert_eq!(normalize_kokoro_language_code(Some("pt-PT")), Some("pt-br"));
        assert_eq!(normalize_kokoro_language_code(Some("zh-Hant")), Some("cmn"));
        assert_eq!(normalize_kokoro_language_code(Some("zh-CN")), Some("cmn"));
        assert_eq!(normalize_kokoro_language_code(Some("yue")), Some("cmn"));
        assert_eq!(normalize_kokoro_language_code(Some("cmn")), Some("cmn"));
    }

    #[test]
    fn selects_voice_for_each_supported_kokoro_language() {
        let voices = vec![
            "af_heart".to_string(),
            "bf_emma".to_string(),
            "ef_dora".to_string(),
            "ff_siwis".to_string(),
            "hf_beta".to_string(),
            "if_alpha".to_string(),
            "jf_alpha".to_string(),
            "pf_dora".to_string(),
            "zf_xiaobei".to_string(),
        ];

        assert!(select_voice_for_language("en-us", &voices).starts_with("af_"));
        assert!(select_voice_for_language("en-gb", &voices).starts_with("bf_"));
        assert!(select_voice_for_language("es", &voices).starts_with("ef_"));
        assert!(select_voice_for_language("fr", &voices).starts_with("ff_"));
        assert!(select_voice_for_language("hi", &voices).starts_with("hf_"));
        assert!(select_voice_for_language("it", &voices).starts_with("if_"));
        assert!(select_voice_for_language("ja", &voices).starts_with("jf_"));
        assert!(select_voice_for_language("pt-br", &voices).starts_with("pf_"));
        assert!(select_voice_for_language("cmn", &voices).starts_with("zf_"));
    }

    #[test]
    fn english_defaults_to_heart_and_lewis() {
        // Sorted like the real voice pack, where alloy and alice sort first.
        let voices: Vec<String> = [
            "af_alloy",
            "af_bella",
            "af_heart",
            "am_adam",
            "bf_alice",
            "bf_emma",
            "bm_daniel",
            "bm_lewis",
        ]
        .map(String::from)
        .to_vec();

        assert_eq!(
            select_kokoro_voice_for_text(Some("en-US"), None, &voices),
            "af_heart"
        );
        assert_eq!(
            select_kokoro_voice_for_text(Some("en-GB"), None, &voices),
            "bm_lewis"
        );
        // Languages without a voice fall back to the English default.
        assert_eq!(
            select_kokoro_voice_for_text(Some("de"), None, &voices),
            "af_heart"
        );
    }

    #[test]
    fn falls_back_to_the_first_voice_when_the_default_is_missing() {
        let voices: Vec<String> = ["af_alloy", "af_bella", "bf_alice"]
            .map(String::from)
            .to_vec();

        assert_eq!(select_voice_for_language("en-us", &voices), "af_alloy");
        assert_eq!(select_voice_for_language("en-gb", &voices), "bf_alice");
    }

    #[test]
    fn selected_voice_override_has_priority() {
        let voices = vec![
            "af_heart".to_string(),
            "ff_siwis".to_string(),
            "jf_alpha".to_string(),
        ];

        let selected = select_kokoro_voice_for_text(Some("fr"), Some("jf_alpha"), &voices);
        assert_eq!(selected, "jf_alpha");
    }

    #[test]
    fn selected_voice_override_falls_back_when_unavailable() {
        let voices = vec!["af_heart".to_string(), "ff_siwis".to_string()];
        let selected = select_kokoro_voice_for_text(Some("fr"), Some("jf_alpha"), &voices);
        assert_eq!(selected, "ff_siwis");
    }

    #[test]
    fn request_active_check_requires_matching_generation_and_request() {
        let generation = Arc::new(AtomicU64::new(11));
        let active_request = Arc::new(AtomicU64::new(11));
        assert!(request_is_active(&generation, &active_request, 11));

        generation.store(12, Ordering::SeqCst);
        assert!(!request_is_active(&generation, &active_request, 11));

        generation.store(11, Ordering::SeqCst);
        active_request.store(0, Ordering::SeqCst);
        assert!(!request_is_active(&generation, &active_request, 11));
    }

    #[test]
    fn engine_take_aborts_when_request_is_cancelled() {
        let engine_slot = Arc::new(Mutex::new(None::<super::TtsEngine>));
        let generation = Arc::new(AtomicU64::new(5));
        let active_request = Arc::new(AtomicU64::new(5));

        // Slot is None, so take_engine will keep polling.
        // Cancel the request so it gives up.
        let engine_slot_for_worker = Arc::clone(&engine_slot);
        let generation_for_worker = Arc::clone(&generation);
        let active_request_for_worker = Arc::clone(&active_request);
        let worker = thread::spawn(move || {
            take_engine_for_active_request(
                &engine_slot_for_worker,
                &generation_for_worker,
                &active_request_for_worker,
                5,
            )
            .is_none()
        });

        thread::sleep(Duration::from_millis(10));
        generation.store(6, Ordering::SeqCst);
        active_request.store(0, Ordering::SeqCst);

        assert!(
            worker.join().expect("worker thread should join"),
            "take_engine should abort when request is cancelled"
        );
    }

    #[test]
    fn short_chunk_is_one_caption() {
        assert_eq!(caption_pages("Hello there."), vec!["Hello there."]);
    }

    #[test]
    fn long_chunk_splits_into_similar_captions_between_words() {
        let text = "Before that, I studied computer science at UC Berkeley, where I \
                    co-authored GEPA, an evolutionary algorithm that lets AI systems \
                    improve by reflecting on their own prior attempts at a task, without \
                    retraining model weights.";
        let captions = caption_pages(text);
        assert_eq!(captions.len(), 3);
        assert_eq!(captions.join(" "), text);
        let longest_word = text
            .split_whitespace()
            .map(|w| w.chars().count())
            .max()
            .unwrap();
        for caption in &captions {
            assert!(caption.chars().count() <= CAPTION_MAX_CHARS + longest_word);
        }
    }
}
