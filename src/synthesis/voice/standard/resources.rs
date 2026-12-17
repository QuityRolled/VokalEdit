use super::super::{Result, VoiceError, VoiceFamily};
use super::{StdResources, configuration::require, discovery::Discovered, language::LanguagePack};
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

#[cfg(windows)]
const RENDERER_MAGIC: [u8; 2] = *b"MZ";
#[cfg(target_os = "linux")]
const RENDERER_MAGIC: [u8; 4] = *b"\x7fELF";
#[cfg(target_os = "macos")]
const RENDERER_MAGIC: [u8; 4] = [0xcf, 0xfa, 0xed, 0xfe];

fn file(path: &Path) -> Result<PathBuf> {
    if !path.is_file() {
        return Err(VoiceError::new(format!(
            "STD resource missing: {}. Install the matching std-resources bundle beside the RynthVX executable, then rescan voices.",
            path.display()
        )));
    }
    Ok(path.canonicalize()?)
}
pub(super) fn resolve(bank: &Discovered) -> Result<StdResources> {
    let exe = std::env::current_exe()?;
    let root = exe
        .parent()
        .ok_or_else(|| VoiceError::new("RynthVX executable has no resource directory"))?
        .join("std-resources");
    let settings = crate::synthesis::settings::SynthesisSettings::load().map_err(VoiceError::new)?;
    use crate::synthesis::settings::PhonemeVersion;
    let version = if bank.family == VoiceFamily::R1Std {
        PhonemeVersion::R1Std
    } else {
        PhonemeVersion::R2Std
    };
    let models_folder = settings.resolved_models_folder();
    let roots = settings.phoneme_data.get(version).map(Path::to_owned).into_iter()
        .chain(settings.phoneme_sources.iter().cloned())
        .chain(crate::synthesis::install::phonemes_folder().ok())
        .chain(settings.scan_roots().into_iter().map(|(_, path)| path))
        .chain(models_folder.clone())
        .chain(settings.r2_ai_flat_models.clone());
    let pack = LanguagePack::find(roots, &bank.language, &bank.phoneset, bank.family)?;
    if let Some(expected) = bank.embedding_count {
        require(
            expected == pack.base_count,
            "STD phone table and bank embedding sizes differ",
        )?;
    }
    let directory = pack.directory;
    if bank.family == VoiceFamily::R1Std {
        // Android packages the renderer in the APK lib folder; dlopen finds it by name.
        #[cfg(target_os = "android")]
        let renderer = PathBuf::from("libr1_llsm2.so");
        #[cfg(not(target_os = "android"))]
        let renderer = {
            let renderer = file(&root.join(format!(
                "r1/{}r1_llsm2{}",
                std::env::consts::DLL_PREFIX,
                std::env::consts::DLL_SUFFIX
            )))?;
            let mut input = File::open(&renderer)?;
            let mut magic = [0; RENDERER_MAGIC.len()];
            input.read_exact(&mut magic)?;
            require(
                magic == RENDERER_MAGIC,
                "Invalid R1 renderer library in std-resources",
            )?;
            renderer
        };
        return Ok(StdResources::R1 {
            metadata: bank.path.clone(),
            data: file(
                bank.data
                    .as_ref()
                    .ok_or_else(|| VoiceError::new("R1 data path missing"))?,
            )?,
            language_directory: directory.canonicalize()?,
            renderer_library: renderer,
        });
    }
    if bank.embedded_pitch {
        return Ok(StdResources::R2 {
            bank: bank.path.clone(),
            classifier_directory: directory.canonicalize()?,
            f0_model: None,
        });
    }
    let local_f0 = root.join("r2/f0.dnni");
    let f0 = if local_f0.is_file() {
        file(&local_f0)?
    } else if let Some(models) = models_folder.as_deref() {
        let mut searched = Vec::new();
        let mut found = None;
        for candidate in [
            models.join("f0").join("f0.dnni"),
            models.join("r2").join("f0.dnni"),
            models.join("f0.dnni"),
        ] {
            searched.push(candidate.display().to_string());
            if candidate.is_file() {
                found = Some(candidate);
                break;
            }
        }
        found.map(|path| file(&path)).transpose()?.ok_or_else(|| {
            VoiceError::new(format!(
                "Shared STD F0 model is missing: wanted f0.dnni (searched: {}; {})",
                local_f0.display(),
                searched.join("; ")
            ))
        })?
    } else {
        file(&local_f0)?
    };
    let mut input = File::open(&f0)?;
    require(
        (8..=32 * 1024 * 1024).contains(&input.metadata()?.len()),
        "Invalid shared STD F0 model extent",
    )?;
    let mut head = [0; 8];
    input.read_exact(&mut head)?;
    require(
        head == [0xff, 0x00, 0xca, 0x7f, 1, 0, 0, 0],
        "Unsupported shared STD F0 model header",
    )?;
    Ok(StdResources::R2 {
        bank: bank.path.clone(),
        classifier_directory: directory.canonicalize()?,
        f0_model: Some(f0),
    })
}
