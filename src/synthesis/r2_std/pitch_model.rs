use super::{
    BankProfile, Error, Phrase, Result, StdBank, UnitCostModel,
    automatic_f0::{
        AutomaticF0, PitchCurve,
        g1::ContourModel,
        g2::Pair,
        g3::Variational,
        g5::{self, Generator},
    },
    dds_pitch::DdsPitch,
    preparation::Prepared,
};
use crate::synthesis::voice::embedded;
use std::{path::Path, sync::atomic::AtomicBool};

// Flat's bank loader (RVA 1dac70) checks the legacy generations before DDS.
// Within the DDS family the newest member supersedes the older versions.
pub(crate) fn model_name(has: impl Fn(&[u8]) -> bool) -> Option<&'static str> {
    if has(b"f0model") {
        return Some("f0model");
    }
    // Flat requires both G2 networks. G5d is an optional companion, never
    // a standalone predictor. Orphan members must not mask a later model.
    if has(b"f0model-g2a") && has(b"f0model-g2b") {
        return Some("f0model-g2a");
    }
    [
        "f0model-g3",
        "f0model-g4",
        "f0model-g5",
        "f0model-dds3",
        "f0model-dds2",
        "f0model-dds",
    ]
    .into_iter()
    .find(|name| has(name.as_bytes()))
}

pub(crate) enum Graph {
    G1,
    G2,
    G3,
    G4,
    G5,
    Dds,
}

pub(crate) fn validate_root(name: &str, bytes: &[u8]) -> std::result::Result<Graph, String> {
    let root = embedded::root_type(bytes).map_err(|error| error.to_string())?;
    if name == "f0model" && ContourModel::matches(root) {
        Ok(Graph::G1)
    } else if name == "f0model-g2a" && Pair::matches(root) {
        Ok(Graph::G2)
    } else if name == "f0model-g3" && embedded::matches_tag(root, "_fjvav0") {
        Ok(Graph::G3)
    } else if name == "f0model-g4" && embedded::matches_tag(root, "_g4fgv1") {
        Ok(Graph::G4)
    } else if name == "f0model-g5" && embedded::matches_tag(root, "_g5fgv0") {
        Ok(Graph::G5)
    } else if matches!(name, "f0model-dds" | "f0model-dds2" | "f0model-dds3")
        && root == embedded::types::F0_WRAPPER_TYPE_ID
    {
        Ok(Graph::Dds)
    } else {
        Err(format!("Unsupported embedded STD pitch graph in {name}"))
    }
}

pub(crate) fn validate_companion(name: &str, bytes: &[u8]) -> std::result::Result<(), String> {
    let root = embedded::root_type(bytes).map_err(|e| e.to_string())?;
    match name {
        "f0model-g2b" if embedded::matches_tag(root, "_f0env0") => Ok(()),
        "f0model-g5d" if g5::duration_version(root).is_some() => Ok(()),
        _ => Err(format!("Invalid embedded pitch companion {name}")),
    }
}

pub(super) enum PitchModel {
    G5(Box<Generator>),
    G1(Box<ContourModel>),
    G2(Box<Pair>),
    G3(Box<Variational>),
    G4(Box<AutomaticF0>),
    Dds(Box<DdsPitch>),
}

pub(super) enum Prediction {
    Deviation(PitchCurve),
    Absolute {
        pitch: Vec<f32>,
        frame_seconds: f64,
        origin: f64,
    },
}

impl Prediction {
    pub fn apply(&self, seconds: f64, baseline: f64) -> f64 {
        match self {
            Self::Deviation(curve) => baseline + f64::from(curve.sample(seconds)),
            Self::Absolute {
                pitch,
                frame_seconds,
                origin,
            } => {
                let frame = (seconds - origin) / frame_seconds;
                if frame < 0.0 || frame >= pitch.len() as f64 {
                    return baseline;
                }
                let index = frame.floor() as usize;
                let current = pitch[index];
                let next = pitch.get(index + 1).copied().unwrap_or(current);
                f64::from(current) + f64::from(next - current) * frame.fract()
            }
        }
    }
}

impl PitchModel {
    pub fn load(bank: &StdBank, shared: Option<&Path>) -> Result<Self> {
        let Some(name) = model_name(|name| bank.archive.contains(name)) else {
            let path = shared.ok_or(Error::Format("Missing shared STD pitch model"))?;
            return AutomaticF0::open(path).map(Box::new).map(Self::G4);
        };
        let bytes = bank.archive.named(name.as_bytes())?;
        if bytes.len() > 128 * 1024 * 1024 {
            return Err(Error::Format("Embedded STD pitch model extent"));
        }
        match validate_root(name, bytes).map_err(Error::Archive)? {
            Graph::G1 => ContourModel::load(bytes).map(Box::new).map(Self::G1),
            Graph::G2 => {
                let b = bank.archive.named(b"f0model-g2b")?;
                if b.len() > 128 * 1024 * 1024 {
                    return Err(Error::Format("G2b model extent"));
                }
                Pair::load(bytes, b).map(Box::new).map(Self::G2)
            }
            Graph::G3 => Variational::load(bytes).map(Box::new).map(Self::G3),
            Graph::G5 => {
                let duration = bank.archive.named_optional(b"f0model-g5d")?;
                if let Some(bytes) = duration {
                    if bytes.len() > 128 * 1024 * 1024 {
                        return Err(Error::Format("G5d model extent"));
                    }
                    validate_companion("f0model-g5d", bytes).map_err(Error::Archive)?;
                }
                Generator::load(bytes, duration).map(Box::new).map(Self::G5)
            }
            Graph::Dds => {
                let config = bank.archive.named_optional(b"f0model-configs")?;
                DdsPitch::load(bytes, config).map(Box::new).map(Self::Dds)
            }
            Graph::G4 => AutomaticF0::from_bytes(bytes).map(Box::new).map(Self::G4),
        }
    }

    pub fn predict(
        &self,
        phrase: &Phrase,
        prepared: &Prepared,
        profile: &BankProfile,
        inventory: &UnitCostModel,
        cancel: &AtomicBool,
    ) -> Result<Prediction> {
        match self {
            Self::G1(model) => model
                .predict(phrase, &prepared.note_phones, cancel)
                .map(Prediction::Deviation),
            Self::G2(model) => model
                .predict(phrase, &prepared.note_phones, cancel)
                .map(Prediction::Deviation),
            Self::G3(model) => model
                .predict(phrase, &prepared.note_phones, cancel)
                .map(Prediction::Deviation),
            Self::G4(model) => model
                .predict(phrase, &prepared.note_phones, profile, inventory, cancel)
                .map(Prediction::Deviation),
            Self::G5(model) => model.predict(phrase, prepared, &profile.language, cancel),
            Self::Dds(model) => model
                .predict(phrase, prepared, &profile.language, cancel)
                .map(|pitch| Prediction::Absolute {
                    pitch: pitch.pitch,
                    frame_seconds: pitch.frame_seconds,
                    origin: prepared.origin,
                }),
        }
    }
}
