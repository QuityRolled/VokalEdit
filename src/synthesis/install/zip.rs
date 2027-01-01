//! ZIP reader for voice packages: stored and deflated entries, read from the
//! central directory (packages write sizes in trailing data descriptors).

use flate2::{Crc, read::DeflateDecoder};
use std::{
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

const END_SIGNATURE: u32 = 0x0605_4b50;
const ZIP64_EOCD_SIGNATURE: u32 = 0x0606_4b50;
const ZIP64_LOCATOR_SIGNATURE: u32 = 0x0706_4b50;
const CENTRAL_SIGNATURE: u32 = 0x0201_4b50;
const LOCAL_SIGNATURE: u32 = 0x0403_4b50;

pub(crate) struct Entry {
    pub name: String,
    method: u16,
    crc: u32,
    compressed: u64,
    pub size: u64,
    local_offset: u64,
}

pub(crate) struct Archive {
    path: PathBuf,
    file: File,
    pub entries: Vec<Entry>,
}

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}
fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

fn read_at(file: &mut File, position: u64, length: usize) -> Option<Vec<u8>> {
    let mut bytes = vec![0; length];
    file.seek(SeekFrom::Start(position)).ok()?;
    file.read_exact(&mut bytes).ok()?;
    Some(bytes)
}

fn add_candidate(candidates: &mut Vec<(u64, u64)>, position: u64, prefix: u64, length: u64) {
    if position < length && !candidates.contains(&(position, prefix)) {
        candidates.push((position, prefix));
    }
}

/// Decode a ZIP entry name. Entries with the UTF-8 flag set use UTF-8;
/// entries without it fall back to Shift-JIS (CP932), which classic UTAU
/// archives use for Japanese folder and sample names.
fn decode_entry_name(bytes: &[u8], flags: u16) -> String {
    let text = if flags & 0x800 != 0 {
        String::from_utf8_lossy(bytes).into_owned()
    } else if let Ok(text) = std::str::from_utf8(bytes) {
        text.to_owned()
    } else {
        let (decoded, _, _) = encoding_rs::SHIFT_JIS.decode(bytes);
        decoded.into_owned()
    };
    text.replace('\\', "/")
}

fn parse_directory(directory: &[u8], count: usize, prefix: u64, path: &Path) -> Result<Vec<Entry>, String> {
    let invalid = || format!("{} is not a valid package archive", path.display());
    let mut entries = Vec::with_capacity(count);
    let mut at = 0;
    for _ in 0..count {
        if at + 46 > directory.len() || u32_at(directory, at) != CENTRAL_SIGNATURE {
            return Err(invalid());
        }
        let flags = u16_at(directory, at + 8);
        let compressed = u32_at(directory, at + 20);
        let size = u32_at(directory, at + 24);
        let offset = u32_at(directory, at + 42);
        if compressed == u32::MAX || size == u32::MAX || offset == u32::MAX {
            return Err(format!("{} uses ZIP64, which is not supported", path.display()));
        }
        let name_length = usize::from(u16_at(directory, at + 28));
        let extra_length = usize::from(u16_at(directory, at + 30));
        let comment_length = usize::from(u16_at(directory, at + 32));
        let name = directory
            .get(at + 46..at + 46 + name_length)
            .ok_or_else(invalid)?;
        if flags & 1 != 0 {
            return Err(format!("{} contains encrypted entries", path.display()));
        }
        entries.push(Entry {
            name: decode_entry_name(name, flags),
            method: u16_at(directory, at + 10),
            crc: u32_at(directory, at + 16),
            compressed: compressed.into(),
            size: size.into(),
            local_offset: prefix + u64::from(offset),
        });
        at += 46 + name_length + extra_length + comment_length;
    }
    Ok(entries)
}

impl Archive {
    pub(crate) fn open(path: &Path) -> Result<Self, String> {
        let invalid = || format!("{} is not a valid package archive", path.display());
        let mut file = File::open(path).map_err(|e| format!("Cannot open {}: {e}", path.display()))?;
        let length = file.metadata().map_err(|e| e.to_string())?.len();
        if length < 22 {
            return Err(invalid());
        }
        let tail_length = length.min(22 + 65_535);
        let mut tail = vec![0; tail_length as usize];
        file.seek(SeekFrom::Start(length - tail_length)).map_err(|e| e.to_string())?;
        file.read_exact(&mut tail).map_err(|e| e.to_string())?;
        let end = (0..tail.len().saturating_sub(21))
            .rev()
            .find(|&at| u32_at(&tail, at) == END_SIGNATURE)
            .ok_or_else(invalid)?;
        let count = u16_at(&tail, end + 10);
        let directory_size = u32_at(&tail, end + 12);
        let directory_offset = u32_at(&tail, end + 16);
        if count == u16::MAX || directory_size == u32::MAX || directory_offset == u32::MAX {
            return Err(format!("{} uses ZIP64, which is not supported", path.display()));
        }
        let end_offset = length - tail_length + end as u64;
        let mut candidates: Vec<(u64, u64)> = Vec::new();
        // Some writers add a ZIP64 EOCD record and locator before a regular EOCD even when all
        // EOCD fields are 32-bit (SynthV Flat packages do this). The central directory ends
        // before that ZIP64 block, not at the EOCD.
        if end >= 20 && u32_at(&tail, end - 20) == ZIP64_LOCATOR_SIGNATURE {
            if let Some(zip64) = (0..end - 20)
                .rev()
                .find(|&at| u32_at(&tail, at) == ZIP64_EOCD_SIGNATURE)
            {
                let after_zip64 = length - tail_length + zip64 as u64;
                if let Some(position) = after_zip64.checked_sub(u64::from(directory_size)) {
                    add_candidate(&mut candidates, position, position.saturating_sub(u64::from(directory_offset)), length);
                }
            }
        }
        // SVPK prepends an envelope to a regular ZIP; its ZIP offsets omit that prefix.
        if let Some(position) = end_offset.checked_sub(u64::from(directory_size)) {
            if let Some(prefix) = position.checked_sub(u64::from(directory_offset)) {
                add_candidate(&mut candidates, position, prefix, length);
            }
        }
        // Always try a ZIP without an envelope as a fallback.
        add_candidate(&mut candidates, u64::from(directory_offset), 0, length);
        // Last resort: scan back from the EOCD for the central directory signature.
        let window_start = end_offset
            .saturating_sub(u64::from(directory_size).saturating_add(65_535).max(65_535));
        if let Some(window) = read_at(&mut file, window_start, (end_offset - window_start) as usize) {
            let mut at = window.len().saturating_sub(4);
            loop {
                if u32_at(&window, at) == CENTRAL_SIGNATURE {
                    let position = window_start + at as u64;
                    if position.saturating_add(u64::from(directory_size)) <= end_offset {
                        add_candidate(&mut candidates, position, position.saturating_sub(u64::from(directory_offset)), length);
                    }
                }
                if at == 0 {
                    break;
                }
                at -= 1;
            }
        }
        if count == 0 {
            return Ok(Self { path: path.to_owned(), file, entries: Vec::new() });
        }
        if u64::from(directory_size) > length {
            return Err(invalid());
        }
        let mut last_error = invalid();
        for (position, prefix) in candidates {
            let Some(directory) = read_at(&mut file, position, directory_size as usize) else {
                continue;
            };
            if directory.len() < 46 || u32_at(&directory, 0) != CENTRAL_SIGNATURE {
                continue;
            }
            match parse_directory(&directory, usize::from(count), prefix, path) {
                Ok(entries) => return Ok(Self { path: path.to_owned(), file, entries }),
                Err(error) => last_error = error,
            }
        }
        Err(last_error)
    }

    pub(crate) fn total_size(&self) -> u64 {
        self.entries.iter().map(|entry| entry.size).sum()
    }

    pub(crate) fn read(&mut self, name: &str) -> Result<Vec<u8>, String> {
        let index = self
            .entries
            .iter()
            .position(|entry| entry.name == name)
            .ok_or_else(|| format!("Package has no {name}"))?;
        let mut bytes = Vec::new();
        self.copy(index, &mut bytes)?;
        Ok(bytes)
    }

    /// Writes every file entry under `destination`, rejecting paths that would escape it.
    pub(crate) fn extract_all(&mut self, destination: &Path) -> Result<(), String> {
        self.extract(destination, None, &mut |_, _| {})
    }

    /// Writes selected entries under `destination`. Each selection pairs an
    /// entry index with the relative name to write. Returns `Ok(false)` when
    /// `cancel` was set. Extraction stops with an error when the written bytes
    /// would exceed `max_bytes`.
    pub(crate) fn extract_selected(
        &mut self,
        destination: &Path,
        selection: &[(usize, String)],
        max_bytes: u64,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(u64, u64),
    ) -> Result<bool, String> {
        let total: u64 = selection
            .iter()
            .filter_map(|(index, _)| self.entries.get(*index).map(|entry| entry.size))
            .sum();
        if total > max_bytes {
            return Err(format!(
                "ZIP contents are too large: {total} bytes (limit {max_bytes} bytes)"
            ));
        }
        let mut done = 0u64;
        for (index, relative) in selection {
            if cancel.load(Ordering::Acquire) {
                return Ok(false);
            }
            let Some((name, method, compressed, crc, size, local_offset)) = self
                .entries
                .get(*index)
                .map(|entry| {
                    (
                        entry.name.clone(),
                        entry.method,
                        entry.compressed,
                        entry.crc,
                        entry.size,
                        entry.local_offset,
                    )
                })
            else {
                return Err(format!("ZIP entry index {index} is missing"));
            };
            let target = destination.join(safe_relative(relative)?);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("Cannot create {}: {e}", parent.display()))?;
            }
            let mut output = File::create(&target)
                .map_err(|e| format!("Cannot write {}: {e}", target.display()))?;
            let broken = || {
                format!("Checksum mismatch or damaged data for package entry '{name}' in {}", self.path.display())
            };
            let mut header = [0; 30];
            self.file
                .seek(SeekFrom::Start(local_offset))
                .map_err(|e| e.to_string())?;
            self.file.read_exact(&mut header).map_err(|_| broken())?;
            if u32_at(&header, 0) != LOCAL_SIGNATURE {
                return Err(broken());
            }
            let skip = u64::from(u16_at(&header, 26)) + u64::from(u16_at(&header, 28));
            self.file
                .seek(SeekFrom::Current(skip as i64))
                .map_err(|e| e.to_string())?;
            let path = self.path.clone();
            let broken = || {
                format!("Checksum mismatch or damaged data for package entry '{name}' in {}", path.display())
            };
            let data = (&mut self.file).take(compressed);
            let mut reader: Box<dyn Read + '_> = match method {
                0 => Box::new(data),
                8 => Box::new(DeflateDecoder::new(data)),
                other => {
                    return Err(format!("ZIP entry {name} uses unsupported compression {other}"));
                }
            };
            let mut checksum = Crc::new();
            let mut buffer = [0u8; 64 * 1024];
            let mut written = 0u64;
            loop {
                if cancel.load(Ordering::Acquire) {
                    return Ok(false);
                }
                let read = reader
                    .read(&mut buffer)
                    .map_err(|e| format!("Cannot unpack {name}: {e}"))?;
                if read == 0 {
                    break;
                }
                if written + read as u64 > size {
                    return Err(broken());
                }
                done += read as u64;
                if done > max_bytes {
                    return Err(format!("ZIP contents are too large: limit {max_bytes} bytes"));
                }
                checksum.update(&buffer[..read]);
                output
                    .write_all(&buffer[..read])
                    .map_err(|e| format!("Cannot write {}: {e}", target.display()))?;
                written += read as u64;
                progress(done, total.max(done));
            }
            output.flush().map_err(|e| e.to_string())?;
            if written != size || checksum.sum() != crc {
                return Err(broken());
            }
        }
        Ok(true)
    }

    /// Extracts file entries under `destination`, optionally stripping a `prefix`.
    /// `progress` receives bytes written and total bytes expected.
    pub(crate) fn extract(
        &mut self,
        destination: &Path,
        prefix: Option<&str>,
        progress: &mut dyn FnMut(u64, u64),
    ) -> Result<(), String> {
        let total = self.total_size();
        let mut done = 0u64;
        for index in 0..self.entries.len() {
            let name = &self.entries[index].name;
            if name.ends_with('/') {
                continue;
            }
            let relative = match prefix {
                Some(prefix) => {
                    let Some(rest) = name.strip_prefix(prefix) else {
                        continue;
                    };
                    rest.to_owned()
                }
                None => name.clone(),
            };
            if relative.is_empty() {
                continue;
            }
            let target = destination.join(safe_relative(&relative)?);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|e| format!("Cannot create {}: {e}", parent.display()))?;
            }
            let mut output = File::create(&target).map_err(|e| format!("Cannot write {}: {e}", target.display()))?;
            let written = self.copy_count(index, &mut output)?;
            output.flush().map_err(|e| e.to_string())?;
            done += written;
            progress(done, total.max(done));
        }
        Ok(())
    }

    fn copy(&mut self, index: usize, output: &mut impl Write) -> Result<(), String> {
        self.copy_count(index, output).map(|_| ())
    }

    fn copy_count(&mut self, index: usize, output: &mut impl Write) -> Result<u64, String> {
        let entry = &self.entries[index];
        let broken = || format!(
            "Checksum mismatch or damaged data for package entry '{}' in {}",
            entry.name,
            self.path.display()
        );
        let mut header = [0; 30];
        self.file.seek(SeekFrom::Start(entry.local_offset)).map_err(|e| e.to_string())?;
        self.file.read_exact(&mut header).map_err(|_| broken())?;
        if u32_at(&header, 0) != LOCAL_SIGNATURE {
            return Err(broken());
        }
        let skip = u64::from(u16_at(&header, 26)) + u64::from(u16_at(&header, 28));
        self.file.seek(SeekFrom::Current(skip as i64)).map_err(|e| e.to_string())?;
        let data = (&mut self.file).take(entry.compressed);
        let mut checked = Checked { inner: output, crc: Crc::new() };
        let written = match entry.method {
            0 => io::copy(&mut { data }, &mut checked),
            8 => io::copy(&mut DeflateDecoder::new(data), &mut checked),
            method => return Err(format!("Package entry {} uses unsupported compression {method}", entry.name)),
        }
        .map_err(|e| format!("Cannot unpack {}: {e}", entry.name))?;
        if written != entry.size || checked.crc.sum() != entry.crc {
            return Err(format!(
                "Checksum mismatch for package entry '{}' in {}: expected CRC {:08x}, got {:08x} ({} bytes expected, {} written)",
                entry.name,
                self.path.display(),
                entry.crc,
                checked.crc.sum(),
                entry.size,
                written
            ));
        }
        Ok(written)
    }
}

struct Checked<'a, W: Write> {
    inner: &'a mut W,
    crc: Crc,
}

impl<W: Write> Write for Checked<'_, W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let written = self.inner.write(buf)?;
        self.crc.update(&buf[..written]);
        Ok(written)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

fn safe_relative(name: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(name.replace('\\', "/"));
    let mut clean = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => clean.push(part),
            _ => return Err(format!("Package entry {name} has an unsafe path")),
        }
    }
    if clean.as_os_str().is_empty() {
        return Err(format!("Package entry {name} has an empty path"));
    }
    Ok(clean)
}
