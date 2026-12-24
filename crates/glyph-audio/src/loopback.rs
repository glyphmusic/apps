//! Records what the computer plays right now (WASAPI loopback of the default
//! output). No screen picker and no virtual device is needed.
use rodio::cpal::{
    self,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Up to `secs` of mono samples at `out_rate`. Windows delivers nothing while
/// no app plays, so the result can be shorter or empty. `tick` gets the
/// progress (0..=1) and returns `false` to stop early.
pub fn record(secs: f32, out_rate: u32, mut tick: impl FnMut(f32) -> bool) -> Result<Vec<i16>, String> {
    let device = cpal::default_host().default_output_device().ok_or("no output device")?;
    let config = device.default_output_config().map_err(|e| e.to_string())?;
    if config.sample_format() != cpal::SampleFormat::F32 {
        return Err("unsupported mix format".into());
    }
    let (rate, channels) = (config.sample_rate(), config.channels().max(1) as usize);
    let want = (secs * rate as f32) as usize;
    let mono = Arc::new(Mutex::new(Vec::<f32>::with_capacity(want)));
    let sink = mono.clone();
    let stream = device
        .build_input_stream::<f32, _, _>(
            config.config(),
            move |data: &[f32], _| {
                let Ok(mut out) = sink.lock() else { return };
                let room = want.saturating_sub(out.len());
                out.extend(data.chunks_exact(channels).take(room).map(|f| f.iter().sum::<f32>() / channels as f32));
            },
            |e| tracing::warn!("loopback: {e}"),
            None,
        )
        .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    let started = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(100));
        let elapsed = started.elapsed().as_secs_f32();
        let done = mono.lock().map_or(want, |m| m.len()) >= want;
        // The device needs a moment to start: allow it one more second.
        if !tick((elapsed / secs).min(1.0)) || done || elapsed > secs + 1.0 {
            break;
        }
    }
    drop(stream);
    let mono = mono.lock().map_err(|_| "recording failed")?;
    Ok(resample(&mono, rate, out_rate))
}

fn resample(input: &[f32], from: u32, to: u32) -> Vec<i16> {
    let step = from as f64 / to.max(1) as f64;
    (0..(input.len() as f64 / step) as usize)
        .map_while(|i| {
            let at = i as f64 * step;
            let (a, b) = (*input.get(at as usize)?, *input.get(at as usize + 1)?);
            let v = a + (b - a) * at.fract() as f32;
            Some((v.clamp(-1.0, 1.0) * 32767.0) as i16)
        })
        .collect()
}
