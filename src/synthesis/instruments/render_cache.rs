//! Finished instrument renders, reused when a note group's render inputs match a previous one:
//! in memory for undo/redo and toggling settings back, on disk across sessions.
//!
//! Keys cover every render input except per-session note ids, plus [`RENDER_VERSION`] and the
//! identity of the performance controller module, so a hit is always exactly the audio this
//! build would render again. Rebuilding RynthV keeps the cache; changing what a render sounds
//! like must bump [`RENDER_VERSION`].

use super::{EffectiveNote, mixing::Source};
use std::{
    collections::VecDeque,
    fs,
    io::{BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock, mpsc},
    time::SystemTime,
};

/// Renders kept after their group stops using them (undo/redo, toggling back). Long groups
/// run to hundreds of megabytes each, so this stays modest.
const MEMORY_BYTES: usize = 512 << 20;
const DISK_BYTES: u64 = 4 << 30;
const MAGIC: &[u8; 4] = b"RVI1";
/// Bump whenever instrument rendering changes its output, so older cached renders stop matching.
const RENDER_VERSION: u32 = 3;

#[derive(Clone)]
pub(super) struct Rendered {
    pub pitch: Vec<f32>,
    pub member_pitch: Vec<Vec<f32>>,
    /// Effective controls in note order (ids are reassigned from the current notes).
    pub controls: Vec<EffectiveNote>,
    pub frames: usize,
    pub chunks: Vec<Arc<[f32]>>,
}

impl Rendered {
    fn bytes(&self) -> usize {
        4 * (self.pitch.len()
            + self.member_pitch.iter().map(Vec::len).sum::<usize>()
            + self.chunks.iter().map(|chunk| chunk.len()).sum::<usize>())
    }

    /// The finished source stream as a fresh render would leave it.
    pub fn source(&self, origin: i64, expected_end: i64, players: usize) -> Source {
        Source {
            origin,
            expected_end,
            frames: self.frames,
            complete: true,
            control_frames: self.pitch.len(),
            players,
            chunks: self.chunks.clone(),
        }
    }

    /// Controls relabelled with `ids`, the current notes in render order.
    pub fn controls_for(&self, ids: &[u64]) -> Option<Vec<EffectiveNote>> {
        (self.controls.len() == ids.len()).then(|| {
            self.controls
                .iter()
                .zip(ids)
                .map(|(control, id)| EffectiveNote { id: *id, ..control.clone() })
                .collect()
        })
    }
}

#[derive(Default)]
pub(super) struct RenderCache {
    memory: VecDeque<(u64, Arc<Rendered>)>,
    bytes: usize,
}

impl RenderCache {
    pub fn get(&mut self, key: u64) -> Option<Arc<Rendered>> {
        let index = self.memory.iter().position(|(k, _)| *k == key)?;
        let entry = self.memory.remove(index)?;
        let hit = Arc::clone(&entry.1);
        self.memory.push_back(entry);
        Some(hit)
    }

    /// Remembers a finished render; `persist` also writes it to disk in the background.
    pub fn put(&mut self, key: u64, rendered: Rendered, persist: bool) {
        if let Some(index) = self.memory.iter().position(|(k, _)| *k == key) {
            let (_, old) = self.memory.remove(index).expect("index in range");
            self.bytes -= old.bytes();
        }
        let rendered = Arc::new(rendered);
        self.bytes += rendered.bytes();
        self.memory.push_back((key, Arc::clone(&rendered)));
        while self.bytes > MEMORY_BYTES && self.memory.len() > 1 {
            let (_, old) = self.memory.pop_front().expect("non-empty");
            self.bytes -= old.bytes();
        }
        if persist && let Some(path) = disk_path(key) {
            writer(path, rendered);
        }
    }
}

fn file_identity(path: &Path) -> Option<(u64, Option<u128>)> {
    let metadata = fs::metadata(path).ok()?;
    let modified = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map(|age| age.as_nanos());
    Some((metadata.len(), modified))
}

/// Disk location for `key`, or `None` when the cache folder is unavailable.
pub(super) fn disk_path(key: u64) -> Option<PathBuf> {
    let controller = super::controller::path().ok().as_deref().and_then(file_identity);
    let name = xxhash_rust::xxh3::xxh3_64(&serde_json::to_vec(&(key, RENDER_VERSION, controller)).ok()?);
    let folder = crate::platform::config_directory().ok()?.join("cache").join("instruments");
    Some(folder.join(format!("{name:016x}.bin")))
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Header {
    pitch: usize,
    members: Vec<usize>,
    frames: usize,
    samples: usize,
    controls: Vec<EffectiveNote>,
}

/// Queues `rendered` for the single background writer, so entries are written one at a time.
fn writer(path: PathBuf, rendered: Arc<Rendered>) {
    static QUEUE: OnceLock<Mutex<mpsc::Sender<(PathBuf, Arc<Rendered>)>>> = OnceLock::new();
    let queue = QUEUE.get_or_init(|| {
        let (sender, receiver) = mpsc::channel::<(PathBuf, Arc<Rendered>)>();
        let _ = std::thread::Builder::new()
            .name("instrument-cache-write".into())
            .spawn(move || {
                for (path, rendered) in receiver {
                    if write(&path, &rendered).is_ok() {
                        prune(path.parent().expect("cache file has a folder"));
                    }
                }
            });
        Mutex::new(sender)
    });
    if let Ok(sender) = queue.lock() {
        let _ = sender.send((path, rendered));
    }
}

fn floats(out: &mut impl Write, values: &[f32]) -> std::io::Result<()> {
    let mut buffer = [0u8; 64 * 1024];
    for block in values.chunks(buffer.len() / 4) {
        for (bytes, value) in buffer.chunks_exact_mut(4).zip(block) {
            bytes.copy_from_slice(&value.to_le_bytes());
        }
        out.write_all(&buffer[..block.len() * 4])?;
    }
    Ok(())
}

/// Streams the entry to disk without building a copy in memory.
fn write(path: &Path, rendered: &Rendered) -> Result<(), String> {
    let folder = path.parent().ok_or("Cache path has no folder")?;
    fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let samples = rendered.chunks.iter().map(|chunk| chunk.len()).sum();
    let header = serde_json::to_vec(&Header {
        pitch: rendered.pitch.len(),
        members: rendered.member_pitch.iter().map(Vec::len).collect(),
        frames: rendered.frames,
        samples,
        controls: rendered.controls.clone(),
    })
    .map_err(|e| e.to_string())?;
    let temporary = path.with_extension("tmp");
    let result = (|| -> std::io::Result<()> {
        let mut out = BufWriter::with_capacity(1 << 20, fs::File::create(&temporary)?);
        out.write_all(MAGIC)?;
        out.write_all(&(header.len() as u32).to_le_bytes())?;
        out.write_all(&header)?;
        floats(&mut out, &rendered.pitch)?;
        for member in &rendered.member_pitch {
            floats(&mut out, member)?;
        }
        for chunk in &rendered.chunks {
            floats(&mut out, chunk)?;
        }
        out.into_inner().map_err(|e| e.into_error())?.sync_all()
    })();
    match result {
        Ok(()) => fs::rename(&temporary, path).map_err(|e| e.to_string()),
        Err(error) => {
            let _ = fs::remove_file(&temporary);
            Err(error.to_string())
        }
    }
}

fn read_floats(input: &mut impl Read, count: usize) -> std::io::Result<Vec<f32>> {
    let mut values = Vec::with_capacity(count);
    let mut buffer = [0u8; 64 * 1024];
    while values.len() < count {
        let take = (count - values.len()).min(buffer.len() / 4);
        input.read_exact(&mut buffer[..take * 4])?;
        values.extend(buffer[..take * 4].chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().expect("four bytes"))));
    }
    Ok(values)
}

pub(super) fn load(path: &Path) -> Result<Rendered, String> {
    let damaged = || "Damaged instrument cache entry".to_owned();
    let file = fs::File::open(path).map_err(|e| e.to_string())?;
    let length = file.metadata().map_err(|e| e.to_string())?.len();
    let mut input = BufReader::with_capacity(1 << 20, file);
    let mut prefix = [0u8; 8];
    input.read_exact(&mut prefix).map_err(|_| damaged())?;
    if &prefix[..4] != MAGIC {
        return Err(damaged());
    }
    let header_length = u32::from_le_bytes(prefix[4..8].try_into().expect("four bytes")) as usize;
    let mut header = vec![0u8; header_length];
    input.read_exact(&mut header).map_err(|_| damaged())?;
    let header: Header = serde_json::from_slice(&header).map_err(|_| damaged())?;
    let expected = header.pitch + header.members.iter().sum::<usize>() + header.samples;
    if length != (8 + header_length + 4 * expected) as u64 {
        return Err(damaged());
    }
    let pitch = read_floats(&mut input, header.pitch).map_err(|_| damaged())?;
    let member_pitch = header.members.iter()
        .map(|n| read_floats(&mut input, *n))
        .collect::<std::io::Result<_>>()
        .map_err(|_| damaged())?;
    let samples = read_floats(&mut input, header.samples).map_err(|_| damaged())?;
    // Touch the entry so pruning keeps recently used renders.
    let _ = fs::File::options().write(true).open(path).and_then(|file| file.set_modified(SystemTime::now()));
    Ok(Rendered {
        pitch,
        member_pitch,
        controls: header.controls,
        frames: header.frames,
        chunks: vec![Arc::from(samples)],
    })
}

/// Deletes the least recently used entries beyond the disk budget.
fn prune(folder: &Path) {
    let Ok(entries) = fs::read_dir(folder) else { return };
    let mut files: Vec<_> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let metadata = entry.metadata().ok()?;
            metadata.is_file().then(|| (metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH), metadata.len(), entry.path()))
        })
        .collect();
    let mut total: u64 = files.iter().map(|(_, len, _)| len).sum();
    files.sort();
    for (_, len, path) in files {
        if total <= DISK_BYTES {
            break;
        }
        if fs::remove_file(&path).is_ok() {
            total -= len;
        }
    }
}
