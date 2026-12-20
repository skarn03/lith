use crate::{engine, raw};
use image::DynamicImage;
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex},
    time::SystemTime,
};

#[derive(Clone, PartialEq)]
pub struct SourceKey {
    path: PathBuf,
    revision: (u64, Option<SystemTime>),
    raw: raw::Settings,
}

impl SourceKey {
    pub fn read(path: &Path, settings: raw::Settings) -> engine::anyhow_result::Result<Self> {
        let metadata = path.metadata()?;
        Ok(Self {
            path: path.into(),
            revision: (metadata.len(), metadata.modified().ok()),
            raw: settings,
        })
    }
}

#[derive(Clone, PartialEq)]
struct Key {
    source: SourceKey,
    edge: u32,
}

struct Entry {
    key: Key,
    image: Arc<DynamicImage>,
    bytes: usize,
}

#[derive(Default)]
struct State {
    entries: VecDeque<Entry>,
    loading: Vec<Key>,
    bytes: usize,
}

#[derive(Default)]
pub struct SourceCache {
    state: Mutex<State>,
    ready: Condvar,
}

impl SourceCache {
    const MAX_BYTES: usize = 384 * 1024 * 1024;
    const MAX_ENTRIES: usize = 32;

    pub fn existing_decode(
        &self,
        path: &Path,
        settings: raw::Settings,
    ) -> Option<Arc<DynamicImage>> {
        let source = SourceKey::read(path, settings).ok()?;
        self.state
            .lock()
            .unwrap()
            .entries
            .iter()
            .find(|entry| entry.key.edge == 0 && entry.key.source == source)
            .map(|entry| entry.image.clone())
    }

    /// Edge zero requests the full, unedited decode used for export.
    pub fn get(
        &self,
        source: &SourceKey,
        edge: u32,
    ) -> engine::anyhow_result::Result<Arc<DynamicImage>> {
        let key = Key {
            source: source.clone(),
            edge,
        };
        let mut state = self.state.lock().unwrap();
        loop {
            if let Some(index) = state.entries.iter().position(|entry| entry.key == key) {
                let entry = state.entries.remove(index).unwrap();
                let image = entry.image.clone();
                state.entries.push_back(entry);
                return Ok(image);
            }
            if !state.loading.contains(&key) {
                state.loading.push(key.clone());
                break;
            }
            state = self.ready.wait(state).unwrap();
        }
        drop(state);

        let result = if edge == 0 {
            engine::develop_with_settings(&source.path, source.raw, false).map(Arc::new)
        } else {
            self.get(source, 0).map(|image| {
                if image.width().max(image.height()) <= edge {
                    image
                } else {
                    Arc::new(image.resize(edge, edge, image::imageops::FilterType::Triangle))
                }
            })
        };
        let mut state = self.state.lock().unwrap();
        state.loading.retain(|pending| *pending != key);
        if let Ok(image) = &result {
            // A small source can serve every preview tier through its full-decode entry.
            let already_stored = state
                .entries
                .iter()
                .any(|entry| Arc::ptr_eq(&entry.image, image));
            let bytes = image.as_bytes().len();
            if !already_stored && bytes <= Self::MAX_BYTES {
                while state.bytes + bytes > Self::MAX_BYTES
                    || state.entries.len() >= Self::MAX_ENTRIES
                {
                    let removed = state.entries.pop_front().unwrap();
                    state.bytes -= removed.bytes;
                }
                state.bytes += bytes;
                state.entries.push_back(Entry {
                    key,
                    image: image.clone(),
                    bytes,
                });
            }
        }
        self.ready.notify_all();
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_and_export_reuse_the_same_source_and_refresh_after_replacement() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("source.png");
        let image = image::RgbImage::from_pixel(32, 16, image::Rgb([20, 40, 80]));
        image.save(&path).unwrap();
        let cache = SourceCache::default();
        let key = SourceKey::read(&path, raw::Settings::default()).unwrap();
        let preview = cache.get(&key, 16).unwrap();
        let source = cache.get(&key, 0).unwrap();
        assert_eq!((preview.width(), preview.height()), (16, 8));
        assert!(Arc::ptr_eq(&preview, &cache.get(&key, 16).unwrap()));
        assert!(Arc::ptr_eq(&source, &cache.get(&key, 0).unwrap()));
        image::RgbImage::new(48, 16).save(&path).unwrap();
        let replaced = SourceKey::read(&path, raw::Settings::default()).unwrap();
        assert_eq!(cache.get(&replaced, 0).unwrap().width(), 48);
    }
}
