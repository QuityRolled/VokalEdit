use super::App;
use eframe::egui::Context;
use rynthvx::synthesis::{
    duration_models,
    install::apps::{self, Copied, Family, FoundApp},
    settings::SynthesisSettings,
};
use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
};

/// A detected app in the first-open setup prompt and whether the user selected it.
pub struct AppChoice {
    pub app: FoundApp,
    pub selected: bool,
}

/// The first-open setup prompt: the detected apps and how to use their files.
pub struct FirstRun {
    pub apps: Vec<AppChoice>,
    /// Copy the selected apps' files into the library instead of reading them in place.
    pub copy: bool,
    pub duration_folder: Option<PathBuf>,
    pub duration_models: usize,
    pub duration_detection_errors: Vec<String>,
    job: Option<Receiver<Copied>>,
}

impl FirstRun {
    fn detect() -> Self {
        let apps: Vec<AppChoice> = apps::detect()
            .into_iter()
            .map(|app| AppChoice { selected: !app.items.is_empty(), app })
            .collect();
        let mut duration_detection_errors = Vec::new();
        for choice in apps.iter().filter(|choice| choice.app.family == Family::Studio2) {
            if let Some(library) = &choice.app.library
                && let Err(error) = duration_models::import_from(library)
            { duration_detection_errors.push(error); }
        }
        let mut setup = Self {
            apps,
            copy: false,
            duration_folder: duration_models::directory().ok(),
            duration_models: 0,
            duration_detection_errors,
            job: None,
        };
        setup.count_duration_models();
        setup
    }

    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    pub fn count_duration_models(&mut self) {
        self.duration_models = self
            .duration_folder
            .as_deref()
            .and_then(|folder| duration_models::model_files(folder).ok())
            .map_or(0, |files| files.len());
    }

    pub fn selected_bytes(&self) -> u64 {
        self.selected().map(|app| app.bytes).sum()
    }

    fn selected(&self) -> impl Iterator<Item = &FoundApp> {
        self.apps.iter().filter(|choice| choice.selected).map(|choice| &choice.app)
    }
}

impl App {
    pub(super) fn begin_first_run(&mut self) {
        if !self.preferences.setup_complete {
            self.first_run = Some(FirstRun::detect());
        }
    }

    pub fn finish_first_run(&mut self) {
        self.preferences.setup_complete = true;
        self.first_run = None;
    }

    /// Reads the selected apps' files in place, or copies them on a background thread.
    pub fn apply_first_run(&mut self, ctx: &Context) {
        let Some(setup) = self.first_run.as_ref() else {
            return;
        };
        let selected: Vec<FoundApp> = setup.selected().cloned().collect();
        if selected.is_empty() {
            self.finish_first_run();
            return;
        }
        if !setup.copy {
            self.read_in_place(&selected);
            self.finish_first_run();
            return;
        }
        let (sender, receiver) = mpsc::channel();
        let wake = ctx.clone();
        let spawned = std::thread::Builder::new().name("first-run-copy".into()).spawn(move || {
            let _ = sender.send(apps::copy(&selected));
            wake.request_repaint();
        });
        match spawned {
            Ok(_) => {
                if let Some(setup) = self.first_run.as_mut() {
                    setup.job = Some(receiver);
                }
            }
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    pub(super) fn poll_first_run(&mut self) {
        let Some(job) = self.first_run.as_ref().and_then(|setup| setup.job.as_ref()) else {
            return;
        };
        let copied = match job.try_recv() {
            Ok(copied) => copied,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                self.error = Some(crate::i18n::t("Copying stopped unexpectedly.").into());
                self.finish_first_run();
                return;
            }
        };
        if let Some(folder) = copied.phoneme_folder {
            self.add_phoneme_sources([folder]);
        }
        if let Some(room_pack) = copied.room_pack {
            let mut instruments = self.synthesis.library.settings.instruments.clone();
            instruments.room_pack = Some(room_pack);
            self.synthesis.set_instrument_settings(instruments);
        }
        if copied.instruments {
            self.synthesis.rescan_instruments();
        }
        if copied.voices {
            self.synthesis.rescan_voices();
        }
        if !copied.errors.is_empty() {
            self.error = Some(copied.errors.join("\n"));
        }
        self.finish_first_run();
    }

    /// Copies the chosen duration model files into the duration model folder.
    pub fn add_duration_models(&mut self, files: Vec<PathBuf>) {
        let Some(folder) = self.first_run.as_ref().and_then(|setup| setup.duration_folder.clone()) else {
            return;
        };
        if let Err(error) = copy_files(&files, &folder) {
            self.error = Some(error);
        }
        if let Some(setup) = self.first_run.as_mut() {
            setup.count_duration_models();
        }
    }

    fn read_in_place(&mut self, selected: &[FoundApp]) {
        let voice_libraries = selected
            .iter()
            .filter(|app| app.family.has_voices())
            .filter_map(|app| app.library.clone());
        let mut voice_sources = self.synthesis.library.settings.voice_folders();
        voice_sources.extend(voice_libraries);
        self.synthesis.set_voice_sources(voice_sources);
        self.add_phoneme_sources(
            selected.iter().filter(|app| app.phoneme_data.is_some()).map(|app| app.install.clone()),
        );

        let mut instruments = self.synthesis.library.settings.instruments.clone();
        for app in selected.iter().filter(|app| app.family == Family::InstrumentX) {
            if let Some(library) = &app.library
                && !instruments.sources.iter().any(|source| SynthesisSettings::canonical_same(source, library))
            {
                instruments.sources.push(library.clone());
            }
            if app.room_pack.is_some() {
                instruments.room_pack = app.room_pack.clone();
            }
        }
        self.synthesis.set_instrument_settings(instruments);
    }

    fn add_phoneme_sources(&mut self, folders: impl IntoIterator<Item = PathBuf>) {
        let mut sources = self.synthesis.library.settings.phoneme_sources.clone();
        sources.extend(folders);
        self.synthesis.set_phoneme_sources(sources);
    }
}

fn copy_files(files: &[PathBuf], folder: &Path) -> Result<(), String> {
    std::fs::create_dir_all(folder).map_err(|error| format!("Cannot create {}: {error}", folder.display()))?;
    for file in files {
        let name = file.file_name().ok_or_else(|| format!("{} is not a file.", file.display()))?;
        std::fs::copy(file, folder.join(name)).map_err(|error| format!("Cannot copy {}: {error}", file.display()))?;
    }
    Ok(())
}
