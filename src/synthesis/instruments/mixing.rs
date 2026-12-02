use super::{Entry, native::room_stream::RoomStream};
use crate::synthesis::{audio::{ChannelLayout, OutputGains, RenderedAudio}, effects::{Configuration, Processor}};
use std::{collections::BTreeMap, sync::{Arc, atomic::{AtomicBool, Ordering}, mpsc}, thread};

#[derive(Clone, Default)]
pub struct Source {
    pub origin: i64,
    pub expected_end: i64,
    pub frames: usize,
    pub complete: bool,
    pub control_frames: usize,
    pub players: usize,
    pub chunks: Vec<Arc<[f32]>>,
}
impl Source {
    pub fn append(&mut self, at: usize, samples: Arc<[f32]>) -> Result<(), String> {
        let width=8*self.players.max(1);
        if at != self.frames || samples.len() % width != 0 {
            return Err("Discontinuous instrument source stream".into());
        }
        self.frames += samples.len()/width;
        self.chunks.push(samples);
        Ok(())
    }
    fn add(&self, origin: i64, output: &mut [[f32;4]], performance: &super::performance::Performance,member:Option<usize>) {
        let mut position = self.origin;
        let end = origin + output.len() as i64;
        let width=8*self.players.max(1);
        for chunk in &self.chunks {
            let chunk_end = position + (chunk.len()/width) as i64;
            let begin = origin.max(position);
            let stop = end.min(chunk_end);
            if stop > begin {
                let input = ((begin-position) as usize)*width;
                let destination = (begin-origin) as usize;
                let samples=&chunk[input..input+(stop-begin) as usize*width];
                let target=&mut output[destination..destination+(stop-begin) as usize];
                if let Some(member)=member {
                    performance.add_member(self.origin,self.control_frames,self.players.max(1),(begin-self.origin) as usize,samples,target,member);
                }else{performance.add(self.origin,self.control_frames,self.players.max(1),(begin-self.origin) as usize,samples,target);}
            }
            position = chunk_end;
            if position >= end { break; }
        }
    }
}

pub struct Specification {
    pub id: u64,
    pub hash: u64,
    pub references: Vec<u64>,
    pub entry: Entry,
    pub accept_any_v4_signature: bool,
    pub mic_names: Vec<String>,
    pub mic_gains: BTreeMap<String, [f32; 2]>,
    pub room: String,
    pub room_pack: Option<std::path::PathBuf>,
    pub effects: Configuration,
    pub performance: Vec<super::performance::Performance>,
}

pub struct Track {
    spec: Specification,
    state: Option<State>,
    pub mic_names: Vec<String>,
    pub(crate) mic_gains: Vec<Arc<OutputGains>>,
    pub stems: Vec<Vec<Arc<RenderedAudio>>>,
    pub waveforms: Vec<Arc<crate::synthesis::rendered::Waveform>>,
    pitch_signals: Vec<Vec<crate::synthesis::rendered::pitch_visibility::PitchSignal>>,
    pub pending: Option<std::ops::Range<usize>>,
    pub error: Option<String>,
    pub complete: bool,
}
impl Track {
    fn from_spec(spec: Specification, pending: Option<std::ops::Range<usize>>) -> Self {
        let mic_names = spec.mic_names.clone();
        let mic_gains = mic_names
            .iter()
            .map(|name| Arc::new(OutputGains::new(spec.mic_gains.get(name).copied().unwrap_or([0.0; 2]))))
            .collect();
        let stems = vec![Vec::new(); mic_names.len()];
        let pitch_signals = (0..mic_names.len()).map(|_| Vec::new()).collect();
        Self { spec, state: None, mic_names, mic_gains, stems, waveforms: Vec::new(), pitch_signals, pending, error: None, complete: false }
    }

    pub fn update_mic_gains(&mut self, gains: &BTreeMap<String, [f32; 2]>) {
        for (name, atomic) in self.mic_names.iter().zip(&self.mic_gains) {
            atomic.set(gains.get(name).copied().unwrap_or([0.0; 2]));
        }
        self.spec.mic_gains = gains.clone();
    }

    pub fn mic_weight(&self, index: usize) -> f32 {
        let Some(gains) = self.mic_gains.get(index) else {
            return 0.0;
        };
        let g = gains.get();
        g[0].abs().max(g[1].abs())
    }

    pub fn pitch_visible(&self, seconds: f64) -> bool {
        let window = crate::synthesis::rendered::pitch_visibility::PITCH_WINDOW_SECONDS;
        self.pitch_signals.iter().enumerate().any(|(index, signals)| {
            let gain = self.mic_weight(index);
            if gain <= 0.0 { return false; }
            let first = signals.partition_point(|signal| signal.end_seconds() <= seconds - window);
            signals[first..].iter().take_while(|signal| signal.start_seconds() < seconds + window)
                .any(|signal| signal.visible(seconds, gain))
        })
    }
}
struct State {
    effects: Vec<Processor>,
    microphones: RoomStream,
    layout: Vec<Vec<(usize,usize)>>,
    origin: i64,
    cursor: i64,
}
struct Work {
    id: u64,
    hash: u64,
    cancel: Arc<AtomicBool>,
    rx: mpsc::Receiver<Result<(State, bool), String>>,
    pcm: mpsc::Receiver<Publication>,
}

enum Publication {
    Stems(Vec<PublishedStem>),
    Waveform(Arc<crate::synthesis::rendered::Waveform>),
}

struct PublishedStem {
    audio: Arc<RenderedAudio>,
    pitch_signal: crate::synthesis::rendered::pitch_visibility::PitchSignal,
}
impl Drop for Work { fn drop(&mut self) { self.cancel.store(true, Ordering::Release); } }

#[derive(Default)]
pub struct Mixer { pub tracks: BTreeMap<u64, Track>, job: Option<Work> }
impl Mixer {
    pub fn busy(&self) -> bool { self.tracks.values().any(|t| !t.complete && t.error.is_none()) }
    pub fn reference_busy(&self, reference: u64) -> bool {
        self.tracks.values().any(|t|!t.complete && t.error.is_none() && t.spec.references.contains(&reference))
    }
    pub fn errors(&self) -> impl Iterator<Item=(u64, &String)> {
        self.tracks.values().filter_map(|t|t.error.as_ref().map(|e|(&t.spec.references,e)))
            .flat_map(|(ids,error)|ids.iter().map(move |id|(*id,error)))
    }
    pub fn clear(&mut self) { self.job=None;self.tracks.clear(); }
    pub fn sync(&mut self, specifications: Vec<Specification>, sources: &BTreeMap<u64, super::runtime::Output>) {
        let mut retained=std::collections::BTreeSet::new();
        for spec in specifications {
            retained.insert(spec.id);
            if let Some(track) = self.tracks.get_mut(&spec.id)
                && track.spec.hash == spec.hash
            {
                track.update_mic_gains(&spec.mic_gains);
                continue;
            }
            if self.job.as_ref().is_some_and(|j| j.id == spec.id) { self.job = None; }
            let begin = spec.references.iter().filter_map(|r| sources.get(r)).map(|o| o.source.origin).min().unwrap_or(0).max(0) as usize;
            let end = spec.references.iter().filter_map(|r| sources.get(r)).map(|o| o.source.expected_end).max().unwrap_or(0).max(0) as usize;
            self.tracks.insert(spec.id, Track::from_spec(spec, Some(begin..end)));
        }
        self.tracks.retain(|id,_|retained.contains(id));
        if self.job.as_ref().is_some_and(|j|!retained.contains(&j.id)) { self.job=None; }
    }
    pub fn poll(&mut self, sources: &BTreeMap<u64, super::runtime::Output>, ctx: &eframe::egui::Context) -> bool {
        let mut changed=false;
        if let Some(job)=&self.job {
            let track=self.tracks.get_mut(&job.id).unwrap();
            let publish = |track: &mut Track, publication: Publication| {
                let chunk = match publication {
                    Publication::Waveform(waveform) => {
                        track.waveforms.push(waveform);
                        return;
                    }
                    Publication::Stems(chunk) => chunk,
                };
                if let Some(first) = chunk.first()
                    && let Some(pending) = &mut track.pending
                {
                    pending.start = (first.audio.end_seconds() * 48000.).round() as usize;
                    pending.end = pending.end.max(pending.start);
                }
                for ((stem, signals), published) in track.stems.iter_mut().zip(&mut track.pitch_signals).zip(chunk) {
                    signals.push(published.pitch_signal);
                    stem.push(published.audio);
                }
            };
            while let Ok(chunk) = job.pcm.try_recv() {
                publish(track, chunk);
                changed = true;
            }
            let result=match job.rx.try_recv() {
                Ok(result)=>Some(result), Err(mpsc::TryRecvError::Disconnected)=>Some(Err("Instrument mixer stopped".into())),_=>None,
            };
            if let Some(result)=result {
                while let Ok(chunk) = job.pcm.try_recv() {
                    publish(track, chunk);
                }
                if track.spec.hash==job.hash {
                    match result {
                        Ok((state,done))=>{track.state=Some(state);track.complete=done;if done {track.pending=None;}},
                        Err(error)=>{track.error=Some(error);for stem in &mut track.stems { stem.clear(); }track.waveforms.clear();track.pending=None;},
                    }
                }
                self.job=None;changed=true;
            }
        }
        if self.job.is_none() {
            let candidate=self.tracks.iter().filter(|(_,t)|!t.complete && t.error.is_none())
                .filter_map(|(&id,t)| {
                    let input:Option<Vec<_>>=t.spec.references.iter().map(|r|sources.get(r).map(|o|o.source.clone())).collect();
                    let input=input?;
                    let origin=input.iter().map(|s|s.origin).min()?;
                    let complete=input.iter().all(|s|s.complete);
                    let available=input.iter().filter(|s|!s.complete).map(|s|s.origin+s.frames as i64).min().unwrap_or(i64::MAX);
                    let source_end=input.iter().map(|s|s.origin+s.frames as i64).max()?;
                    let tail=if t.spec.effects.enabled() {
                        (24000i64 + t.spec.effects.reverb.map_or(0,|p|(p.decay*48000.) as i64)).min(960000)
                    } else {0};
                    let end=source_end.saturating_add(if complete {tail} else {0});
                    let cursor=t.state.as_ref().map_or(origin,|s|s.cursor);
                    let until=available.min(end).min(cursor+65536);
                    if until<=cursor && !(complete && until==end) {return None;}
                    Some((id,origin,cursor,until,complete && until==end,input))
                }).min_by_key(|c|c.2);
            if let Some((id,origin,_,until,done,input))=candidate {
                let track=self.tracks.get_mut(&id).unwrap();
                let mut state=track.state.take();
                let main=track.spec.entry.main.clone();let mic_names=track.spec.mic_names.clone();let settings=track.spec.effects.clone();
                let room=track.spec.room.clone();let room_pack=track.spec.room_pack.clone();
                let performance=track.spec.performance.clone();
                let accept_any_v4_signature = track.spec.accept_any_v4_signature;
                let hash=track.spec.hash;let cancel=Arc::new(AtomicBool::new(false));let stop=cancel.clone();let wake=ctx.clone();
                let (tx,rx)=mpsc::channel();let (pcm_tx,pcm)=mpsc::channel();
                thread::spawn(move || {
                    let result=(|| -> Result<(State,bool),String> {
                        let groups:Vec<_>=input.iter().map(|s|s.players.max(1)).collect();
                        let mut state=match state.take() {Some(s)=>s,None=> {
                            let microphones=RoomStream::new(&main,&mic_names,&room,room_pack.as_deref(),accept_any_v4_signature,&groups)?;
                            let layout=microphones.layout();
                            let lanes=layout.len().max(1);
                            State{effects:(0..lanes).map(|_|Processor::new(&settings)).collect(),microphones,layout,origin,cursor:origin}
                        }};
                        let mut emit = |at: usize, mut stems: Vec<Vec<f32>>| -> Result<(), String> {
                            let position = state.origin + at as i64;
                            if position < 0 {
                                let skip = position.unsigned_abs() as usize;
                                for samples in &mut stems {
                                    let count = skip.min(samples.len());
                                    samples.drain(..count);
                                }
                            }
                            if stems.first().is_some_and(|s| !s.is_empty()) {
                                let mut rendered = Vec::with_capacity(stems.len());
                                for samples in stems {
                                    let audio = Arc::new(
                                        RenderedAudio::new(48000, position.max(0) as f64 / 48000., ChannelLayout::Mono, samples)
                                            .map_err(|e| e.to_string())?,
                                    );
                                    let pitch_signal = crate::synthesis::rendered::pitch_visibility::PitchSignal::new(&audio);
                                    rendered.push(PublishedStem { audio, pitch_signal });
                                }
                                pcm_tx.send(Publication::Stems(rendered)).map_err(|_| "Instrument mix cancelled")?;
                                wake.request_repaint();
                            }
                            Ok(())
                        };
                        while state.cursor<until {
                            if stop.load(Ordering::Acquire) {return Err("Instrument mix cancelled".into());}
                            let count=(until-state.cursor).min(4096) as usize;
                            let spatial=state.microphones.spatial();
                            let mut block=vec![vec![[0.;4];count];state.effects.len()];
                            let mut waveform = vec![0.0; count];
                            for (lane,frames) in block.iter_mut().enumerate() {
                                if spatial {
                                    for &(source,member) in &state.layout[lane] {
                                        input[source].add(state.cursor,frames,&performance[source],Some(member));
                                    }
                                }else{for (source,controls) in input.iter().zip(&performance) {source.add(state.cursor,frames,controls,None);}}
                                super::waveform::accumulate(frames, &mut waveform);
                                state.effects[lane].process(frames);
                            }
                            if let Some(waveform) = super::waveform::from_mixed(state.cursor, waveform)? {
                                pcm_tx.send(Publication::Waveform(waveform)).map_err(|_| "Instrument mix cancelled")?;
                            }
                            state.microphones.feed(&block,count,false,&stop,&mut emit)?;
                            state.cursor+=count as i64;
                        }
                        if done {state.microphones.feed(&vec![Vec::new();state.effects.len()],0,true,&stop,&mut emit)?;}
                        Ok((state,done))
                    })();
                    let _=tx.send(result);wake.request_repaint();
                });
                self.job=Some(Work {id,hash,cancel,rx,pcm});
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_mic_gains_preserves_stems_and_state() {
        let make_spec = |decca: [f32; 2]| Specification {
            id: 1,
            hash: 42,
            references: vec![1],
            entry: Entry {
                selection: crate::model::InstrumentSelection {
                    database_id: "id".into(),
                    revision: crate::synthesis::voice::VoiceRevision::release(100),
                },
                name: "Test".into(),
                vendor: String::new(),
                main: std::path::PathBuf::new(),
                auxiliary: None,
                pitch_range: None,
                gain_db: 0.0,
                microphones: vec!["Close-Spot".into(), "Decca-L".into()],
                close_microphones: BTreeMap::new(),
                identity: String::new(),
                room: None,
                artwork: None,
                explicit_vibrato: false,
                articulations: Default::default(),
            },
            accept_any_v4_signature: false,
            mic_names: vec!["Close-Spot".into(), "Decca-L".into()],
            mic_gains: BTreeMap::from([
                ("Close-Spot".into(), [1.0, 1.0]),
                ("Decca-L".into(), decca),
            ]),
            room: String::new(),
            room_pack: None,
            effects: Default::default(),
            performance: Vec::new(),
        };
        let mut mixer = Mixer::default();
        mixer.sync(vec![make_spec([0.0, 0.0])], &BTreeMap::new());
        let stem_audio = Arc::new(
            RenderedAudio::new(48_000, 0.0, ChannelLayout::Mono, vec![0.1; 100]).unwrap(),
        );
        mixer.tracks.get_mut(&1).unwrap().stems[0].push(stem_audio.clone());
        mixer.tracks.get_mut(&1).unwrap().complete = true;

        mixer.sync(vec![make_spec([0.75, 0.0])], &BTreeMap::new());

        let track = &mixer.tracks[&1];
        assert!(track.complete);
        assert_eq!(track.stems[0].len(), 1);
        assert!(Arc::ptr_eq(&track.stems[0][0], &stem_audio));
        assert!((track.mic_weight(1) - 0.75).abs() < 1e-6);
    }
}
