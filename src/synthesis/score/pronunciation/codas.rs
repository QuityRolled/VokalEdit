/// A Japanese coda becomes a standalone nucleus when a continuation note
/// needs the final syllable. Otherwise it stays attached to its vowel.
pub(super) fn allocate_tail(syllables: &mut Vec<Vec<String>>, continuations: usize) {
    if syllables.len() > continuations {
        return;
    }
    let Some(last) = syllables.last_mut().filter(|phones| phones.len() > 1) else {
        return;
    };
    let Some(nucleus) = last.last().and_then(|phone| match phone.as_str() {
        "-i" => Some("i"),
        "-u" => Some("u"),
        "-N" => Some("N"),
        _ => None,
    }) else {
        return;
    };
    last.pop();
    syllables.push(vec![nucleus.to_owned()]);
}
