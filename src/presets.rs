//! Synth parameters, their defaults and the factory presets.

use std::ops::{Index, IndexMut};

macro_rules! params {
    ($($var:ident = $key:literal),* $(,)?) => {
        /// One synth parameter. The string keys match the web version's saved patches.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum P { $($var),* }
        impl P {
            pub const ALL: &'static [P] = &[$(P::$var),*];
            pub fn key(self) -> &'static str {
                match self { $(P::$var => $key),* }
            }
            #[cfg(test)]
            pub fn from_key(k: &str) -> Option<P> {
                match k { $($key => Some(P::$var),)* _ => None }
            }
        }
    };
}

params! {
    MCoarse = "mCoarse", MFine = "mFine", MWave = "mWave", MIndex = "mIndex", MFb = "mFb",
    MA = "mA", MD = "mD", MS = "mS", MR = "mR", MVel = "mVel", MKey = "mKey",
    CCoarse = "cCoarse", CFine = "cFine", CWave = "cWave", CA = "cA", CD = "cD", CS = "cS", CR = "cR", CVel = "cVel",
    LWave = "lWave", LRate = "lRate", LDelay = "lDelay", LSync = "lSync", LPitch = "lPitch", LIndex = "lIndex", LAmp = "lAmp",
    SIndex = "sIndex", SVib = "sVib", SPitch = "sPitch", SFb = "sFb", SAmp = "sAmp", SRate = "sRate",
    Tune = "tune", Vol = "vol", Rev = "rev",
}

pub const NPARAMS: usize = 35;

/// A full patch: one value per [`P`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Patch(pub [f64; NPARAMS]);

impl Index<P> for Patch {
    type Output = f64;
    fn index(&self, p: P) -> &f64 {
        &self.0[p as usize]
    }
}
impl IndexMut<P> for Patch {
    fn index_mut(&mut self, p: P) -> &mut f64 {
        &mut self.0[p as usize]
    }
}

impl Patch {
    pub fn apply(&mut self, pairs: &[(P, f64)]) {
        for &(k, v) in pairs {
            self[k] = v;
        }
    }
    /// The engine's own starting values (before any patch is sent).
    pub fn engine_initial() -> Patch {
        use P::*;
        let mut p = Patch([0.0; NPARAMS]);
        p.apply(&[
            (MCoarse, 1.0),
            (MFine, 0.0),
            (MWave, 0.0),
            (MIndex, 2.0),
            (MFb, 0.0),
            (MA, 0.0),
            (MD, 1.0),
            (MS, 0.2),
            (MR, 0.5),
            (MVel, 0.5),
            (MKey, 0.5),
            (CCoarse, 1.0),
            (CFine, 0.0),
            (CWave, 0.0),
            (CA, 0.002),
            (CD, 2.0),
            (CS, 0.3),
            (CR, 0.5),
            (CVel, 0.5),
            (LWave, 0.0),
            (LRate, 5.0),
            (LDelay, 0.0),
            (LSync, 1.0),
            (LPitch, 0.0),
            (LIndex, 0.0),
            (LAmp, 0.0),
            (SIndex, 0.0),
            (SVib, 0.0),
            (SPitch, 0.0),
            (SFb, 0.0),
            (SAmp, 0.0),
            (SRate, 0.0),
            (Tune, 440.0),
            (Vol, 0.8),
            (Rev, 0.2),
        ]);
        p
    }
}

/// LFO and slide routing. Presets that leave these out get these values.
pub const MOD_DEFAULT: &[(P, f64)] = &[
    (P::LWave, 0.0),
    (P::LRate, 5.5),
    (P::LDelay, 0.0),
    (P::LSync, 1.0),
    (P::LPitch, 0.0),
    (P::LIndex, 0.0),
    (P::LAmp, 0.0),
    (P::SIndex, 1.5),
    (P::SVib, 0.0),
    (P::SPitch, 0.0),
    (P::SFb, 0.0),
    (P::SAmp, 0.0),
    (P::SRate, 0.0),
];

const SYNTH_BASE: &[(P, f64)] = &[
    (P::MCoarse, 1.0),
    (P::MFine, 0.0),
    (P::MWave, 0.0),
    (P::MIndex, 1.5),
    (P::MFb, 0.0),
    (P::MA, 0.0),
    (P::MD, 1.2),
    (P::MS, 0.4),
    (P::MR, 0.4),
    (P::MVel, 0.5),
    (P::MKey, 0.4),
    (P::CCoarse, 1.0),
    (P::CFine, 0.0),
    (P::CWave, 0.0),
    (P::CA, 0.003),
    (P::CD, 1.5),
    (P::CS, 0.6),
    (P::CR, 0.4),
    (P::CVel, 0.5),
    (P::Vol, 0.8),
    (P::Rev, 0.2),
    (P::Tune, 440.0),
];

/// The default patch: the base values plus the modulation defaults.
pub fn synth_default() -> Patch {
    let mut p = Patch([0.0; NPARAMS]);
    p.apply(SYNTH_BASE);
    p.apply(MOD_DEFAULT);
    p
}

/// Classic two-operator recipes. Times are seconds (decay/release = time to fall 60 dB).
/// lPitch and sVib are in cents, sIndex and sRate in octaves, sPitch in semitones.
pub struct Preset {
    pub name: &'static str,
    pub params: &'static [(P, f64)],
}

use P::*;
pub const PRESETS: &[Preset] = &[
    Preset {
        name: "E-Piano",
        params: &[
            (MCoarse, 1.0),
            (MFine, 0.0),
            (MWave, 0.0),
            (MIndex, 1.9),
            (MFb, 0.08),
            (MA, 0.0),
            (MD, 1.6),
            (MS, 0.08),
            (MR, 0.5),
            (MVel, 0.85),
            (MKey, 0.6),
            (CCoarse, 1.0),
            (CFine, 0.0),
            (CWave, 0.0),
            (CA, 0.002),
            (CD, 3.6),
            (CS, 0.0),
            (CR, 0.45),
            (CVel, 0.55),
            (Rev, 0.22),
            (LRate, 4.5),
            (SIndex, 1.5),
        ],
    },
    Preset {
        name: "Bell",
        params: &[
            (MCoarse, 1.0),
            (MFine, 40.0),
            (MWave, 0.0),
            (MIndex, 5.5),
            (MFb, 0.0),
            (MA, 0.0),
            (MD, 5.0),
            (MS, 0.0),
            (MR, 3.5),
            (MVel, 0.5),
            (MKey, 0.4),
            (CCoarse, 1.0),
            (CFine, 0.0),
            (CWave, 0.0),
            (CA, 0.001),
            (CD, 7.0),
            (CS, 0.0),
            (CR, 4.0),
            (CVel, 0.45),
            (Rev, 0.35),
            (SIndex, 1.2),
        ],
    },
    Preset {
        name: "FM Bass",
        params: &[
            (MCoarse, 1.0),
            (MFine, 0.0),
            (MWave, 0.0),
            (MIndex, 3.0),
            (MFb, 0.42),
            (MA, 0.0),
            (MD, 0.35),
            (MS, 0.22),
            (MR, 0.12),
            (MVel, 0.6),
            (MKey, 0.2),
            (CCoarse, 1.0),
            (CFine, 0.0),
            (CWave, 0.0),
            (CA, 0.001),
            (CD, 1.6),
            (CS, 0.5),
            (CR, 0.12),
            (CVel, 0.4),
            (Rev, 0.06),
            (SIndex, 1.5),
            (SFb, 0.4),
        ],
    },
    Preset {
        name: "Brass",
        params: &[
            (MCoarse, 1.0),
            (MFine, 0.0),
            (MWave, 0.0),
            (MIndex, 3.6),
            (MFb, 0.3),
            (MA, 0.08),
            (MD, 0.6),
            (MS, 0.6),
            (MR, 0.2),
            (MVel, 0.6),
            (MKey, 0.55),
            (CCoarse, 1.0),
            (CFine, 0.0),
            (CWave, 0.0),
            (CA, 0.045),
            (CD, 0.8),
            (CS, 0.85),
            (CR, 0.22),
            (CVel, 0.35),
            (Rev, 0.2),
            (LRate, 5.4),
            (LDelay, 0.6),
            (LPitch, 14.0),
            (SIndex, 1.2),
            (SVib, 25.0),
        ],
    },
    Preset {
        name: "Organ",
        params: &[
            (MCoarse, 2.0),
            (MFine, 0.0),
            (MWave, 0.0),
            (MIndex, 0.9),
            (MFb, 0.1),
            (MA, 0.0),
            (MD, 0.3),
            (MS, 1.0),
            (MR, 0.12),
            (MVel, 0.0),
            (MKey, 0.2),
            (CCoarse, 1.0),
            (CFine, 0.0),
            (CWave, 0.0),
            (CA, 0.006),
            (CD, 0.3),
            (CS, 1.0),
            (CR, 0.09),
            (CVel, 0.1),
            (Rev, 0.28),
            (LRate, 2.3),
            (LSync, 0.0),
            (LPitch, 5.0),
            (LAmp, 0.18),
            (SIndex, 0.6),
            (SRate, 1.6),
        ],
    },
    Preset {
        name: "Clav",
        params: &[
            (MCoarse, 3.0),
            (MFine, 0.0),
            (MWave, 0.0),
            (MIndex, 4.2),
            (MFb, 0.15),
            (MA, 0.0),
            (MD, 0.22),
            (MS, 0.06),
            (MR, 0.1),
            (MVel, 0.8),
            (MKey, 0.5),
            (CCoarse, 1.0),
            (CFine, 0.0),
            (CWave, 1.0),
            (CA, 0.001),
            (CD, 1.1),
            (CS, 0.0),
            (CR, 0.09),
            (CVel, 0.6),
            (Rev, 0.1),
            (SIndex, 1.8),
        ],
    },
    Preset {
        name: "Marimba",
        params: &[
            (MCoarse, 4.0),
            (MFine, 0.0),
            (MWave, 0.0),
            (MIndex, 2.6),
            (MFb, 0.0),
            (MA, 0.0),
            (MD, 0.07),
            (MS, 0.0),
            (MR, 0.05),
            (MVel, 0.7),
            (MKey, 0.4),
            (CCoarse, 1.0),
            (CFine, 0.0),
            (CWave, 0.0),
            (CA, 0.001),
            (CD, 0.9),
            (CS, 0.0),
            (CR, 0.3),
            (CVel, 0.6),
            (Rev, 0.25),
            (SIndex, 1.0),
        ],
    },
    Preset {
        name: "Chip Lead",
        params: &[
            (MCoarse, 1.0),
            (MFine, 0.0),
            (MWave, 2.0),
            (MIndex, 1.8),
            (MFb, 0.55),
            (MA, 0.0),
            (MD, 0.8),
            (MS, 0.6),
            (MR, 0.15),
            (MVel, 0.4),
            (MKey, 0.3),
            (CCoarse, 1.0),
            (CFine, 0.0),
            (CWave, 3.0),
            (CA, 0.002),
            (CD, 1.2),
            (CS, 0.75),
            (CR, 0.12),
            (CVel, 0.3),
            (Rev, 0.15),
            (LWave, 1.0),
            (LRate, 6.0),
            (SIndex, 1.4),
            (SVib, 45.0),
        ],
    },
    Preset {
        name: "Glass Pad",
        params: &[
            (MCoarse, 2.0),
            (MFine, 1.0),
            (MWave, 0.0),
            (MIndex, 1.4),
            (MFb, 0.12),
            (MA, 1.4),
            (MD, 2.5),
            (MS, 0.55),
            (MR, 2.0),
            (MVel, 0.3),
            (MKey, 0.4),
            (CCoarse, 1.0),
            (CFine, 0.0),
            (CWave, 0.0),
            (CA, 0.8),
            (CD, 3.0),
            (CS, 0.8),
            (CR, 2.4),
            (CVel, 0.3),
            (Rev, 0.5),
            (LWave, 1.0),
            (LRate, 0.35),
            (LSync, 0.0),
            (LIndex, 0.35),
            (SIndex, 1.0),
            (SVib, 10.0),
        ],
    },
    Preset {
        name: "Init",
        params: &[
            (MCoarse, 1.0),
            (MFine, 0.0),
            (MWave, 0.0),
            (MIndex, 0.0),
            (MFb, 0.0),
            (MA, 0.0),
            (MD, 1.0),
            (MS, 1.0),
            (MR, 0.3),
            (MVel, 0.0),
            (MKey, 0.0),
            (CCoarse, 1.0),
            (CFine, 0.0),
            (CWave, 0.0),
            (CA, 0.003),
            (CD, 1.0),
            (CS, 0.7),
            (CR, 0.3),
            (CVel, 0.5),
            (Rev, 0.15),
            (SIndex, 0.0),
        ],
    },
];

pub fn preset(name: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.name == name)
}

/// A patch made from the defaults, then the modulation defaults, then a preset.
pub fn patch_for(name: &str) -> Patch {
    let mut p = synth_default();
    p.apply(MOD_DEFAULT);
    if let Some(pr) = preset(name) {
        p.apply(pr.params);
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keys_round_trip() {
        assert_eq!(P::ALL.len(), NPARAMS);
        for (i, p) in P::ALL.iter().enumerate() {
            assert_eq!(*p as usize, i);
            assert_eq!(P::from_key(p.key()), Some(*p));
        }
    }
}
