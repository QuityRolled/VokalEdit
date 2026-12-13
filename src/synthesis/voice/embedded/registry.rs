use super::{Entry, common, neural, stages, vocoder};

pub(super) fn tag_hash(tag: &[u8]) -> u64 {
    hash_with_seed(tag, 0x0dcd59189d5a0f24)
}

fn hash_with_seed(tag: &[u8], seed: u64) -> u64 {
    tag.iter()
        .take(7)
        .take_while(|&&byte| byte != 0)
        .fold(seed, |value, &byte| {
            (value ^ u64::from(byte)).wrapping_mul(0x100000001b3)
        })
}

pub(super) fn matches_alias(tag: &[u8], alias: u64) -> bool {
    const SEEDS: [u64; 12] = [
        0x0dcd59189d5a0f24,
        0x59346d79970ca21e,
        0xcf3519b773b767bf,
        0x562c8e41fb7fbee2,
        0xbd6d25457e1ed24e,
        0x0123456789abcdef,
        0x76543210fedcba98,
        0x02468aceeca86420,
        0xeca864202468acee,
        0x70556f5965766947,
        0x5a4d5a4d5a4d5a4d,
        0x000000626d6f6379,
    ];
    SEEDS
        .into_iter()
        .any(|seed| hash_with_seed(tag, seed) == alias)
}

pub(super) fn resolve(alias: u64) -> [u8; 16] {
    let entries = [
        common::ENTRIES,
        neural::ENTRIES,
        stages::ENTRIES,
        vocoder::ENTRIES,
    ];
    if let Some(Entry { id, .. }) = entries
        .into_iter()
        .flatten()
        .find(|entry| entry.aliases.contains(&alias))
    {
        return *id;
    }

    let mut id = [0; 16];
    id[..8].copy_from_slice(b"SV1UNKN\0");
    id[8..].copy_from_slice(&alias.to_le_bytes());
    id
}
