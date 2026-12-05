//! The engine as an audio callback runs it: messages in, blocks of audio out, and the events
//! the UI needs, including the voice count every few blocks.

use crate::engine::{Engine, Ev, Msg};

pub const MAX_VOICES: usize = 16;

pub struct Host {
    pub eng: Engine,
    frames: usize,
    last_count: usize,
}

impl Host {
    pub fn new(sr: f64) -> Host {
        Host {
            eng: Engine::new(sr, MAX_VOICES),
            frames: 0,
            last_count: 0,
        }
    }

    pub fn handle(&mut self, m: Msg) {
        self.eng.handle(m);
    }

    /// Render `l.len()` frames. Events land in `self.eng.events`; the result says whether any of
    /// them should wake the UI (anything but the song position).
    pub fn render(&mut self, l: &mut [f32], r: &mut [f32]) -> bool {
        self.eng.render(l, r);
        let mut wake = self.eng.events.iter().any(|e| !matches!(e, Ev::Pos(_)));
        self.frames += l.len();
        if self.frames >= 24 * 128 {
            self.frames = 0;
            let c = self.eng.active_count();
            if c != self.last_count {
                self.last_count = c;
                self.eng.events.push(Ev::Voices(c));
                wake = true;
            }
        }
        wake
    }
}
