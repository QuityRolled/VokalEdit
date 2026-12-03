//! R2 voice-level note defaults shown in the Voice panel's "Defaults - Sing
//! Mode" and "Defaults - Manual Mode" sections.
//!
//! Initial values come from the R2 VoiceInfo constructor (RVA 5744d0) and the
//! fallback in its group-to-track resolution (RVA 56e0c0). Ranges, steps and
//! display precision come from the Voice panel constructor (RVA 680cc0).

#[derive(Clone, Copy, Debug)]
pub struct Sv1Default {
    pub key: &'static str,
    pub label: &'static str,
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub initial: f64,
    pub unit: &'static str,
    pub decimals: usize,
}

impl Sv1Default {
    pub fn contains(&self, value: f64) -> bool {
        value.is_finite() && (self.min..=self.max).contains(&value)
    }
}

const fn control(
    key: &'static str,
    label: &'static str,
    (min, max, step): (f64, f64, f64),
    initial: f64,
    unit: &'static str,
    decimals: usize,
) -> Sv1Default {
    Sv1Default { key, label, min, max, step, initial, unit, decimals }
}

/// Sing Mode switch for the pitch model's improvisation input. R2 stores
/// "default", "true" or "false"; "default" and a missing value mean on
/// (RVA 4581f0 reads it, RVA 3396d0 feeds it to the pitch model).
pub const IMPROVISE_KEY: &str = "improviseAttackRelease";

/// Resolves a stored improvisation switch. Validation has already rejected
/// any other value.
pub fn improvise(value: Option<&serde_json::Value>) -> bool {
    value.and_then(serde_json::Value::as_str) != Some("false")
}

/// Sing Mode default for notes without their own vibrato modulation.
pub const VIBRATO_MODULATION: Sv1Default =
    control("dF0VbrMod", "Vibrato Modulation", (0.0, 2.0, 0.01), 1.0, "", 2);

pub const PITCH_TRANSITION: [Sv1Default; 4] = [
    control("tF0Left", "Duration Left", (0.0, 0.5, 0.005), 0.07, "sec", 3),
    control("tF0Right", "Duration Right", (0.0, 0.5, 0.005), 0.07, "sec", 3),
    control("dF0Left", "Depth Left", (-6.0, 6.0, 0.01), 0.15, "smt.", 2),
    control("dF0Right", "Depth Right", (-6.0, 6.0, 0.01), 0.15, "smt.", 2),
];

pub const VIBRATO: [Sv1Default; 5] = [
    control("tF0VbrStart", "Start", (0.0, 1.0, 0.01), 0.25, "sec", 3),
    control("tF0VbrLeft", "Left", (0.02, 0.5, 0.01), 0.2, "sec", 2),
    control("tF0VbrRight", "Right", (0.02, 0.5, 0.01), 0.2, "sec", 2),
    control("dF0Vbr", "Depth", (0.0, 2.0, 0.01), 1.0, "smt.", 2),
    control("fF0Vbr", "Freq", (1.0, 10.0, 0.01), 5.5, "", 2),
];

pub fn lookup(key: &str) -> Option<Sv1Default> {
    std::iter::once(VIBRATO_MODULATION)
        .chain(PITCH_TRANSITION)
        .chain(VIBRATO)
        .find(|control| control.key == key)
}

/// The R2 value used when neither the note, its group nor its track sets `key`.
pub fn initial(key: &str) -> Option<f64> {
    lookup(key).map(|control| control.initial)
}
