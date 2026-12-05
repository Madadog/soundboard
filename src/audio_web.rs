//! Web audio. The engine runs in an AudioWorklet: `worklet.js` instantiates the engine's own
//! small wasm module (built from `crates/worklet`) on the audio thread, takes message batches
//! as bytes from the port and posts event bytes back. Loading takes a moment, so batches sent
//! meanwhile wait and go over once it is ready. Where AudioWorklet is missing or fails to load,
//! the engine runs here instead, in a ScriptProcessorNode.

use super::*;
use crate::platform;
use std::cell::RefCell;
use std::rc::Rc;
use synth::codec;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use web_sys::{AnalyserNode, AudioContext, AudioProcessingEvent, AudioWorkletNode, AudioWorkletNodeOptions, MessageEvent, ScriptProcessorNode};

/// The ScriptProcessorNode's buffer, in frames.
const BUF: u32 = 1024;
/// An AudioWorklet renders this many frames at a time.
const QUANTUM: u32 = 128;

/// The worklet's files, named by the build script after their contents so a new version is
/// never mixed with a cached old one.
const WORKLET_JS: &str = match option_env!("SYNTH_WORKLET_JS") {
    Some(s) => s,
    None => "worklet.js",
};
const WORKLET_WASM: &str = match option_env!("SYNTH_WORKLET_WASM") {
    Some(s) => s,
    None => "synth.wasm",
};

enum Mode {
    Loading(Vec<Vec<Msg>>),
    Worklet {
        node: AudioWorkletNode,
        analyser: AnalyserNode,
        _on_msg: Closure<dyn FnMut(MessageEvent)>,
    },
    Script {
        local: Local,
        _node: ScriptProcessorNode,
        _cb: Closure<dyn FnMut(AudioProcessingEvent)>,
    },
    Failed,
}

struct Shared {
    mode: Mode,
    events: Vec<Ev>,
}

pub struct Backend {
    ctx: AudioContext,
    sh: Rc<RefCell<Shared>>,
}

fn post(node: &AudioWorkletNode, batch: &[Msg]) {
    let bytes = codec::encode_msgs(batch);
    let arr = js_sys::Uint8Array::from(&bytes[..]);
    if let Ok(port) = node.port() {
        let _ = port.post_message_with_transferable(&arr, &js_sys::Array::of1(&arr.buffer()));
    }
}

impl Backend {
    pub fn kind(&self) -> &'static str {
        match self.sh.borrow().mode {
            Mode::Loading(_) => "loading",
            Mode::Worklet { .. } => "worklet",
            Mode::Script { .. } => "script node",
            Mode::Failed => "failed",
        }
    }
    pub fn send(&mut self, batch: Vec<Msg>) {
        match &mut self.sh.borrow_mut().mode {
            Mode::Loading(q) => q.push(batch),
            Mode::Worklet { node, .. } => post(node, &batch),
            Mode::Script { local, .. } => local.send(batch),
            Mode::Failed => {}
        }
    }
    pub fn poll(&mut self, out: &mut Vec<Ev>) {
        let mut sh = self.sh.borrow_mut();
        out.append(&mut sh.events);
        if let Mode::Script { local, .. } = &sh.mode {
            local.poll(out);
        }
    }
    pub fn scope_copy(&self, out: &mut [f32; SCOPE_LEN]) {
        match &self.sh.borrow().mode {
            Mode::Worklet { analyser, .. } => analyser.get_float_time_domain_data(&mut out[..]),
            Mode::Script { local, .. } => local.scope_copy(out),
            _ => out.fill(0.0),
        }
    }
    pub fn latency(&self, sr: f64) -> f64 {
        let get = |k: &str| js_sys::Reflect::get(&self.ctx, &JsValue::from_str(k)).ok().and_then(|v| v.as_f64()).unwrap_or(0.0);
        let block = match self.sh.borrow().mode {
            Mode::Script { .. } => BUF,
            _ => QUANTUM,
        };
        get("outputLatency") + get("baseLatency") + block as f64 / sr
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

pub fn start(repaint: egui::Context) -> Result<(Backend, f64), String> {
    let ctx = platform::audio_context().ok_or("This browser has no Web Audio support, so the synth cannot make sound here.")?;
    let sr = ctx.sample_rate() as f64;
    let sh = Rc::new(RefCell::new(Shared {
        mode: Mode::Loading(Vec::new()),
        events: Vec::new(),
    }));
    let _ = ctx.resume();
    {
        let (ctx, sh) = (ctx.clone(), sh.clone());
        wasm_bindgen_futures::spawn_local(async move {
            let mode = match load_worklet(&ctx, &sh, &repaint).await {
                Ok(m) => m,
                Err(e) => {
                    log::warn!("AudioWorklet unavailable ({e}); running the synth on the page thread instead");
                    script_node(&ctx, sr, repaint.clone()).unwrap_or(Mode::Failed)
                }
            };
            let old = std::mem::replace(&mut sh.borrow_mut().mode, Mode::Failed);
            let pending = match old {
                Mode::Loading(q) => q,
                _ => Vec::new(),
            };
            let mut s = sh.borrow_mut();
            s.mode = mode;
            for batch in pending {
                match &s.mode {
                    Mode::Worklet { node, .. } => post(node, &batch),
                    Mode::Script { local, .. } => local.send(batch),
                    _ => {}
                }
            }
            drop(s);
            repaint.request_repaint();
        });
    }
    Ok((Backend { ctx, sh }, sr))
}

fn js_err(v: JsValue) -> String {
    v.as_string()
        .or_else(|| v.dyn_ref::<js_sys::Error>().map(|e| String::from(e.message())))
        .unwrap_or_else(|| format!("{v:?}"))
}

async fn load_worklet(ctx: &AudioContext, sh: &Rc<RefCell<Shared>>, repaint: &egui::Context) -> Result<Mode, String> {
    let worklet = ctx.audio_worklet().map_err(|_| "no AudioWorklet in this browser or page".to_string())?;
    let win = web_sys::window().ok_or("no window")?;
    // Fetch the engine module and load the processor script at the same time.
    let fetch = JsFuture::from(win.fetch_with_str(WORKLET_WASM));
    let add = JsFuture::from(worklet.add_module(WORKLET_JS).map_err(js_err)?);
    let resp: web_sys::Response = fetch.await.map_err(js_err)?.dyn_into().map_err(js_err)?;
    if !resp.ok() {
        return Err(format!("{WORKLET_WASM}: HTTP {}", resp.status()));
    }
    let wasm = JsFuture::from(resp.array_buffer().map_err(js_err)?).await.map_err(js_err)?;
    add.await.map_err(js_err)?;

    let opts = AudioWorkletNodeOptions::new();
    opts.set_number_of_inputs(0);
    opts.set_number_of_outputs(1);
    opts.set_output_channel_count(&js_sys::Array::of1(&JsValue::from(2)));
    let po = js_sys::Object::new();
    js_sys::Reflect::set(&po, &"wasm".into(), &wasm).map_err(js_err)?;
    opts.set_processor_options(Some(&po));
    let node = AudioWorkletNode::new_with_options(ctx, "synth", &opts).map_err(js_err)?;
    let port = node.port().map_err(js_err)?;

    // The processor says "ready" once the engine is instantiated, or why it could not be.
    let ready = js_sys::Promise::new(&mut |resolve, _reject| {
        let cb = Closure::once_into_js(move |e: MessageEvent| {
            let _ = resolve.call1(&JsValue::NULL, &e.data());
        });
        port.set_onmessage(Some(cb.unchecked_ref()));
    });
    let first = JsFuture::from(ready).await.map_err(js_err)?;
    if first.as_string().as_deref() != Some("ready") {
        return Err(first.as_string().unwrap_or_else(|| "the processor did not start".into()));
    }

    let on_msg = {
        let (sh, repaint) = (sh.clone(), repaint.clone());
        Closure::<dyn FnMut(MessageEvent)>::new(move |e: MessageEvent| {
            let data = e.data();
            let Some(arr) = data.dyn_ref::<js_sys::Uint8Array>() else {
                if let Some(s) = data.as_string() {
                    log::error!("audio worklet: {s}");
                }
                return;
            };
            let bytes = arr.to_vec();
            let mut wake = false;
            let mut s = sh.borrow_mut();
            codec::decode_evs(&bytes, |ev| {
                wake |= !matches!(ev, Ev::Pos(_));
                s.events.push(ev);
            });
            drop(s);
            if wake {
                repaint.request_repaint();
            }
        })
    };
    port.set_onmessage(Some(on_msg.as_ref().unchecked_ref()));

    let analyser = ctx.create_analyser().map_err(js_err)?;
    analyser.set_fft_size(SCOPE_LEN as u32);
    node.connect_with_audio_node(&ctx.destination()).map_err(js_err)?;
    node.connect_with_audio_node(&analyser).map_err(js_err)?;
    Ok(Mode::Worklet {
        node,
        analyser,
        _on_msg: on_msg,
    })
}

fn script_node(ctx: &AudioContext, sr: f64, repaint: egui::Context) -> Option<Mode> {
    let (mut render, local) = super::local(sr, repaint);
    let node = ctx
        .create_script_processor_with_buffer_size_and_number_of_input_channels_and_number_of_output_channels(BUF, 0, 2)
        .ok()?;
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
    node.connect_with_audio_node(&ctx.destination()).ok()?;
    Some(Mode::Script { local, _node: node, _cb: cb })
}
