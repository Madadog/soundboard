//! Audio output. On desktop the engine runs in a cpal stream's callback, on Android in an AAudio
//! stream's (`audio_android.rs`); on the web it runs in
//! an AudioWorklet (its own wasm module, `crates/worklet`, fed message batches as bytes), or,
//! where that is missing, in a ScriptProcessorNode on the page's thread. Messages from the UI go
//! over in one batch per frame; events come back and are drained each frame.

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use synth::engine::{Ev, Msg};
use synth::host::Host;

pub const SCOPE_LEN: usize = 2048;

/// The last [`SCOPE_LEN`] output samples (left channel), for the oscilloscope.
pub struct Scope {
    buf: Vec<f32>,
    pos: usize,
}
impl Scope {
    fn new() -> Self {
        Scope {
            buf: vec![0.0; SCOPE_LEN],
            pos: 0,
        }
    }
    fn push(&mut self, xs: &[f32]) {
        for &x in xs.iter().rev().take(SCOPE_LEN).rev() {
            self.buf[self.pos] = x;
            self.pos = (self.pos + 1) % SCOPE_LEN;
        }
    }
    /// Oldest to newest.
    pub fn copy_to(&self, out: &mut [f32; SCOPE_LEN]) {
        let (a, b) = self.buf.split_at(self.pos);
        out[..b.len()].copy_from_slice(b);
        out[b.len()..].copy_from_slice(a);
    }
}

/// The engine running in this process's own audio callback.
struct Render {
    host: Host,
    rx: Receiver<Vec<Msg>>,
    tx: Sender<Ev>,
    scope: Arc<Mutex<Scope>>,
    l: Vec<f32>,
    r: Vec<f32>,
    repaint: egui::Context,
}
impl Render {
    fn process(&mut self, n: usize) {
        while let Ok(batch) = self.rx.try_recv() {
            for m in batch {
                self.host.handle(m);
            }
        }
        if self.l.len() < n {
            self.l.resize(n, 0.0);
            self.r.resize(n, 0.0);
        }
        let wake = self.host.render(&mut self.l[..n], &mut self.r[..n]);
        for ev in self.host.eng.events.drain(..) {
            let _ = self.tx.send(ev);
        }
        if wake {
            // The UI shows notes the engine starts by itself (arpeggiator, sequencer).
            self.repaint.request_repaint();
        }
        if let Ok(mut s) = self.scope.try_lock() {
            s.push(&self.l[..n]);
        }
    }
}

/// The UI side of a [`Render`].
struct Local {
    tx: Sender<Vec<Msg>>,
    rx: Receiver<Ev>,
    scope: Arc<Mutex<Scope>>,
}
impl Local {
    fn send(&self, batch: Vec<Msg>) {
        let _ = self.tx.send(batch);
    }
    fn poll(&self, out: &mut Vec<Ev>) {
        while let Ok(e) = self.rx.try_recv() {
            out.push(e);
        }
    }
    fn scope_copy(&self, out: &mut [f32; SCOPE_LEN]) {
        if let Ok(s) = self.scope.lock() {
            s.copy_to(out);
        }
    }
}

fn local(sr: f64, repaint: egui::Context) -> (Render, Local) {
    let (tx_m, rx_m) = channel();
    let (tx_e, rx_e) = channel();
    let scope = Arc::new(Mutex::new(Scope::new()));
    let r = Render {
        host: Host::new(sr),
        rx: rx_m,
        tx: tx_e,
        scope: scope.clone(),
        l: vec![0.0; 4096],
        r: vec![0.0; 4096],
        repaint,
    };
    (r, Local { tx: tx_m, rx: rx_e, scope })
}

pub struct Audio {
    queue: Vec<Msg>,
    pub sample_rate: f64,
    pub voices: usize,
    pub idle: bool,
    backend: backend::Backend,
}

impl Audio {
    pub fn start(repaint: egui::Context) -> Result<Audio, String> {
        let (backend, sample_rate) = backend::start(repaint)?;
        Ok(Audio {
            queue: Vec::new(),
            sample_rate,
            voices: 0,
            idle: false,
            backend,
        })
    }

    /// What is making the sound: "cpal", "worklet", "script node", ...
    pub fn kind(&self) -> &'static str {
        self.backend.kind()
    }

    /// Queue a message; everything queued in one frame goes over as one batch, and repeated
    /// bend or slide updates for the same note collapse to the latest value.
    pub fn send(&mut self, m: Msg) {
        match &m {
            Msg::Bend(id, _) => {
                if let Some(slot) = self.queue.iter_mut().find(|q| matches!(q, Msg::Bend(i, _) if i == id)) {
                    *slot = m;
                    return;
                }
            }
            Msg::Expr(id, _) => {
                if let Some(slot) = self.queue.iter_mut().find(|q| matches!(q, Msg::Expr(i, _) if i == id)) {
                    *slot = m;
                    return;
                }
            }
            _ => {}
        }
        self.queue.push(m);
    }

    pub fn flush(&mut self) {
        if !self.queue.is_empty() {
            let q = std::mem::take(&mut self.queue);
            self.backend.send(q);
        }
    }

    pub fn poll(&mut self) -> Vec<Ev> {
        let mut out = Vec::new();
        self.backend.poll(&mut out);
        for e in &out {
            if let Ev::Voices(n) = e {
                self.voices = *n;
            }
        }
        out
    }

    pub fn scope_copy(&self, out: &mut [f32; SCOPE_LEN]) {
        self.backend.scope_copy(out);
    }

    /// Seconds between the engine rendering a sample and it being heard.
    pub fn output_latency(&self) -> f64 {
        self.backend.latency(self.sample_rate)
    }

    pub fn running(&self) -> bool {
        self.backend.running()
    }

    /// "running", "suspended", ...
    pub fn state(&self) -> String {
        self.backend.state()
    }

    pub fn suspend(&mut self) {
        self.idle = true;
        self.backend.suspend();
    }

    pub fn resume(&mut self) {
        self.idle = false;
        self.backend.resume();
    }
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
mod backend {
    use super::*;
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use cpal::{FromSample, SizedSample};
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

    pub struct Backend {
        stream: cpal::Stream,
        latency: Arc<AtomicU64>,
        playing: Arc<AtomicBool>,
        local: Local,
    }

    impl Backend {
        pub fn kind(&self) -> &'static str {
            "cpal"
        }
        pub fn send(&mut self, batch: Vec<Msg>) {
            self.local.send(batch);
        }
        pub fn poll(&mut self, out: &mut Vec<Ev>) {
            self.local.poll(out);
        }
        pub fn scope_copy(&self, out: &mut [f32; SCOPE_LEN]) {
            self.local.scope_copy(out);
        }
        pub fn latency(&self, _sr: f64) -> f64 {
            f64::from_bits(self.latency.load(Ordering::Relaxed))
        }
        pub fn running(&self) -> bool {
            self.playing.load(Ordering::Relaxed)
        }
        pub fn state(&self) -> String {
            if self.running() { "running" } else { "suspended" }.into()
        }
        pub fn suspend(&mut self) {
            if self.stream.pause().is_ok() {
                self.playing.store(false, Ordering::Relaxed);
            }
        }
        pub fn resume(&mut self) {
            if !self.running() && self.stream.play().is_ok() {
                self.playing.store(true, Ordering::Relaxed);
            }
        }
    }

    fn build<T: SizedSample + FromSample<f32>>(
        device: &cpal::Device,
        config: &cpal::StreamConfig,
        mut render: Render,
        latency: Arc<AtomicU64>,
    ) -> Result<cpal::Stream, cpal::BuildStreamError> {
        let ch = config.channels as usize;
        device.build_output_stream(
            config,
            move |data: &mut [T], info: &cpal::OutputCallbackInfo| {
                let n = data.len() / ch.max(1);
                render.process(n);
                for (i, frame) in data.chunks_mut(ch).enumerate() {
                    let (l, r) = (render.l[i], render.r[i]);
                    for (c, s) in frame.iter_mut().enumerate() {
                        *s = T::from_sample(match c {
                            0 => l,
                            1 => r,
                            _ => 0.0,
                        });
                    }
                }
                if ch == 1 {
                    for (i, s) in data.iter_mut().enumerate() {
                        *s = T::from_sample(0.5 * (render.l[i] + render.r[i]));
                    }
                }
                let ts = info.timestamp();
                if let Some(d) = ts.playback.duration_since(&ts.callback) {
                    latency.store(d.as_secs_f64().to_bits(), Ordering::Relaxed);
                }
            },
            |err| log::warn!("audio stream error: {err}"),
            None,
        )
    }

    pub fn start(repaint: egui::Context) -> Result<(Backend, f64), String> {
        let host = cpal::default_host();
        let device = host.default_output_device().ok_or("No audio output device was found.")?;
        let supported = device.default_output_config().map_err(|e| format!("The audio device has no usable output: {e}"))?;
        let sr = supported.sample_rate().0 as f64;
        let config: cpal::StreamConfig = supported.config();
        let (render, local) = super::local(sr, repaint);
        let latency = Arc::new(AtomicU64::new(0f64.to_bits()));
        let stream = match supported.sample_format() {
            cpal::SampleFormat::F32 => build::<f32>(&device, &config, render, latency.clone()),
            cpal::SampleFormat::I16 => build::<i16>(&device, &config, render, latency.clone()),
            cpal::SampleFormat::U16 => build::<u16>(&device, &config, render, latency.clone()),
            cpal::SampleFormat::I32 => build::<i32>(&device, &config, render, latency.clone()),
            cpal::SampleFormat::F64 => build::<f64>(&device, &config, render, latency.clone()),
            f => return Err(format!("Unsupported audio sample format {f}")),
        }
        .map_err(|e| format!("Audio could not start: {e}"))?;
        stream.play().map_err(|e| format!("Audio could not start: {e}"))?;
        Ok((
            Backend {
                stream,
                latency,
                playing: Arc::new(AtomicBool::new(true)),
                local,
            },
            sr,
        ))
    }
}

#[cfg(target_arch = "wasm32")]
#[path = "audio_web.rs"]
mod backend;

#[cfg(target_os = "android")]
#[path = "audio_android.rs"]
mod backend;
