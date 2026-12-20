//! Audio helpers the model families share.

/// Change the tempo of mono audio by `tempo` without changing its pitch (WSOLA).
/// Audio too short for one analysis frame is returned unchanged.
pub fn time_stretch(
    samples: Vec<f32>,
    tempo: f32,
    sample_rate: u32,
) -> Result<Vec<f32>, wsola::Error> {
    let mut stretcher = wsola::TimeStretch::new(
        std::num::NonZeroU32::new(sample_rate).unwrap_or(std::num::NonZeroU32::MIN),
        std::num::NonZeroU16::MIN,
    )?;
    stretcher.set_tempo(tempo);
    stretcher.push(&samples);
    stretcher.set_draining();
    let mut out = Vec::with_capacity((samples.len() as f32 / tempo) as usize);
    let mut buf = vec![0.0; stretcher.min_output_buff_size()];
    loop {
        match stretcher.pull(&mut buf) {
            Ok(0) | Err(wsola::Error::NotEnoughInput) => break,
            Ok(n) => out.extend_from_slice(&buf[..n]),
            Err(e) => return Err(e),
        }
    }
    Ok(if out.is_empty() { samples } else { out })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(seconds: f32, sample_rate: u32) -> Vec<f32> {
        let len = (sample_rate as f32 * seconds) as usize;
        (0..len)
            .map(|i| (i as f32 * 220.0 * std::f32::consts::TAU / sample_rate as f32).sin())
            .collect()
    }

    #[test]
    fn time_stretch_halves_duration_at_2x() {
        for rate in [24_000, 44_100] {
            let out = time_stretch(sine(1.0, rate), 2.0, rate).unwrap();
            let seconds = out.len() as f32 / rate as f32;
            assert!((seconds - 0.5).abs() <= 0.02, "got {seconds}s at {rate} Hz");
        }
    }

    #[test]
    fn time_stretch_doubles_duration_at_half_speed() {
        for rate in [24_000, 44_100] {
            let out = time_stretch(sine(1.0, rate), 0.5, rate).unwrap();
            let seconds = out.len() as f32 / rate as f32;
            assert!((seconds - 2.0).abs() <= 0.02, "got {seconds}s at {rate} Hz");
        }
    }

    #[test]
    fn time_stretch_keeps_audio_too_short_to_stretch() {
        let input = sine(0.01, 24_000);
        assert_eq!(time_stretch(input.clone(), 2.0, 24_000).unwrap(), input);
    }
}
