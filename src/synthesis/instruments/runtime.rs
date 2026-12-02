use super::{Catalog, Entry, InstrumentSettings, WaveformSource, backend};
use crate::model::Project;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
    },
    thread,
};

pub struct Output {
    pub track: u64,
    pub source: super::mixing::Source,
    pub pitch: Vec<f32>,
    pub member_pitch: Vec<Vec<f32>>,
    pub origin: f64,
    pub controls: BTreeMap<u64, super::EffectiveNote>,
}
struct Request {
    hash: u64,
    entry: Entry,
    notes: Vec<Value>,
    /// Per-model-frame tone-shift ratio (empty: none).
    tone: Vec<f32>,
    ambient: u32,
    players: usize,
    offset: i64,
    prepared: Option<Box<backend::EnsembleStream>>,
    waveform: Result<Option<WaveFile>, String>,
    /// Render-cache key: the inputs without per-session note ids.
    key: u64,
    note_ids: Vec<u64>,
    /// A disk-cached render to load instead of rendering.
    cached: Option<std::path::PathBuf>,
    /// Bounded stream working set in control frames times players.
    weight: usize,
}

#[derive(Clone, serde::Serialize)]
pub(super) struct WaveFile {
    path: std::path::PathBuf,
    length: u64,
    modified: std::time::SystemTime,
}

impl WaveFile {
    pub(super) fn read(path: std::path::PathBuf) -> Result<Self, String> {
        if !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("dnni")) {
            return Err("Select a DNNI waveform file".into());
        }
        let metadata = std::fs::metadata(&path).map_err(|e| e.to_string())?;
        if !metadata.is_file() {
            return Err("Select a DNNI waveform file".into());
        }
        Ok(Self { path, length: metadata.len(), modified: metadata.modified().map_err(|e| e.to_string())? })
    }
}
/// Group renders allowed at once: about one per eight hardware threads, up to three, since
/// each render already spreads its large kernels over every core.
/// Streaming buffers are bounded independently of phrase length.
const STREAM_WORKING_FRAMES: usize = 4096;
const WEIGHT_BUDGET: usize = STREAM_WORKING_FRAMES * 3;
enum Update { Prepared(Vec<f32>,Vec<Vec<f32>>,Vec<super::EffectiveNote>), Source(usize, Arc<[f32]>), Yield(Request), Complete { persist: bool } }
struct Job {
    hash: u64,
    weight: usize,
    key: u64,
    note_ids: Vec<u64>,
    cancel: Arc<AtomicBool>,
    rx: Receiver<Result<Update, String>>,
}
struct Scan {
    rx: Receiver<Result<Catalog, String>>,
    cancel: Arc<AtomicBool>,
}
impl Drop for Scan {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}

#[derive(Default)]
pub struct Instruments {
    pub catalog: Catalog,
    pub scan_error: Option<String>,
    pub errors: BTreeMap<u64, String>,
    pub outputs: BTreeMap<u64, Output>,
    pub mixer: super::mixing::Mixer,
    mix_errors: BTreeMap<u64,String>,
    settings: InstrumentSettings,
    zero_gru_weights: bool,
    hashes: BTreeMap<u64, u64>,
    requests: BTreeMap<u64, Request>,
    scan: Option<Scan>,
    scan_started: bool,
    sync_needed: bool,
    jobs: BTreeMap<u64, Job>,
    pub pending: BTreeMap<u64, std::ops::Range<usize>>,
    cache: super::render_cache::RenderCache,
}

impl Instruments {
    pub fn waveform_override_path(
        &self,
        source: Option<&WaveformSource>,
    ) -> Result<Option<std::path::PathBuf>, String> {
        match source {
            Some(WaveformSource::File(path)) => Ok(Some(path.clone())),
            Some(WaveformSource::Instrument(selection)) => self.entry(selection)
                .map(|entry| Some(entry.main.clone()))
                .ok_or_else(|| "Instrument is not installed or selected".into()),
            None => Ok(None),
        }
    }

    fn waveform_source(&self) -> Result<Option<WaveFile>, String> {
        if !self.settings.waveform_override_enabled {
            return Ok(None);
        }
        let path = self.waveform_override_path(self.settings.waveform_override.as_ref())?
            .ok_or("Select a waveform override source")?;
        WaveFile::read(path).map(Some)
    }

    pub fn deferred(settings: InstrumentSettings) -> Self {
        Self {
            settings,
            ..Default::default()
        }
    }
    pub fn ensure_scan(&mut self, ctx: &eframe::egui::Context) {
        if !self.scan_started {
            self.rescan(ctx);
        }
    }
    pub fn new(settings: InstrumentSettings, ctx: &eframe::egui::Context) -> Self {
        let mut s = Self {
            settings,
            ..Default::default()
        };
        s.rescan(ctx);
        s
    }
    pub fn entry(&self, selection: &crate::model::InstrumentSelection) -> Option<&Entry> {
        self.catalog
            .entries
            .iter()
            .find(|e| e.selection == *selection)
    }
    pub fn for_track(&self, track: &crate::model::Track) -> Option<&Entry> {
        let config = track.instrument.as_ref()?;
        if let Some(selected) = &config.selection {
            return self.entry(selected);
        }
        let name = track.main_ref.database.get("name")?.as_str()?;
        let revision = track.main_ref.database.get("version")?.as_str()?.parse().ok()?;
        self.catalog
            .entries
            .iter()
            .filter(|entry| entry.name == name && entry.selection.revision == revision)
            .min_by_key(|entry| entry.auxiliary.is_none())
    }

    pub fn requested_selection(&self, track: &crate::model::Track) -> Option<crate::model::InstrumentSelection> {
        if let Some(selection) = &track.instrument.as_ref()?.selection {
            return Some(selection.clone());
        }
        let name = track.main_ref.database.get("name")?.as_str()?;
        let revision = track.main_ref.database.get("version")?.as_str()?.parse().ok()?;
        let mut ids = self.catalog.entries.iter().filter(|entry| entry.name == name)
            .map(|entry| &entry.selection.database_id);
        let database_id = ids.next()?;
        ids.all(|id| id == database_id).then(|| crate::model::InstrumentSelection {
            database_id: database_id.clone(), revision,
        })
    }

    fn load_error(&self, selection: &crate::model::InstrumentSelection) -> Option<String> {
        let mut errors: Vec<_> = self.catalog.unavailable.iter()
            .filter(|failure| &failure.selection == selection)
            .flat_map(|failure| failure.errors.iter().map(String::as_str))
            .collect();
        errors.sort_unstable();
        errors.dedup();
        (!errors.is_empty()).then(|| errors.join("\n"))
    }
    pub fn is_scanning(&self) -> bool {
        self.scan.is_some()
    }
    pub fn busy(&self) -> bool {
        !self.jobs.is_empty() || !self.requests.is_empty() || self.mixer.busy()
    }
    pub fn ready(&self) -> bool {
        !self.busy() && self.pending.is_empty() && self.errors.is_empty()
    }
    pub fn reference_busy(&self, id: u64) -> bool {
        self.requests.contains_key(&id) || self.jobs.contains_key(&id) || self.mixer.reference_busy(id)
    }
    pub fn reset(&mut self) {
        self.sync_needed = true;
        self.jobs.clear();
        self.requests.clear();
        self.hashes.clear();
        self.outputs.clear();
        self.errors.clear();
        self.mix_errors.clear();
        self.pending.clear();
        self.mixer.clear();
    }
    pub fn retry_errors(&mut self) {
        self.sync_needed = true;
        for id in self.errors.keys() {
            self.hashes.remove(id);
        }
        self.errors.clear();
    }
    pub fn rescan(&mut self, ctx: &eframe::egui::Context) {
        self.scan = None;
        self.scan_started = true;
        self.reset();
        self.catalog = Catalog::default();
        self.scan_error = None;
        let settings = self.settings.clone();
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = Arc::clone(&cancel);
        thread::spawn(move || {
            let _ = tx.send(backend::scan(&settings, stop));
            ctx.request_repaint();
        });
        self.scan = Some(Scan { rx, cancel });
    }
    pub fn configure(&mut self, settings: InstrumentSettings, ctx: &eframe::egui::Context) {
        let scan = settings.sources != self.settings.sources
            || settings.accept_any_v4_signature != self.settings.accept_any_v4_signature;
        let waveform = settings.waveform_override_enabled != self.settings.waveform_override_enabled
            || settings.waveform_override != self.settings.waveform_override;
        let performance = settings.local_performance != self.settings.local_performance;
        if settings != self.settings {
            self.settings = settings;
            if scan {
                self.rescan(ctx);
            } else if waveform || performance {
                self.reset();
            }
        }
    }
    pub fn poll(&mut self, ctx: &eframe::egui::Context, playhead: i64) -> bool {
        let mut changed = false;
        if let Some(result) = self.scan.as_ref().and_then(|r| match r.rx.try_recv() {
            Ok(v) => Some(v),
            Err(mpsc::TryRecvError::Disconnected) => Some(Err("Instrument scanner stopped".into())),
            _ => None,
        }) {
            self.scan = None;
            self.sync_needed = true;
            match result {
                Ok(c) => self.catalog = c,
                Err(e) => self.scan_error = Some(e),
            };
            changed = true;
        }
        let active: Vec<u64> = self.jobs.keys().copied().collect();
        for reference in active {
            while let Some(result) = self.jobs.get(&reference).and_then(|j| match j.rx.try_recv() {
                Ok(v) => Some(v),
                Err(mpsc::TryRecvError::Disconnected) => {
                    Some(Err("Instrument renderer stopped".into()))
                }
                _ => None,
            }) {
                let current = self.jobs.get(&reference).is_some_and(|job| self.hashes.get(&reference) == Some(&job.hash));
                if current {
                    match result {
                        Ok(Update::Prepared(pitch,members,controls)) => {
                            if let Some(output)=self.outputs.get_mut(&reference) {
                                output.source.control_frames=pitch.len();output.pitch=pitch;
                                output.member_pitch=members;
                                output.controls=controls.into_iter().map(|c|(c.id,c)).collect();
                            }
                        }
                        Ok(Update::Source(at,audio)) => {
                            if let Some(output)=self.outputs.get_mut(&reference) {
                                if let Err(error)=output.source.append(at,audio) {self.errors.insert(reference,error);self.jobs.remove(&reference);}
                            }
                        }
                        Ok(Update::Yield(request)) => {self.requests.insert(reference,request);self.jobs.remove(&reference);}
                        Ok(Update::Complete { persist }) => {
                            if let Some(output)=self.outputs.get_mut(&reference){output.source.complete=true;}
                            self.remember(reference, persist);
                            self.pending.remove(&reference);self.errors.remove(&reference);self.jobs.remove(&reference);
                        }
                        Err(e) => {
                            self.errors.insert(reference, e);self.outputs.remove(&reference);self.pending.remove(&reference);self.jobs.remove(&reference);
                        }
                    }
                } else {self.jobs.remove(&reference);}
                changed = true;
            }
        }
        // Several groups render at once: each render leaves cores idle in its sequential
        // stretches, and results do not depend on what else is running.
        while self.jobs.len() < super::render_workers::count()
            && let Some(reference) = self.requests.iter()
                .filter(|(id, _)| !self.jobs.contains_key(id))
                .filter(|(_, r)| self.jobs.is_empty()
                    || self.jobs.values().map(|j| j.weight).sum::<usize>() + r.weight <= WEIGHT_BUDGET)
                .min_by_key(|(id, request)| {
                    let frontier = request.offset + request.prepared.as_ref().map_or(0, |stream| stream.ready() as i64);
                    let ended = self.pending.get(id).is_some_and(|range| range.end as i64 <= playhead);
                    let priority = if ended { 2 } else if frontier <= playhead { 0 } else { 1 };
                    (priority, frontier.abs_diff(playhead))
                }).map(|(id,_)|*id)
        {
            let request=self.requests.remove(&reference).unwrap();
            let job = self.spawn(request, ctx);
            self.jobs.insert(reference, job);
        }
        changed |= self.mixer.poll(&self.outputs, ctx);
        for (id,error) in self.mixer.errors() {self.errors.insert(id,error.clone());self.mix_errors.insert(id,error.clone());}
        changed
    }
    fn spawn(&self, mut request: Request, ctx: &eframe::egui::Context) -> Job {
        let settings = self.settings.clone();
        let zero = self.zero_gru_weights;
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = Arc::clone(&cancel);
        let wake = ctx.clone();
        let (tx, rx) = mpsc::channel();
        let (hash, weight) = (request.hash, request.weight);
        let (key, note_ids) = (request.key, request.note_ids.clone());
        super::render_workers::spawn(move || {
            let result=crate::synthesis::execution::scope_gru_weights(zero, || -> Result<Update,String> {
                if request.prepared.is_none()
                    && let Some(path) = request.cached.take()
                    && let Ok(hit) = super::render_cache::load(&path)
                    && let Some(controls) = hit.controls_for(&request.note_ids)
                {
                    tx.send(Ok(Update::Prepared(hit.pitch, hit.member_pitch, controls))).map_err(|_|"Instrument render cancelled")?;
                    let mut at = 0;
                    for chunk in hit.chunks {
                        let frames = chunk.len() / (8 * request.players.max(1));
                        tx.send(Ok(Update::Source(at, chunk))).map_err(|_|"Instrument render cancelled")?;
                        at += frames;
                    }
                    wake.request_repaint();
                    return Ok(Update::Complete { persist: false });
                }
                if request.prepared.is_none(){
                    let waveform = request.waveform.as_ref().map_err(Clone::clone)?
                        .as_ref().map(|source| source.path.as_path());
                    let prepared=backend::prepare(&settings,&request.entry,std::mem::take(&mut request.notes),&request.tone,request.ambient,request.players,stop.clone(),waveform)?;
                    tx.send(Ok(Update::Prepared(prepared.pitch.clone(),prepared.member_pitch.clone(),prepared.controls.clone()))).map_err(|_|"Instrument render cancelled")?;wake.request_repaint();
                    request.prepared=Some(Box::new(prepared));
                }
                let prepared=request.prepared.as_mut().unwrap();
                let finished=prepared.advance(stop,&mut |at,pcm|{
                    tx.send(Ok(Update::Source(at,Arc::from(pcm)))).map_err(|_|"Instrument render cancelled")?;wake.request_repaint();Ok(())
                })?;
                if finished {Ok(Update::Complete { persist: true })}
                else {Ok(Update::Yield(request))}
            });
            let _=tx.send(result);
            wake.request_repaint();
        });
        Job {
            hash,
            weight,
            key,
            note_ids,
            cancel,
            rx,
        }
    }
    /// Keeps the finished render of `reference` for identical future requests.
    fn remember(&mut self, reference: u64, persist: bool) {
        let (Some(job), Some(output)) = (self.jobs.get(&reference), self.outputs.get(&reference)) else { return };
        let Some(controls) = job.note_ids.iter().map(|id| output.controls.get(id).cloned()).collect() else {
            return;
        };
        let rendered = super::render_cache::Rendered {
            pitch: output.pitch.clone(),
            member_pitch: output.member_pitch.clone(),
            controls,
            frames: output.source.frames,
            chunks: output.source.chunks.clone(),
        };
        self.cache.put(job.key, rendered, persist);
    }
    pub fn sync(
        &mut self,
        project: &Project,
        settings: InstrumentSettings,
        zero_gru_weights: bool,
        ctx: &eframe::egui::Context,
    ) {
        self.configure(settings, ctx);
        if self.zero_gru_weights != zero_gru_weights {
            self.zero_gru_weights = zero_gru_weights;
            self.reset();
        }
        for (id,error) in std::mem::take(&mut self.mix_errors) {
            if self.errors.get(&id)==Some(&error){self.errors.remove(&id);}
        }
        if project.tracks.iter().any(|t| t.is_instrument()) {
            self.ensure_scan(ctx);
        }
        let waveform = self.waveform_source();
        let mut retain = std::collections::BTreeSet::new();
        for track in &project.tracks {
            let Some(config) = &track.instrument else {
                continue;
            };
            let Some(entry) = self.for_track(track).cloned() else {
                let load_error = self.requested_selection(track).as_ref()
                    .and_then(|selection| self.load_error(selection));
                for reference in track.references() {
                    self.outputs.remove(&reference.id);
                    self.hashes.remove(&reference.id);
                    self.requests.remove(&reference.id);
                    self.jobs.remove(&reference.id);
                    if config.selection.is_none() && track.main_ref.database.get("name").is_none() {
                        continue;
                    }
                    if reference.mute
                        || !project
                            .group(&reference.group_id)
                            .is_some_and(|g| g.notes.iter().any(|n| !n.muted()))
                    {
                        continue;
                    }
                    retain.insert(reference.id);
                    if self.is_scanning() {
                        self.pending.insert(reference.id, 0..1);
                    } else {
                        self.pending.remove(&reference.id);
                        self.errors.insert(
                            reference.id,
                            load_error.clone()
                                .or_else(|| self.scan_error.clone()).unwrap_or_else(|| {
                                "Instrument is not installed or selected".into()
                            }),
                        );
                    }
                }
                continue;
            };
            let selected = &entry.selection;
            for reference in track.references() {
                let id = reference.id;
                if reference.mute {
                    continue;
                }
                let Some(group) = project.group(&reference.group_id) else {
                    continue;
                };
                let note_issues = crate::synthesis::plan::note_issues::timeline(
                    group.notes.iter().map(|note|
                        (note.id, note.onset, note.duration, note.pitch, note.muted())),
                );
                let (transpose,players)=match super::performance::transpose(reference).and_then(|t|super::players(reference).map(|n|(t,n))) {
                    Ok(value)=>value,
                    Err(error)=>{
                        retain.insert(id);self.outputs.remove(&id);self.pending.remove(&id);
                        self.hashes.remove(&id);self.requests.remove(&id);
                        self.jobs.remove(&id);
                        self.errors.insert(id,error);continue;
                    }
                };
                let playable = |note: &&crate::model::Note| !note.muted() && !note_issues.contains_key(&note.id);
                let onsets:std::collections::BTreeSet<_>=group.notes.iter().filter(playable).map(|n|n.onset).collect();
                let ends:std::collections::BTreeSet<_>=group.notes.iter().filter(playable).map(|n|n.onset+n.duration).collect();
                let mut notes:Vec<_>=group.notes.iter().filter(playable).filter_map(|n|{
                    let onset=n.onset+reference.blick_offset;let end=onset+n.duration;
                    if end<=reference.blick_absolute_begin||onset>=reference.visible_end(){return None}
                    let start=(project.time.seconds_at(onset)*200.0).round() as i64;
                    let length=(project.time.seconds_at(end)*200.0).round() as i64-start;
                    let takes=n.extra.get("takes");let active=takes.and_then(|v|v.get("activeTakeId")).and_then(Value::as_u64).unwrap_or(0);
                    let take=takes.and_then(|v|v.get("takes")).and_then(Value::as_array).and_then(|a|a.iter().find(|t|t.get("id").and_then(Value::as_u64)==Some(active)));
                    Some(json!({
                        "id":n.id,"start":start,"length":length.max(1),
                        "duration_ticks":n.duration,
                        "linked_before":ends.contains(&n.onset),
                        "linked_after":onsets.contains(&(n.onset+n.duration)),
                        "time_dispersion":n.attributes.get("cTimeDispersion").cloned().unwrap_or(json!(1.0)),
                        "pitch_dispersion":n.attributes.get("cPitchDispersion").cloned().unwrap_or(json!(0.0)),
                        "dynamic":n.attributes.get("dynamic").cloned().unwrap_or(json!(0.5)),
                        "automatic_dynamics":!n.attributes.get("dynamic").is_some_and(Value::is_number),
                        "automatic_articulations":n.attributes.get("articulationsFixed").and_then(Value::as_bool)==Some(false),
                        "direction":reference.extra.get("voice").and_then(|v|v.get("performanceDirection")).cloned().unwrap_or(json!("")),
                        "articulations":n.attributes.get("articulations").cloned().unwrap_or(json!([])),
                        "vibrato_depth":n.attributes.get("dF0VbrMod").cloned().unwrap_or(json!(1.0)),
                        "vibrato_frequency":n.attributes.get("fF0VbrMod").cloned().unwrap_or(json!(0.0)),
                        "vibrato_hz":n.attributes.get("fF0Vbr").cloned(),
                        "vibrato_phase":n.attributes.get("pF0Vbr").cloned(),
                        "vibrato_envelope":super::vibrato::envelope(group.parameters.get("vibratoEnv"),n,length.max(1) as usize),
                        "dynamics_curve":super::note_dynamics::frames(n,length.max(1) as usize),
                        "pitch":(n.pitch+reference.pitch_offset) as f64+n.extra.get("detune").and_then(Value::as_f64).unwrap_or(0.0)/100.0+transpose,
                        "pitch_seed":take.and_then(|t|t.get("seedPitch")).and_then(Value::as_u64).unwrap_or(0),
                        "timbre_seed":take.and_then(|t|t.get("seedTimbre")).and_then(Value::as_u64).unwrap_or(0)
                    }))
                }).collect();
                notes.sort_by_key(|n| n["start"].as_i64().unwrap_or(0));
                if notes.is_empty() {
                    continue;
                }
                retain.insert(id);
                if !self.settings.can_render(&entry){
                    self.outputs.remove(&id);self.pending.remove(&id);self.requests.remove(&id);
                    let error = self.load_error(selected).unwrap_or_else(||
                        "Instrument auxiliary model is not installed in the selected version directory".into());
                    self.errors.insert(id, error);
                    continue;
                }
                let first = notes[0]["start"].as_i64().unwrap();
                let offset = (first - 100) * 240;
                for n in &mut notes {
                    n["start"] = json!(n["start"].as_i64().unwrap() - first + 100);
                }
                let frames = notes.last().map_or(0, |n| n["start"].as_i64().unwrap_or(0) + n["length"].as_i64().unwrap_or(0) + 100).max(0) as usize;
                let tone = match super::performance::tone_shift(&project.time, group, reference, offset, frames) {
                    Ok(tone) => tone,
                    Err(error) => {
                        self.outputs.remove(&id);self.pending.remove(&id);self.requests.remove(&id);
                        self.hashes.remove(&id);self.jobs.remove(&id);
                        self.errors.insert(id, error);
                        continue;
                    }
                };
                let note_ids: Vec<u64> = notes.iter().map(|n| n["id"].as_u64().unwrap_or(0)).collect();
                let anonymous: Vec<Value> = notes.iter().cloned().map(|mut n| {
                    if let Some(note) = n.as_object_mut() { note.remove("id"); }
                    n
                }).collect();
                let encode = |notes: &Vec<Value>| serde_json::to_vec(&(
                    selected,
                    offset,
                    notes,
                    &tone,
                    config.ambient_seed,
                    players,
                    self.settings.key(selected),
                    &entry.identity,
                    &waveform,
                    zero_gru_weights,
                    self.settings.trill_vibrato,
                    self.settings.local_performance,
                    entry
                        .auxiliary
                        .as_ref()
                        ,
                    entry
                        .auxiliary
                        .as_ref()
                        .and_then(|p| std::fs::metadata(p).ok())
                        .map(|m| {
                            (
                                m.len(),
                                m.modified()
                                    .ok()
                                    .and_then(|d| d.duration_since(std::time::UNIX_EPOCH).ok())
                                    .map(|d| d.as_nanos()),
                            )
                        }),
                ))
                .unwrap();
                let hash = xxhash_rust::xxh3::xxh3_64(&encode(&notes));
                let key = xxhash_rust::xxh3::xxh3_64(&encode(&anonymous));
                if self.hashes.get(&id) == Some(&hash) {
                    continue;
                }
                self.hashes.insert(id, hash);
                self.outputs.remove(&id);
                self.errors.remove(&id);
                self.jobs.remove(&id);
                let last = notes.last().unwrap();
                let weight = (last["start"].as_i64().unwrap() + last["length"].as_i64().unwrap() + 100)
                    .max(0) as usize;
                let weight = weight.min(STREAM_WORKING_FRAMES) * players.max(1);
                let end =
                    ((last["start"].as_i64().unwrap() + last["length"].as_i64().unwrap() + 100)
                        * 240
                        + offset)
                        .max(0) as usize;
                if let Some(hit) = self.cache.get(key)
                    && let Some(controls) = hit.controls_for(&note_ids)
                {
                    self.pending.remove(&id);
                    self.requests.remove(&id);
                    self.outputs.insert(id, Output {
                        track: track.id,
                        origin: offset as f64 / 48000.,
                        pitch: hit.pitch.clone(),
                        member_pitch: hit.member_pitch.clone(),
                        controls: controls.into_iter().map(|c| (c.id, c)).collect(),
                        source: hit.source(offset, end as i64, players),
                    });
                    continue;
                }
                self.pending.insert(id, offset.max(0) as usize..end);
                self.outputs.insert(id,Output {track:track.id,origin:offset as f64/48000.,pitch:Vec::new(),member_pitch:Vec::new(),controls:BTreeMap::new(),
                    source:super::mixing::Source {origin:offset,expected_end:end as i64,players,..Default::default()}});
                self.requests.insert(
                    id,
                    Request {
                        hash,
                        entry: entry.clone(),
                        notes,
                        tone,
                        ambient: config.ambient_seed,
                        players,
                        offset,
                        prepared:None,
                        waveform: waveform.clone(),
                        key,
                        cached: super::render_cache::disk_path(key).filter(|path| path.is_file()),
                        weight,
                        note_ids,
                    },
                );
            }
        }
        self.pending.retain(|id, _| retain.contains(id));
        self.hashes.retain(|id, _| retain.contains(id));
        self.outputs.retain(|id, _| retain.contains(id));
        self.errors.retain(|id, _| retain.contains(id));
        self.requests.retain(|id, _| retain.contains(id));
        self.jobs.retain(|id, _| retain.contains(id));
        let mut specifications=Vec::new();
        for track in &project.tracks {
            if track.instrument.is_none(){continue;}
            let Some(entry)=self.for_track(track).cloned() else {continue};
            let references:Vec<_>=track.references().filter(|r|!r.mute && self.outputs.contains_key(&r.id)).map(|r|r.id).collect();
            if references.is_empty(){continue;}
            let effects=match track.mixer.get("fxParams") {
                Some(value)=>crate::synthesis::effects::Configuration::read(value),None=>Ok(Default::default()),
            };
            let effects=match effects {Ok(v)=>v,Err(e)=>{for id in references {self.errors.insert(id,e.clone());self.mix_errors.insert(id,e.clone());}continue;}};
            let performance:Result<Vec<_>,String>=references.iter().map(|id| {
                let reference=track.references().find(|r|r.id==*id).ok_or("Instrument group reference missing")?;
                let group=project.group(&reference.group_id).ok_or("Instrument group missing")?;
                super::performance::Performance::read(&project.time,group,reference,entry.gain_db)
            }).collect();
            let performance=match performance {Ok(v)=>v,Err(e)=>{for id in references {self.errors.insert(id,e.clone());self.mix_errors.insert(id,e.clone());}continue;}};
            let microphones=super::microphones::Configuration::read(track.mixer.get("micParams"),&entry.microphones,entry.room.as_deref());
            let microphones=match microphones {Ok(v)=>v,Err(e)=>{for id in references {self.errors.insert(id,e.clone());self.mix_errors.insert(id,e.clone());}continue;}};
            let room=microphones.room.name.clone();
            let mut mic_names = entry.microphones.clone();
            mic_names.sort();
            let mic_gains = microphones.stereo_gains(&mic_names);
            let room_pack=self.settings.room_pack();
            let room_identity=room_pack.as_ref().and_then(|p|std::fs::metadata(p).ok())
                .map(|m|(m.len(),m.modified().ok()));
            let inputs:Vec<_>=references.iter().map(|id|(id,self.hashes.get(id))).collect();
            let hash=xxhash_rust::xxh3::xxh3_64(&serde_json::to_vec(&(&inputs,&mic_names,&room,&room_pack,&room_identity,track.mixer.get("fxParams"),&performance)).unwrap());
            specifications.push(super::mixing::Specification {id:track.id,hash,references,entry,mic_names,mic_gains,room,room_pack,effects,performance,
                accept_any_v4_signature: self.settings.accept_any_v4_signature});
        }
        self.mixer.sync(specifications,&self.outputs);
        self.sync_needed = false;
    }

    pub fn needs_sync(&self) -> bool {
        self.sync_needed
    }
}
