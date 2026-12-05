use crate::synthesis::voice::{VoiceCatalog, VoiceCatalogEntry};
use std::path::PathBuf;

/// Remove one revision, keeping other revisions and shared library resources.
pub fn voice_removal_path(
    entry: &VoiceCatalogEntry,
    catalog: &VoiceCatalog,
) -> Result<PathBuf, String> {
    let source = entry
        .directory
        .canonicalize()
        .map_err(|error| error.to_string())?;
    let managed = super::voices_root()?
        .canonicalize()
        .map_err(|error| error.to_string())?;
    let mut target = source.clone();
    if source.is_file()
        && let Some(parent) = source.parent()
        && parent
            .strip_prefix(&managed)
            .is_ok_and(|relative| relative.components().count() >= 2)
        && !catalog.entries.iter().any(|other| {
            other.selection() != entry.selection()
                && other
                    .directory
                    .canonicalize()
                    .is_ok_and(|path| path.starts_with(parent))
        })
    {
        target = parent.to_owned();
    }
    if target.parent().is_none()
        || target == managed
        || catalog.entries.iter().any(|other| {
            other.selection() != entry.selection()
                && other
                    .directory
                    .canonicalize()
                    .is_ok_and(|path| path.starts_with(&target))
        })
    {
        return Err(
            "This location contains other voicebanks and cannot be deleted as one revision.".into(),
        );
    }
    Ok(target)
}
