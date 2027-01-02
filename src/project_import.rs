use std::{path::{Path,PathBuf}};
use serde::Deserialize;
use crate::model::{Project,Track,InstrumentalTrack,AudioClip};
mod data;
mod native;
mod uar;
mod ustx;
pub mod ustx_export;
pub mod vocals;
pub mod musicxml;

pub const EXTENSIONS:&[&str]=&["svp","ixp","tlp","tlpx","vsqx","vpr","vsq","mid","midi","ust","ustx","ccs","xml","musicxml","mxl","s5p","dv","ppsf","tssln","ufdata","zip","uar"];

pub fn supports(path: &Path) -> bool {
    path.extension().is_some_and(|extension| {
        EXTENSIONS.iter().any(|candidate| extension.eq_ignore_ascii_case(candidate))
    })
}

/// Bilingual status note shown after opening a `.uar` project archive.
pub fn uar_notice() -> &'static str {
    uar::UAR_OPENED_NOTICE
}

pub fn is_midi(path: &Path) -> bool {
    path.extension().is_some_and(|extension| {
        extension.eq_ignore_ascii_case("mid") || extension.eq_ignore_ascii_case("midi")
    })
}
#[derive(Deserialize)]
pub struct Asset {
    pub track_name:String,
    pub onset_blick:i64,
    pub existing_group:Option<String>,
    pub path:Option<PathBuf>,
    pub region:Option<serde_json::Value>,
    #[serde(default)]pub muted:bool,
    #[serde(skip)]pub entry:Option<String>,
    #[serde(skip)]pub name:Option<String>,
}
pub struct Imported {
    pub project: Project,
    pub assets: Vec<Asset>,
    pub source: PathBuf,
    pub svp_source_version: Option<i32>,
    pub musicxml: bool,
}

impl Imported {
    pub fn needs_sv1_migration(&self) -> bool {
        self.svp_source_version
            .is_some_and(|version| version <= crate::storage::SV1_VERSION_MAX)
            && !crate::storage::sv1_migration::has_remembered_decision(&self.project)
    }
}

pub fn convert(path: &Path) -> Result<Imported, String> {
    read_project(path, false)
}

fn read_project(path: &Path, vocals_only: bool) -> Result<Imported, String> {
    if path.extension().and_then(|extension| extension.to_str()).is_some_and(|extension| extension.eq_ignore_ascii_case("rar")) {
        return Err(uar::RAR_UNSUPPORTED.into());
    }
    if uar::is_uar_path(path) {
        let extracted = uar::extract(path)?;
        let archive_name = path.file_stem().and_then(|stem| stem.to_str()).unwrap_or("Song");
        let result = (|| {
            let parsed = uar::parse_ust(&extracted, archive_name)?;
            let mut project = data::project(parsed)?;
            project.extra.insert("uar".into(), uar::metadata(&extracted, path));
            Ok(Imported {
                project,
                assets: Vec::new(),
                source: path.into(),
                svp_source_version: None,
                musicxml: false,
            })
        })();
        if result.is_err() {
            let _ = std::fs::remove_dir_all(&extracted.temp_dir);
        }
        return result;
    }
    if !supports(path) {
        return Err("PROJECT_UNSUPPORTED_FORMAT".into());
    }
    if crate::storage::ProjectFormat::from_path(path).is_some_and(|format| format != crate::storage::ProjectFormat::Ustx) {
        let loaded = crate::storage::load_with_meta(path)?;
        return Ok(Imported {
            musicxml: false,
            svp_source_version: loaded.needs_sv1_migration().then_some(loaded.source_version),
            project: loaded.project,
            assets: Vec::new(),
            source: path.into(),
        });
    }
    let parsed = native::parse_path(path, vocals_only)?;
    let project = if parsed.data.get("svp").is_some() && !parsed.data["svp"].is_null() {
        let bytes=serde_json::to_vec(&parsed.data["svp"]).map_err(|e|e.to_string())?;
        crate::storage::load_svp_bytes_with_meta(&bytes, path)?.project
    } else {
        data::project(parsed.data)?
    };
    Ok(Imported{project,assets:parsed.assets,source:path.into(),svp_source_version:None,musicxml:parsed.musicxml})
}
impl Imported {
    pub fn extract(&mut self,destination:&Path)->Result<PathBuf,String> {
        let folder=native::extract_assets(&self.source,destination,&mut self.assets)?;
        for file in std::mem::take(&mut self.assets) {
            let path=file.path.ok_or("Archived audio lacks an extraction path")?;
            if let Some(group)=&file.existing_group {

                let clip=self.project.tracks.iter_mut().find(|t|&t.main_ref.group_id==group)
                    .and_then(|t|t.instrumental.as_mut()).and_then(|t|t.clip.as_mut())
                    .ok_or("An archived track reference does not exist")?;
                clip.path=path;
                continue;
            }
            let audio=crate::synthesis::instrumental::load(&path)?;
            let duration=audio.audio.duration_seconds();
            let onset_seconds=self.project.time.seconds_at(file.onset_blick);
            self.project.tracks.push(Track::new(self.project.tracks.len()));
            let track=self.project.tracks.last_mut().unwrap();
            track.name=file.track_name;
            track.instrumental=Some(InstrumentalTrack{clip:Some(AudioClip{path,onset_seconds,duration_seconds:duration,trim_begin_seconds:None,trim_end_seconds:None,bpm:0.0,alternative_bpms:Vec::new(),beat_locations:Vec::new()})});
            track.mixer.insert("mute".into(),file.muted.into());
            if let Some(region)=file.region {track.extra.insert("vprSourceRegion".into(),region);}
        }
        Ok(folder)
    }
}
