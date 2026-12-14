use crate::model::{Language, PhonemeCatalog};

// SV2 Studio 2.3.1, 107e7b0. Keep the written tokens for voice lookup,
// using Spanish system symbols only to decide syllable boundaries.
pub(in crate::synthesis::score) fn split_written(
    tokens: &[String],
    nuclei: &[usize],
    catalog: &PhonemeCatalog,
    xsampa: bool,
) -> Vec<Vec<String>> {
    let symbols: Vec<_> = tokens
        .iter()
        .map(|token| {
            if xsampa {
                if let Some(entry) = catalog.xsampa(Language::Spanish, token) {
                    return entry.symbol.as_str();
                }
            }
            token.as_str()
        })
        .collect();

    let mut parts = Vec::with_capacity(nuclei.len().max(1));
    let mut start = 0;
    for pair in nuclei.windows(2) {
        let left = pair[0];
        let right = pair[1];
        let mut first = left + 1;
        let mut end = right;
        if first < end {
            let coda = match symbols[first] {
                "I" => symbols[left] != "i",
                "U" => !matches!(symbols[left], "i" | "W"),
                _ => false,
            };
            if coda {
                first += 1;
            }
        }
        if first < end
            && matches!(symbols[end - 1], "Y" | "W")
            && !matches!((symbols[end - 1], symbols[right]), ("Y", "i") | ("W", "u"))
        {
            end -= 1;
        }
        let boundary = if first == end {
            end
        } else if end - first >= 2 && paired_onset(symbols[end - 2], symbols[end - 1]) {
            end - 2
        } else {
            end - 1
        };
        parts.push(tokens[start..boundary].to_vec());
        start = boundary;
    }
    if start < tokens.len() {
        parts.push(tokens[start..].to_vec());
    }
    parts
}

// 107e0f0 accepts these two-phone onsets, excluding dl and Dl.
fn paired_onset(first: &str, second: &str) -> bool {
    matches!(
        first,
        "p" | "t" | "k" | "b" | "d" | "g" | "B" | "D" | "G" | "f"
    ) && matches!(second, "l" | "r")
        && !(matches!(first, "d" | "D") && second == "l")
}
