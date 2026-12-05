//! Wavetables for the wavetable synth. Each table is a row of frames to morph across; each frame
//! is stored as a ladder of band-limited copies (mipmaps), one per octave, so a note reads a copy
//! whose harmonics all stay under the Nyquist frequency. Frames are drawn in the time domain,
//! taken to the spectrum with an FFT, cut to each level's harmonic count and brought back.
//! Reads use cubic (Catmull-Rom) interpolation.

use std::f64::consts::PI;
use std::sync::OnceLock;

/// Samples per frame.
pub const N: usize = 2048;
/// Frames per table: the morph position runs across them.
pub const FRAMES: usize = 9;
/// Band-limited copies per frame; level `l` keeps the first `1024 >> l` harmonics.
pub const LEVELS: usize = 11;
pub const TABLE_NAMES: [&str; 5] = ["Classic", "Pulse", "Sync", "Formant", "Fold"];
pub const TABLES: usize = TABLE_NAMES.len();
/// One stored copy: a guard sample before and two after, so a cubic read never wraps.
const STRIDE: usize = N + 3;

/// The waveform of table `table` at morph position `pos` (0..1), at phase `t` (0..1), before
/// band-limiting. Also draws the UI's thumbnails.
pub fn shape(table: usize, pos: f64, t: f64) -> f64 {
    let pos = pos.clamp(0.0, 1.0);
    let s = (2.0 * PI * t).sin();
    match table {
        // sine → triangle → saw → square → narrow pulse
        0 => {
            let seg = pos * 4.0;
            let k = (seg.floor() as usize).min(3);
            let x = seg - k as f64;
            let at = |k: usize| match k {
                0 => s,
                1 => 1.0 - 4.0 * (((t + 0.25) % 1.0) - 0.5).abs(),
                2 => 2.0 * ((t + 0.5) % 1.0) - 1.0,
                3 => {
                    if t < 0.5 {
                        1.0
                    } else {
                        -1.0
                    }
                }
                _ => {
                    if t < 0.125 {
                        1.0
                    } else {
                        -1.0
                    }
                }
            };
            at(k) * (1.0 - x) + at(k + 1) * x
        }
        // pulse width from 50% down to 4%
        1 => {
            let w = 0.5 - 0.46 * pos;
            if t < w {
                1.0
            } else {
                -1.0
            }
        }
        // a saw hard-synced to the frame, its own frequency rising from 1x to 6x
        2 => {
            let r = 1.0 + 5.0 * pos;
            2.0 * (r * t).fract() - 1.0
        }
        // a windowed sine burst whose cycle count sweeps up: a moving formant
        3 => {
            let k = 1.0 + 15.0 * pos;
            (2.0 * PI * k * t).sin() * (0.5 - 0.5 * (2.0 * PI * t).cos())
        }
        // a sine through a sine wavefolder, driven harder along the table
        _ => {
            let g = 1.0 + 7.0 * pos;
            (0.5 * PI * g * s).sin()
        }
    }
}

/// In-place radix-2 FFT of length `re.len()` (a power of two). Unscaled both ways.
fn fft(re: &mut [f64], im: &mut [f64], inverse: bool) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let sign = if inverse { 1.0 } else { -1.0 };
    let mut len = 2;
    while len <= n {
        let a = sign * 2.0 * PI / len as f64;
        let (wr, wi) = (a.cos(), a.sin());
        for start in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0, 0.0);
            for k in 0..len / 2 {
                let (i0, i1) = (start + k, start + k + len / 2);
                let (xr, xi) = (re[i1] * cr - im[i1] * ci, re[i1] * ci + im[i1] * cr);
                re[i1] = re[i0] - xr;
                im[i1] = im[i0] - xi;
                re[i0] += xr;
                im[i0] += xi;
                let t = cr * wr - ci * wi;
                ci = cr * wi + ci * wr;
                cr = t;
            }
        }
        len <<= 1;
    }
}

pub struct Tables {
    data: Vec<f32>,
}

impl Tables {
    fn build() -> Tables {
        let mut data = vec![0f32; TABLES * FRAMES * LEVELS * STRIDE];
        let (mut re, mut im) = (vec![0.0; N], vec![0.0; N]);
        let (mut br, mut bi) = (vec![0.0; N], vec![0.0; N]);
        for t in 0..TABLES {
            for f in 0..FRAMES {
                let pos = f as f64 / (FRAMES - 1) as f64;
                for (i, x) in re.iter_mut().enumerate() {
                    *x = shape(t, pos, i as f64 / N as f64);
                }
                im.fill(0.0);
                fft(&mut re, &mut im, false);
                let mut scale = 1.0;
                for l in 0..LEVELS {
                    let h = ((N / 2) >> l).min(N / 2 - 1);
                    br.fill(0.0);
                    bi.fill(0.0);
                    for k in 1..=h {
                        br[k] = re[k];
                        bi[k] = im[k];
                        br[N - k] = re[N - k];
                        bi[N - k] = im[N - k];
                    }
                    fft(&mut br, &mut bi, true);
                    if l == 0 {
                        // Every level shares the full-band copy's peak, so levels match in loudness.
                        let peak = br.iter().fold(0.0f64, |m, &x| m.max(x.abs())) / N as f64;
                        scale = if peak > 1e-9 { 1.0 / (peak * N as f64) } else { 0.0 };
                    }
                    let o = ((t * FRAMES + f) * LEVELS + l) * STRIDE;
                    let s = &mut data[o..o + STRIDE];
                    for i in 0..N {
                        s[i + 1] = (br[i] * scale) as f32;
                    }
                    s[0] = s[N];
                    s[N + 1] = s[1];
                    s[N + 2] = s[2];
                }
            }
        }
        Tables { data }
    }

    /// One stored copy, with its guard samples, for [`read`].
    #[inline]
    pub fn frame(&self, table: usize, frame: usize, level: usize) -> &[f32] {
        let o = ((table.min(TABLES - 1) * FRAMES + frame.min(FRAMES - 1)) * LEVELS + level.min(LEVELS - 1)) * STRIDE;
        &self.data[o..o + STRIDE]
    }
}

/// The shared tables, built the first time they are asked for (a few tens of milliseconds).
pub fn tables() -> &'static Tables {
    static T: OnceLock<Tables> = OnceLock::new();
    T.get_or_init(Tables::build)
}

/// The mip level for a phase increment (cycles per sample): the fullest copy whose top
/// harmonic stays below Nyquist.
#[inline]
pub fn level_for(inc: f64) -> usize {
    let x = inc.abs() * N as f64;
    if x <= 1.0 {
        0
    } else {
        (x.log2().ceil() as usize).min(LEVELS - 1)
    }
}

/// Cubic read of a stored copy at phase `ph` (0..1).
#[inline]
pub fn read(t: &[f32], ph: f64) -> f32 {
    let p = ph * N as f64;
    let i = (p as usize).min(N - 1);
    let f = (p - i as f64) as f32;
    let (xm1, x0, x1, x2) = (t[i], t[i + 1], t[i + 2], t[i + 3]);
    let c = (x1 - xm1) * 0.5;
    let v = x0 - x1;
    let w = c + v;
    let a = w + v + (x2 - x0) * 0.5;
    let b = w + a;
    ((a * f - b) * f + c) * f + x0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fft_round_trip() {
        let mut re: Vec<f64> = (0..64).map(|i| ((i * 7) % 11) as f64 - 5.0).collect();
        let orig = re.clone();
        let mut im = vec![0.0; 64];
        fft(&mut re, &mut im, false);
        fft(&mut re, &mut im, true);
        for (a, b) in re.iter().zip(orig) {
            assert!((a / 64.0 - b).abs() < 1e-9);
        }
    }

    #[test]
    fn levels_are_band_limited_and_normalised() {
        let t = tables();
        // The saw (Classic, middle frame) at full band peaks near 1.
        let saw = t.frame(0, 4, 0);
        let peak = saw.iter().fold(0f32, |m, &x| m.max(x.abs()));
        assert!((0.9..=1.0001).contains(&peak), "peak {peak}");
        // The top level holds only the fundamental: a sine.
        let top = t.frame(0, 4, LEVELS - 1);
        let a = top[N / 4 + 1] as f64;
        assert!(a.abs() > 0.3);
        for i in 0..N {
            let want = a * (2.0 * PI * i as f64 / N as f64).sin();
            assert!((top[i + 1] as f64 - want).abs() < 1e-3, "{i}");
        }
        // Guard samples wrap.
        assert_eq!(saw[0], saw[N]);
        assert_eq!(saw[N + 1], saw[1]);
    }

    #[test]
    fn level_choice() {
        assert_eq!(level_for(0.0), 0);
        assert_eq!(level_for(20.0 / 48000.0), 0);
        // 1 kHz at 48 kHz: 1024 harmonics would reach 1 MHz; 16 harmonics stay below 24 kHz.
        let l = level_for(1000.0 / 48000.0);
        assert!((1024 >> l) as f64 * 1000.0 <= 24000.0 && (1024 >> (l - 1)) as f64 * 1000.0 > 24000.0);
        assert_eq!(level_for(0.49), LEVELS - 1);
    }

    #[test]
    fn cubic_read_matches_a_sine() {
        let t = tables();
        let s = t.frame(0, 0, 0);
        for k in 0..100 {
            let ph = k as f64 / 100.0 + 0.0037;
            assert!((read(s, ph) as f64 - (2.0 * PI * ph).sin()).abs() < 1e-3);
        }
    }
}
