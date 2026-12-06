//! Audio on Android: an AAudio stream in low-latency mode (exclusive where the device allows
//! it), stereo float, its buffer kept at two bursts and grown by a burst whenever it runs dry.
//! When the output changes (headphones in or out) AAudio drops the stream; it is reopened at
//! the same sample rate on the next frame.

use super::*;
use ndk::audio::{
    AudioCallbackResult, AudioDirection, AudioFormat, AudioPerformanceMode, AudioSharingMode,
    AudioStream, AudioStreamBuilder,
};
use std::sync::atomic::{AtomicBool, Ordering};

type Shared = Arc<Mutex<Option<Render>>>;

pub struct Backend {
    stream: Option<AudioStream>,
    render: Shared,
    lost: Arc<AtomicBool>,
    repaint: egui::Context,
    sr: i32,
    playing: bool,
    xruns: i32,
    local: Local,
}

fn open(render: &Shared, lost: &Arc<AtomicBool>, repaint: &egui::Context, sr: Option<i32>) -> Result<AudioStream, String> {
    let attempt = |sharing: AudioSharingMode| -> ndk::audio::Result<AudioStream> {
        let (render, lost, repaint) = (render.clone(), lost.clone(), repaint.clone());
        let mut b = AudioStreamBuilder::new()?
            .direction(AudioDirection::Output)
            .performance_mode(AudioPerformanceMode::LowLatency)
            .sharing_mode(sharing)
            .format(AudioFormat::PCM_Float)
            .channel_count(2);
        if let Some(sr) = sr {
            b = b.sample_rate(sr);
        }
        b.data_callback(Box::new(move |_, data, frames| {
            let n = frames.max(0) as usize;
            // SAFETY: AAudio hands the callback `frames` frames of the format asked for, stereo f32.
            let out = unsafe { std::slice::from_raw_parts_mut(data.cast::<f32>(), n * 2) };
            match render.try_lock() {
                Ok(mut g) if g.is_some() => {
                    let r = g.as_mut().unwrap();
                    r.process(n);
                    for (i, f) in out.chunks_exact_mut(2).enumerate() {
                        f[0] = r.l[i];
                        f[1] = r.r[i];
                    }
                }
                _ => out.fill(0.0),
            }
            AudioCallbackResult::Continue
        }))
        .error_callback(Box::new(move |_, e| {
            log::warn!("audio stream error: {e:?}");
            lost.store(true, Ordering::Relaxed);
            repaint.request_repaint();
        }))
        .open_stream()
    };
    let usable = |s: &AudioStream| s.format() == AudioFormat::PCM_Float && s.channel_count() == 2;
    let s = match attempt(AudioSharingMode::Exclusive) {
        Ok(s) if usable(&s) => s,
        _ => attempt(AudioSharingMode::Shared).map_err(|e| format!("Audio could not start: {e:?}"))?,
    };
    if !usable(&s) {
        return Err("The audio output does not take stereo float samples.".into());
    }
    let burst = s.frames_per_burst();
    if burst > 0 {
        let _ = s.set_buffer_size_in_frames(2 * burst);
    }
    Ok(s)
}

pub fn start(repaint: egui::Context) -> Result<(Backend, f64), String> {
    let render: Shared = Arc::new(Mutex::new(None));
    let lost = Arc::new(AtomicBool::new(false));
    let stream = open(&render, &lost, &repaint, None)?;
    let sr = stream.sample_rate();
    let (r, local) = super::local(sr as f64, repaint.clone());
    *render.lock().map_err(|_| "audio lock poisoned")? = Some(r);
    stream.request_start().map_err(|e| format!("Audio could not start: {e:?}"))?;
    Ok((
        Backend {
            stream: Some(stream),
            render,
            lost,
            repaint,
            sr,
            playing: true,
            xruns: 0,
            local,
        },
        sr as f64,
    ))
}

impl Backend {
    pub fn kind(&self) -> &'static str {
        match &self.stream {
            Some(s) if s.sharing_mode() == AudioSharingMode::Exclusive => "aaudio exclusive",
            _ => "aaudio",
        }
    }
    pub fn send(&mut self, batch: Vec<Msg>) {
        self.local.send(batch);
    }
    pub fn poll(&mut self, out: &mut Vec<Ev>) {
        self.local.poll(out);
        if self.lost.swap(false, Ordering::Relaxed) {
            self.stream = None;
            match open(&self.render, &self.lost, &self.repaint, Some(self.sr)) {
                Ok(s) => {
                    if self.playing {
                        let _ = s.request_start();
                    }
                    self.xruns = 0;
                    self.stream = Some(s);
                }
                Err(e) => log::warn!("{e}"),
            }
        }
        // Underruns: give the buffer another burst, up to what the stream holds.
        if let Some(s) = &self.stream {
            let x = s.x_run_count();
            if x > self.xruns {
                self.xruns = x;
                let (size, burst, cap) = (s.buffer_size_in_frames(), s.frames_per_burst(), s.buffer_capacity_in_frames());
                if burst > 0 && size + burst <= cap {
                    let _ = s.set_buffer_size_in_frames(size + burst);
                }
            }
        }
    }
    pub fn scope_copy(&self, out: &mut [f32; SCOPE_LEN]) {
        self.local.scope_copy(out);
    }
    /// The buffer's length; the hardware adds a little more.
    pub fn latency(&self, sr: f64) -> f64 {
        self.stream.as_ref().map_or(0.0, |s| s.buffer_size_in_frames().max(0) as f64 / sr)
    }
    pub fn running(&self) -> bool {
        self.playing && self.stream.is_some()
    }
    pub fn state(&self) -> String {
        if self.running() { "running" } else { "suspended" }.into()
    }
    pub fn suspend(&mut self) {
        if let Some(s) = &self.stream {
            if s.request_pause().is_ok() {
                self.playing = false;
            }
        }
    }
    pub fn resume(&mut self) {
        if self.playing {
            return;
        }
        if let Some(s) = &self.stream {
            if s.request_start().is_ok() {
                self.playing = true;
            }
        } else {
            // A lost stream that could not be reopened: try again now.
            self.playing = true;
            self.lost.store(true, Ordering::Relaxed);
        }
    }
}
