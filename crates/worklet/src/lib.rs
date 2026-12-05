//! The sound engine as a plain WebAssembly module (no JavaScript glue, no imports) for the web
//! version's AudioWorklet (`web/worklet.js`). The processor calls these with numbers only:
//! messages arrive as bytes written into [`in_buf`], audio and event bytes are read back from
//! the module's memory.

use std::cell::RefCell;
use synth::codec;
use synth::host::Host;

struct State {
    host: Host,
    inbuf: Vec<u8>,
    l: Vec<f32>,
    r: Vec<f32>,
    ev: Vec<u8>,
}

thread_local! {
    static S: RefCell<Option<State>> = const { RefCell::new(None) };
}

/// Create the engine for this sample rate.
#[no_mangle]
pub extern "C" fn init(sr: f64) {
    S.with(|s| {
        *s.borrow_mut() = Some(State {
            host: Host::new(sr),
            inbuf: Vec::new(),
            l: vec![0.0; 128],
            r: vec![0.0; 128],
            ev: Vec::with_capacity(256),
        })
    });
}

/// A buffer of `len` bytes for the next message batch.
#[no_mangle]
pub extern "C" fn in_buf(len: u32) -> *mut u8 {
    S.with(|s| match s.borrow_mut().as_mut() {
        Some(st) => {
            st.inbuf.clear();
            st.inbuf.resize(len as usize, 0);
            st.inbuf.as_mut_ptr()
        }
        None => std::ptr::null_mut(),
    })
}

/// Apply the batch written into [`in_buf`].
#[no_mangle]
pub extern "C" fn handle(len: u32) {
    S.with(|s| {
        if let Some(st) = s.borrow_mut().as_mut() {
            let n = (len as usize).min(st.inbuf.len());
            let host = &mut st.host;
            codec::decode_msgs(&st.inbuf[..n], |m| host.handle(m));
        }
    });
}

/// Render `frames` frames into [`out_l`] and [`out_r`]; returns the number of event bytes
/// waiting at [`ev_ptr`].
#[no_mangle]
pub extern "C" fn render(frames: u32) -> u32 {
    S.with(|s| {
        let mut s = s.borrow_mut();
        let Some(st) = s.as_mut() else { return 0 };
        let n = frames as usize;
        if st.l.len() < n {
            st.l.resize(n, 0.0);
            st.r.resize(n, 0.0);
        }
        st.host.render(&mut st.l[..n], &mut st.r[..n]);
        st.ev.clear();
        let mut w = codec::Writer(std::mem::take(&mut st.ev));
        for e in st.host.eng.events.drain(..) {
            w.ev(&e);
        }
        st.ev = w.0;
        st.ev.len() as u32
    })
}

#[no_mangle]
pub extern "C" fn out_l() -> *const f32 {
    S.with(|s| s.borrow().as_ref().map_or(std::ptr::null(), |st| st.l.as_ptr()))
}

#[no_mangle]
pub extern "C" fn out_r() -> *const f32 {
    S.with(|s| s.borrow().as_ref().map_or(std::ptr::null(), |st| st.r.as_ptr()))
}

#[no_mangle]
pub extern "C" fn ev_ptr() -> *const u8 {
    S.with(|s| s.borrow().as_ref().map_or(std::ptr::null(), |st| st.ev.as_ptr()))
}
