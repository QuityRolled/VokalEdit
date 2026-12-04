use super::super::{LoadedTree, inspect};
use crate::synthesis::voice::{
    PreparedTree, Result, VoiceError, archive::Archive, format::FormatContext,
};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
    time::SystemTime,
};

#[derive(Clone)]
pub(super) struct Candidate {
    pub path: PathBuf,
    pub tree: Arc<PreparedTree>,
}
struct CachedFile {
    modified: Option<SystemTime>,
    bytes: u64,
    models: Vec<Candidate>,
}

pub(super) fn candidates(root: &Path) -> Result<Vec<Candidate>> {
    let paths = crate::synthesis::duration_models::model_files(root)?;
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, CachedFile>>> = OnceLock::new();
    let mut cache = CACHE
        .get_or_init(Default::default)
        .lock()
        .map_err(|_| VoiceError::new("Shared model cache is unavailable"))?;
    cache.retain(|path, _| paths.contains(path));
    let mut models = Vec::new();
    for path in paths {
        let metadata = fs::metadata(&path)?;
        let modified = metadata.modified().ok();
        if let Some(cached) = cache.get(&path)
            && cached.modified == modified
            && cached.bytes == metadata.len()
        {
            models.extend(cached.models.iter().cloned());
            continue;
        }
        let archive = Arc::new(Archive::load(&path, &FormatContext::dnni_v3())?);
        let (file, trees) = inspect::file(&path, &archive)?;
        let mut prepared = Vec::new();
        for (summary, source) in file.graphs.iter().zip(&trees) {
            if summary.role != "duration" {
                continue;
            }
            let tree = match source {
                LoadedTree::Indexed(graph) => {
                    let node = graph.root();
                    let index = archive
                        .index(node.resource)
                        .ok_or_else(|| VoiceError::new("Shared model root is absent"))?;
                    let prefix = archive.prefix(index, 16)?;
                    let legacy = &prefix[..]
                        == &crate::synthesis::stages::compatible_duration::ROOT_TYPE_ID[..];
                    PreparedTree::prepare_execution(Arc::clone(&archive), graph, legacy)?
                }
                LoadedTree::Embedded { resource_index } => {
                    PreparedTree::prepare_embedded_execution(
                        &archive.read(*resource_index, None)?,
                        true,
                    )?
                }
            };
            prepared.push(Candidate {
                path: path.clone(),
                tree: Arc::new(tree),
            });
        }
        models.extend(prepared.iter().cloned());
        cache.insert(
            path,
            CachedFile {
                modified,
                bytes: metadata.len(),
                models: prepared,
            },
        );
    }
    Ok(models)
}
