mod compatibility;
mod library;

use crate::synthesis::{
    duration_models,
    voice::{
        PreparedVoice, Result, VoiceError, VoiceFamily,
        preparation::{PreparedFile, PreparedModel},
    },
};

pub(super) fn attach(voice: &mut PreparedVoice) -> Result<()> {
    if !matches!(voice.family, VoiceFamily::Sv2 | VoiceFamily::Sv2Compatible)
        || voice
            .files
            .iter()
            .flat_map(|file| &file.trees)
            .any(|model| model.role == "duration")
    {
        return Ok(());
    }
    let directory = duration_models::directory().map_err(VoiceError::new)?;
    for candidate in library::candidates(&directory)? {
        if compatibility::matches(voice, &candidate.tree)? {
            voice.files.push(PreparedFile {
                name: candidate.path.display().to_string(),
                trees: vec![PreparedModel {
                    role: "duration",
                    tree: candidate.tree,
                }],
            });
            break;
        }
    }
    Ok(())
}
