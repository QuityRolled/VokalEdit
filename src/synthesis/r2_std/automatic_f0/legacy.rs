use super::{Error, Record, Result};
use crate::synthesis::voice::{PreparedModule, PreparedTree, VoiceError};
pub(super) fn error(e: VoiceError) -> Error {
    Error::Archive(e.to_string())
}

pub(super) type Tree = PreparedTree;

pub(super) fn children<const N: usize>(tree: &Tree, index: usize) -> Result<[usize; N]> {
    tree.node(index)
        .map_err(error)?
        .children
        .as_slice()
        .try_into()
        .map_err(|_| Error::Format("STD pitch module children"))
}

// Flat 342ed0: unknown phone classes default to silence.
pub(super) fn features(tree: &Tree, phones: usize, records: &[Record]) -> Result<Vec<[f32; 6]>> {
    let node = tree.node(phones).map_err(error)?;
    let PreparedModule::PhoneSet(set) = &node.module else {
        return Err(Error::Format("Pitch phone inventory"));
    };
    records
        .iter()
        .map(|r| {
            let mut vowel = false;
            let mut consonant = false;
            if !r.boundary {
                for token in &r.phones {
                    match set
                        .lookup(token)
                        .map(|phone| phone.class)
                        .unwrap_or("silence")
                    {
                        "diphthong" | "vowel" => {
                            vowel = true;
                            break;
                        }
                        "silence" | "breath" => {}
                        _ => consonant = true,
                    }
                }
            }
            let held = r.mode == 1;
            let rest = r.boundary || (!held && !vowel && !consonant);
            Ok([
                u8::from(rest) as f32,
                u8::from(held) as f32,
                u8::from(vowel) as f32,
                if held {
                    1.0
                } else if r.boundary {
                    0.0
                } else {
                    r.phones.len() as f32
                },
                r.pitch,
                (f64::from(r.duration as f32) + 0.001).ln() as f32,
            ])
        })
        .collect()
}

pub(super) fn normalize(
    tree: &Tree,
    index: usize,
    input: &[f32],
    output: &mut [f32],
) -> Result<()> {
    match &tree.node(index).map_err(error)?.module {
        PreparedModule::RangeNormalizer(n) => n
            .normalize_native(input, output, true)
            .map_err(|e| Error::Archive(e.to_string())),
        PreparedModule::StandardNormalizer(n) => n
            .normalize(input, output)
            .map_err(|e| Error::Archive(e.to_string())),
        _ => Err(Error::Format("Expected pitch normalizer")),
    }
}
pub(super) fn denormalize(tree: &Tree, index: usize, channel: usize, value: f32) -> Result<f32> {
    match &tree.node(index).map_err(error)?.module {
        PreparedModule::RangeNormalizer(n) => n
            .denormalize_scalar(channel, value)
            .map_err(|e| Error::Archive(e.to_string())),
        PreparedModule::StandardNormalizer(n) => n
            .denormalize_scalar(channel, value)
            .map_err(|e| Error::Archive(e.to_string())),
        _ => Err(Error::Format("Expected pitch normalizer")),
    }
}
