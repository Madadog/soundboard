// LFO and slide routing. Presets that leave these out get these values.
const MOD_DEFAULT = {
  lWave: 0, lRate: 5.5, lDelay: 0, lSync: 1, lPitch: 0, lIndex: 0, lAmp: 0,
  sIndex: 1.5, sVib: 0, sPitch: 0, sFb: 0, sAmp: 0, sRate: 0
};

const SYNTH_DEFAULT = Object.assign({
  mCoarse: 1, mFine: 0, mWave: 0, mIndex: 1.5, mFb: 0,
  mA: 0, mD: 1.2, mS: 0.4, mR: 0.4, mVel: 0.5, mKey: 0.4,
  cCoarse: 1, cFine: 0, cWave: 0, cA: 0.003, cD: 1.5, cS: 0.6, cR: 0.4, cVel: 0.5,
  vol: 0.8, rev: 0.2, tune: 440
}, MOD_DEFAULT);

// Classic two-operator recipes. Times are seconds (decay/release = time to fall 60 dB).
// lPitch and sVib are in cents, sIndex and sRate in octaves, sPitch in semitones.
const SYNTH_PRESETS = {
  'E-Piano': {
    mCoarse: 1, mFine: 0, mWave: 0, mIndex: 1.9, mFb: 0.08, mA: 0, mD: 1.6, mS: 0.08, mR: 0.5, mVel: 0.85, mKey: 0.6,
    cCoarse: 1, cFine: 0, cWave: 0, cA: 0.002, cD: 3.6, cS: 0, cR: 0.45, cVel: 0.55, rev: 0.22,
    lRate: 4.5, sIndex: 1.5
  },
  'Bell': {
    mCoarse: 1, mFine: 40, mWave: 0, mIndex: 5.5, mFb: 0, mA: 0, mD: 5, mS: 0, mR: 3.5, mVel: 0.5, mKey: 0.4,
    cCoarse: 1, cFine: 0, cWave: 0, cA: 0.001, cD: 7, cS: 0, cR: 4, cVel: 0.45, rev: 0.35,
    sIndex: 1.2
  },
  'FM Bass': {
    mCoarse: 1, mFine: 0, mWave: 0, mIndex: 3, mFb: 0.42, mA: 0, mD: 0.35, mS: 0.22, mR: 0.12, mVel: 0.6, mKey: 0.2,
    cCoarse: 1, cFine: 0, cWave: 0, cA: 0.001, cD: 1.6, cS: 0.5, cR: 0.12, cVel: 0.4, rev: 0.06,
    sIndex: 1.5, sFb: 0.4
  },
  'Brass': {
    mCoarse: 1, mFine: 0, mWave: 0, mIndex: 3.6, mFb: 0.3, mA: 0.08, mD: 0.6, mS: 0.6, mR: 0.2, mVel: 0.6, mKey: 0.55,
    cCoarse: 1, cFine: 0, cWave: 0, cA: 0.045, cD: 0.8, cS: 0.85, cR: 0.22, cVel: 0.35, rev: 0.2,
    lRate: 5.4, lDelay: 0.6, lPitch: 14, sIndex: 1.2, sVib: 25
  },
  'Organ': {
    mCoarse: 2, mFine: 0, mWave: 0, mIndex: 0.9, mFb: 0.1, mA: 0, mD: 0.3, mS: 1, mR: 0.12, mVel: 0, mKey: 0.2,
    cCoarse: 1, cFine: 0, cWave: 0, cA: 0.006, cD: 0.3, cS: 1, cR: 0.09, cVel: 0.1, rev: 0.28,
    lRate: 2.3, lSync: 0, lPitch: 5, lAmp: 0.18, sIndex: 0.6, sRate: 1.6
  },
  'Clav': {
    mCoarse: 3, mFine: 0, mWave: 0, mIndex: 4.2, mFb: 0.15, mA: 0, mD: 0.22, mS: 0.06, mR: 0.1, mVel: 0.8, mKey: 0.5,
    cCoarse: 1, cFine: 0, cWave: 1, cA: 0.001, cD: 1.1, cS: 0, cR: 0.09, cVel: 0.6, rev: 0.1,
    sIndex: 1.8
  },
  'Marimba': {
    mCoarse: 4, mFine: 0, mWave: 0, mIndex: 2.6, mFb: 0, mA: 0, mD: 0.07, mS: 0, mR: 0.05, mVel: 0.7, mKey: 0.4,
    cCoarse: 1, cFine: 0, cWave: 0, cA: 0.001, cD: 0.9, cS: 0, cR: 0.3, cVel: 0.6, rev: 0.25,
    sIndex: 1
  },
  'Chip Lead': {
    mCoarse: 1, mFine: 0, mWave: 2, mIndex: 1.8, mFb: 0.55, mA: 0, mD: 0.8, mS: 0.6, mR: 0.15, mVel: 0.4, mKey: 0.3,
    cCoarse: 1, cFine: 0, cWave: 3, cA: 0.002, cD: 1.2, cS: 0.75, cR: 0.12, cVel: 0.3, rev: 0.15,
    lWave: 1, lRate: 6, sIndex: 1.4, sVib: 45
  },
  'Glass Pad': {
    mCoarse: 2, mFine: 1, mWave: 0, mIndex: 1.4, mFb: 0.12, mA: 1.4, mD: 2.5, mS: 0.55, mR: 2, mVel: 0.3, mKey: 0.4,
    cCoarse: 1, cFine: 0, cWave: 0, cA: 0.8, cD: 3, cS: 0.8, cR: 2.4, cVel: 0.3, rev: 0.5,
    lWave: 1, lRate: 0.35, lSync: 0, lIndex: 0.35, sIndex: 1, sVib: 10
  },
  'Init': {
    mCoarse: 1, mFine: 0, mWave: 0, mIndex: 0, mFb: 0, mA: 0, mD: 1, mS: 1, mR: 0.3, mVel: 0, mKey: 0,
    cCoarse: 1, cFine: 0, cWave: 0, cA: 0.003, cD: 1, cS: 0.7, cR: 0.3, cVel: 0.5, rev: 0.15,
    sIndex: 0
  }
};
