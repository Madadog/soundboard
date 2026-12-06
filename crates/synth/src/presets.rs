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
    // Which synth plays: 0 two-op FM, 1 wavetable.
    Synth = "synth",
    // Wavetable oscillators 1 and 2: table, position, pitch, level, unison voices and detune.
    W1Wave = "w1Wave", W1Pos = "w1Pos", W1Semi = "w1Semi", W1Fine = "w1Fine", W1Lvl = "w1Lvl", W1Uni = "w1Uni", W1Det = "w1Det",
    W2Wave = "w2Wave", W2Pos = "w2Pos", W2Semi = "w2Semi", W2Fine = "w2Fine", W2Lvl = "w2Lvl", W2Uni = "w2Uni", W2Det = "w2Det",
    WFm = "wFm", WSpread = "wSpread",
    // Two state-variable filters and their routing.
    F1Mode = "f1Mode", F1Cut = "f1Cut", F1Res = "f1Res", F1Env = "f1Env", F1Key = "f1Key",
    F2Mode = "f2Mode", F2Cut = "f2Cut", F2Res = "f2Res", F2Env = "f2Env", F2Key = "f2Key",
    FRoute = "fRoute",
    // Mod envelope (filters, wavetable position) and amp envelope.
    EA = "eA", ED = "eD", ES = "eS", ER = "eR", EPos = "ePos",
    AA = "aA", AD = "aD", AS = "aS", AR = "aR", AVel = "aVel",
    // Wavetable-only slide and LFO destinations.
    SCut = "sCut", SPos = "sPos", LCut = "lCut", LPos = "lPos",
    // The part's level in the mix (both parts' patches have one).
    Lvl = "lvl",
}

pub const NPARAMS: usize = P::ALL.len();

pub const SYNTH_NAMES: [&str; 2] = ["Two-Op FM", "Wavetable"];

/// The amp envelope's parameters (attack, decay, sustain, release) for the patch's synth.
pub fn amp_env(p: &Patch) -> [P; 4] {
    if p[P::Synth] >= 0.5 {
        [P::AA, P::AD, P::AS, P::AR]
    } else {
        [P::CA, P::CD, P::CS, P::CR]
    }
}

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
            (Lvl, 1.0),
        ]);
        p.apply(WT_BASE);
        p.apply(&[(SCut, 0.0), (SPos, 0.0), (LCut, 0.0), (LPos, 0.0)]);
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
    (P::SCut, 2.0),
    (P::SPos, 0.0),
    (P::LCut, 0.0),
    (P::LPos, 0.0),
];

/// The wavetable synth's starting point: a stacked saw with a sub octave through a low-pass.
/// Wavetable presets start from these.
pub const WT_BASE: &[(P, f64)] = &[
    (P::W1Wave, 0.0),
    (P::W1Pos, 0.5),
    (P::W1Semi, 0.0),
    (P::W1Fine, 0.0),
    (P::W1Lvl, 0.8),
    (P::W1Uni, 5.0),
    (P::W1Det, 18.0),
    (P::W2Wave, 0.0),
    (P::W2Pos, 0.5),
    (P::W2Semi, -12.0),
    (P::W2Fine, 0.0),
    (P::W2Lvl, 0.35),
    (P::W2Uni, 1.0),
    (P::W2Det, 0.0),
    (P::WFm, 0.0),
    (P::WSpread, 0.7),
    (P::F1Mode, 1.0),
    (P::F1Cut, 2400.0),
    (P::F1Res, 0.15),
    (P::F1Env, 2.0),
    (P::F1Key, 0.5),
    (P::F2Mode, 0.0),
    (P::F2Cut, 800.0),
    (P::F2Res, 0.1),
    (P::F2Env, 0.0),
    (P::F2Key, 0.0),
    (P::FRoute, 0.0),
    (P::EA, 0.005),
    (P::ED, 0.6),
    (P::ES, 0.3),
    (P::ER, 0.4),
    (P::EPos, 0.0),
    (P::AA, 0.005),
    (P::AD, 1.0),
    (P::AS, 0.85),
    (P::AR, 0.35),
    (P::AVel, 0.5),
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
    (P::Lvl, 1.0),
];

/// The default patch: the base values plus the modulation defaults.
pub fn synth_default() -> Patch {
    let mut p = Patch([0.0; NPARAMS]);
    p.apply(SYNTH_BASE);
    p.apply(WT_BASE);
    p.apply(MOD_DEFAULT);
    p
}

/// Classic two-operator recipes. Times are seconds (decay/release = time to fall 60 dB).
/// lPitch and sVib are in cents, sIndex and sRate in octaves, sPitch in semitones.
pub struct Preset {
    pub name: &'static str,
    /// 0 two-op FM, 1 wavetable. Wavetable presets build on [`WT_BASE`].
    pub synth: u8,
    pub params: &'static [(P, f64)],
}

use P::*;
pub const PRESETS: &[Preset] = &[
    Preset {
        name: "E-Piano",
        synth: 0,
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
        synth: 0,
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
        synth: 0,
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
        synth: 0,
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
        synth: 0,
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
        synth: 0,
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
        synth: 0,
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
        synth: 0,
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
        synth: 0,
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
        synth: 0,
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
    // Wavetable presets (Tune, volume and reverb as in the FM ones; the rest from WT_BASE).
    Preset {
        name: "Supersaw",
        synth: 1,
        params: &[(W1Uni, 7.0), (W1Det, 22.0), (WSpread, 0.85), (F1Cut, 3200.0), (F1Env, 1.5), (AA, 0.01), (AR, 0.45), (Rev, 0.3)],
    },
    Preset {
        name: "PWM Strings",
        synth: 1,
        params: &[
            (W1Wave, 1.0),
            (W1Pos, 0.25),
            (W1Uni, 3.0),
            (W1Det, 12.0),
            (W2Wave, 1.0),
            (W2Pos, 0.55),
            (W2Semi, 0.0),
            (W2Fine, 7.0),
            (W2Lvl, 0.6),
            (W2Uni, 3.0),
            (W2Det, 9.0),
            (F1Cut, 3500.0),
            (F1Env, 0.6),
            (F1Key, 0.3),
            (EA, 0.4),
            (ED, 1.5),
            (ES, 0.5),
            (AA, 0.3),
            (AS, 0.9),
            (AR, 0.9),
            (LWave, 1.0),
            (LRate, 0.7),
            (LPos, 0.35),
            (Rev, 0.4),
        ],
    },
    Preset {
        name: "Sync Lead",
        synth: 1,
        params: &[
            (W1Wave, 2.0),
            (W1Pos, 0.15),
            (W1Uni, 2.0),
            (W1Det, 7.0),
            (W2Lvl, 0.0),
            (EPos, 0.6),
            (EA, 0.0),
            (ED, 0.5),
            (ES, 0.15),
            (F1Cut, 6000.0),
            (F1Res, 0.25),
            (F1Env, 0.0),
            (AS, 1.0),
            (AR, 0.2),
            (SPos, 0.5),
            (SVib, 30.0),
            (SCut, 0.0),
        ],
    },
    Preset {
        name: "Formant Pad",
        synth: 1,
        params: &[
            (W1Wave, 3.0),
            (W1Pos, 0.3),
            (W1Uni, 5.0),
            (W1Det, 14.0),
            (W2Wave, 3.0),
            (W2Pos, 0.6),
            (W2Semi, 12.0),
            (W2Lvl, 0.3),
            (W2Uni, 3.0),
            (W2Det, 10.0),
            (F1Mode, 1.0),
            (F1Cut, 2800.0),
            (F1Env, 0.0),
            (F2Mode, 4.0),
            (F2Cut, 1200.0),
            (F2Res, 0.3),
            (AA, 0.6),
            (AD, 2.0),
            (AS, 0.8),
            (AR, 1.6),
            (LWave, 0.0),
            (LRate, 0.25),
            (LPos, 0.3),
            (LSync, 0.0),
            (SPos, 0.6),
            (SCut, 0.0),
            (Rev, 0.5),
        ],
    },
    Preset {
        name: "Acid Bass",
        synth: 1,
        params: &[
            (W1Uni, 1.0),
            (W1Det, 0.0),
            (W1Lvl, 0.9),
            (W2Lvl, 0.0),
            (WSpread, 0.0),
            (F1Cut, 220.0),
            (F1Res, 0.78),
            (F1Env, 4.5),
            (F1Key, 0.3),
            (EA, 0.0),
            (ED, 0.35),
            (ES, 0.0),
            (ER, 0.2),
            (AA, 0.002),
            (AD, 0.4),
            (AS, 0.8),
            (AR, 0.08),
            (AVel, 0.3),
            (SCut, 3.0),
            (Rev, 0.08),
        ],
    },
    Preset {
        name: "Fold Pluck",
        synth: 1,
        params: &[
            (W1Wave, 4.0),
            (W1Pos, 0.65),
            (W1Uni, 3.0),
            (W1Det, 8.0),
            (W2Wave, 0.0),
            (W2Pos, 0.0),
            (W2Semi, 0.0),
            (W2Lvl, 0.25),
            (EPos, -0.6),
            (EA, 0.0),
            (ED, 0.45),
            (ES, 0.0),
            (F1Cut, 7000.0),
            (F1Env, 0.0),
            (AA, 0.001),
            (AD, 1.4),
            (AS, 0.0),
            (AR, 0.9),
            (Rev, 0.35),
        ],
    },
    Preset {
        name: "Hollow Keys",
        synth: 1,
        params: &[
            (W1Pos, 0.0),
            (W1Uni, 1.0),
            (W1Lvl, 0.9),
            (W2Pos, 0.25),
            (W2Semi, 12.0),
            (W2Lvl, 0.0),
            (WFm, 0.3),
            (WSpread, 0.0),
            (F1Cut, 9000.0),
            (F1Env, 0.0),
            (EPos, 0.0),
            (AA, 0.002),
            (AD, 1.6),
            (AS, 0.25),
            (AR, 0.6),
            (AVel, 0.7),
            (Rev, 0.3),
        ],
    },
    Preset {
        name: "WT Init",
        synth: 1,
        params: &[
            (W1Uni, 1.0),
            (W1Det, 0.0),
            (W2Lvl, 0.0),
            (WSpread, 0.0),
            (F1Mode, 0.0),
            (F1Env, 0.0),
            (AA, 0.002),
            (AD, 1.0),
            (AS, 1.0),
            (AR, 0.2),
            (SCut, 0.0),
        ],
    },
];

pub fn preset(name: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.name == name)
}

/// A patch made from the defaults, then the modulation defaults, then a preset.
pub fn patch_for(name: &str) -> Patch {
    let mut p = synth_default();
    if let Some(pr) = preset(name) {
        pr.apply_to(&mut p);
    }
    p
}

impl Preset {
    /// Apply over a patch: the modulation defaults, the wavetable base for wavetable presets,
    /// the synth choice, then the preset's own values. Other synth's settings stay.
    pub fn apply_to(&self, p: &mut Patch) {
        p.apply(MOD_DEFAULT);
        if self.synth == 1 {
            p.apply(WT_BASE);
        }
        p[P::Synth] = self.synth as f64;
        p.apply(self.params);
    }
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
