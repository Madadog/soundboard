//! Audio output. The engine runs on the audio callback (a cpal stream on desktop, a
//! ScriptProcessorNode on the web) and talks to the UI over channels: messages go in batched
//! once per UI frame, events come back and are drained each frame.

use crate::engine::{Engine, Ev, Msg};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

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

/// What runs inside the audio callback.
struct Render {
    eng: Engine,
    rx: Receiver<Vec<Msg>>,
    tx: Sender<Ev>,
    scope: Arc<Mutex<Scope>>,
    l: Vec<f32>,
    r: Vec<f32>,
    frames: usize,
    last_count: usize,
    repaint: egui::Context,
}
impl Render {
    fn process(&mut self, n: usize) {
        while let Ok(batch) = self.rx.try_recv() {
            for m in batch {
                self.eng.handle(m);
            }
        }
        if self.l.len() < n {
            self.l.resize(n, 0.0);
            self.r.resize(n, 0.0);
        }
        self.eng.render(&mut self.l[..n], &mut self.r[..n]);
        let mut wake = false;
        for ev in self.eng.events.drain(..) {
            wake |= !matches!(ev, Ev::Pos(_));
            let _ = self.tx.send(ev);
        }
        self.frames += n;
        if self.frames >= 24 * 128 {
            self.frames = 0;
            let c = self.eng.active_count();
            if c != self.last_count {
                self.last_count = c;
                let _ = self.tx.send(Ev::Voices(c));
                wake = true;
            }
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

pub struct Audio {
    tx: Sender<Vec<Msg>>,
    rx: Receiver<Ev>,
    queue: Vec<Msg>,
    pub scope: Arc<Mutex<Scope>>,
    pub sample_rate: f64,
    pub kind: &'static str,
    pub voices: usize,
    pub idle: bool,
    backend: backend::Backend,
}

fn parts(sr: f64, repaint: egui::Context) -> (Render, Sender<Vec<Msg>>, Receiver<Ev>, Arc<Mutex<Scope>>) {
    let (tx_m, rx_m) = channel();
    let (tx_e, rx_e) = channel();
    let scope = Arc::new(Mutex::new(Scope::new()));
    let r = Render {
        eng: Engine::new(sr, 16),
        rx: rx_m,
        tx: tx_e,
        scope: scope.clone(),
        l: vec![0.0; 4096],
        r: vec![0.0; 4096],
        frames: 0,
        last_count: 0,
        repaint,
    };
    (r, tx_m, rx_e, scope)
}

impl Audio {
    pub fn start(repaint: egui::Context) -> Result<Audio, String> {
        backend::start(repaint)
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
            let _ = self.tx.send(q);
        }
    }

    pub fn poll(&mut self) -> Vec<Ev> {
        let mut out = Vec::new();
        while let Ok(e) = self.rx.try_recv() {
            if let Ev::Voices(n) = e {
                self.voices = n;
            }
            out.push(e);
        }
        out
    }

    pub fn scope_copy(&self, out: &mut [f32; SCOPE_LEN]) {
        if let Ok(s) = self.scope.lock() {
            s.copy_to(out);
        }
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

#[cfg(not(target_arch = "wasm32"))]
mod backend {
    use super::*;
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use cpal::{FromSample, SizedSample};
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

    pub struct Backend {
        stream: cpal::Stream,
        latency: Arc<AtomicU64>,
        playing: Arc<AtomicBool>,
    }

    impl Backend {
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

    pub fn start(repaint: egui::Context) -> Result<Audio, String> {
        let host = cpal::default_host();
        let device = host.default_output_device().ok_or("No audio output device was found.")?;
        let supported = device.default_output_config().map_err(|e| format!("The audio device has no usable output: {e}"))?;
        let sr = supported.sample_rate().0 as f64;
        let config: cpal::StreamConfig = supported.config();
        let (render, tx, rx, scope) = parts(sr, repaint);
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
        Ok(Audio {
            tx,
            rx,
            queue: Vec::new(),
            scope,
            sample_rate: sr,
            kind: "cpal",
            voices: 0,
            idle: false,
            backend: Backend {
                stream,
                latency,
                playing: Arc::new(AtomicBool::new(true)),
            },
        })
    }
}

#[cfg(target_arch = "wasm32")]
mod backend {
    use super::*;
    use crate::platform;
    use wasm_bindgen::prelude::*;
    use wasm_bindgen::JsCast;
    use web_sys::{AudioContext, AudioProcessingEvent, ScriptProcessorNode};

    const BUF: u32 = 1024;

    pub struct Backend {
        ctx: AudioContext,
        _node: ScriptProcessorNode,
        _cb: Closure<dyn FnMut(AudioProcessingEvent)>,
    }

    impl Backend {
        pub fn latency(&self, sr: f64) -> f64 {
            let get = |k: &str| js_sys::Reflect::get(&self.ctx, &JsValue::from_str(k)).ok().and_then(|v| v.as_f64()).unwrap_or(0.0);
            get("outputLatency") + get("baseLatency") + BUF as f64 / sr
        }
        pub fn running(&self) -> bool {
            self.ctx.state() == web_sys::AudioContextState::Running
        }
        pub fn state(&self) -> String {
            match self.ctx.state() {
                web_sys::AudioContextState::Running => "running",
                web_sys::AudioContextState::Suspended => "suspended",
                web_sys::AudioContextState::Closed => "closed",
                _ => "…",
            }
            .into()
        }
        pub fn suspend(&mut self) {
            let _ = self.ctx.suspend();
        }
        pub fn resume(&mut self) {
            if !self.running() {
                let _ = self.ctx.resume();
            }
        }
    }

    pub fn start(repaint: egui::Context) -> Result<Audio, String> {
        let ctx = platform::audio_context().ok_or("This browser has no Web Audio support, so the synth cannot make sound here.")?;
        let sr = ctx.sample_rate() as f64;
        let (mut render, tx, rx, scope) = parts(sr, repaint);
        let node = ctx
            .create_script_processor_with_buffer_size_and_number_of_input_channels_and_number_of_output_channels(BUF, 0, 2)
            .map_err(|_| "Audio could not start in this browser.".to_string())?;
        let cb = Closure::<dyn FnMut(AudioProcessingEvent)>::new(move |ev: AudioProcessingEvent| {
            let Ok(ob) = ev.output_buffer() else { return };
            let n = ob.length() as usize;
            render.process(n);
            let _ = ob.copy_to_channel(&render.l[..n], 0);
            if ob.number_of_channels() > 1 {
                let _ = ob.copy_to_channel(&render.r[..n], 1);
            }
        });
        node.set_onaudioprocess(Some(cb.as_ref().unchecked_ref()));
        node.connect_with_audio_node(&ctx.destination())
            .map_err(|_| "Audio could not start in this browser.".to_string())?;
        let _ = ctx.resume();
        Ok(Audio {
            tx,
            rx,
            queue: Vec::new(),
            scope,
            sample_rate: sr,
            kind: "script node",
            voices: 0,
            idle: false,
            backend: Backend { ctx, _node: node, _cb: cb },
        })
    }
}
