use bytes::Bytes;
use std::{
    collections::{HashMap, VecDeque},
    sync::Arc,
};
use tokio::sync::Mutex;

use crate::{
    error::AppError,
    mpd::{Mpd, FALLBACK_COVER},
};

type Key = (String, String);

/// Memory budget for cached (already resized) covers. A resized cover is typically
/// 10-40 KB, so this holds well over a thousand albums.
const DEFAULT_MAX_BYTES: usize = 32 * 1024 * 1024;

/// In-memory LRU cache of album covers, bounded by total size rather than entry count.
pub struct AlbumArtCache {
    cache: HashMap<Key, Bytes>,
    /// Keys from least to most recently used.
    order: VecDeque<Key>,
    bytes: usize,
    max_bytes: usize,
}

/// Memory an entry really occupies. The placeholder cover is a static slice shared by
/// every album without art, so it costs nothing per entry.
fn cost(value: &Bytes) -> usize {
    if value.as_ptr() == FALLBACK_COVER.as_ptr() {
        0
    } else {
        value.len()
    }
}

impl AlbumArtCache {
    pub fn new() -> Self {
        Self::with_max_bytes(DEFAULT_MAX_BYTES)
    }

    pub fn with_max_bytes(max_bytes: usize) -> Self {
        Self {
            cache: HashMap::new(),
            order: VecDeque::new(),
            bytes: 0,
            max_bytes,
        }
    }

    fn touch(&mut self, key: &Key) {
        if let Some(pos) = self.order.iter().position(|k| k == key) {
            if let Some(k) = self.order.remove(pos) {
                self.order.push_back(k);
            }
        }
    }

    pub fn get(&mut self, key: &Key) -> Option<Bytes> {
        let value = self.cache.get(key).cloned()?;
        self.touch(key);
        Some(value)
    }

    pub fn set(&mut self, key: Key, value: Bytes) {
        self.bytes += cost(&value);
        match self.cache.insert(key.clone(), value) {
            Some(old) => {
                self.bytes -= cost(&old);
                self.touch(&key);
            }
            None => {
                tracing::debug!(target: "album_art", "caching new value {}-{}", key.0, key.1);
                self.order.push_back(key);
            }
        }

        // Evict least recently used entries, but always keep the newest one.
        while self.bytes > self.max_bytes && self.order.len() > 1 {
            let Some(old_key) = self.order.pop_front() else {
                break;
            };
            if let Some(old) = self.cache.remove(&old_key) {
                tracing::debug!(target: "album_art", "removing cached value {}-{}", old_key.0, old_key.1);
                self.bytes -= cost(&old);
            }
        }
    }
}

pub async fn get_set(
    key: Key,
    album_art_cache: Arc<Mutex<AlbumArtCache>>,
    mpd: &Mpd,
) -> Result<Bytes, AppError> {
    {
        let mut cache = album_art_cache.lock().await;
        if let Some(cached) = cache.get(&key) {
            tracing::debug!(target: "album_art", "returning cached value for {}-{}", key.0, key.1);
            return Ok(cached);
        }
    }

    let art = mpd.album_art(&key.0, &key.1).await?;

    {
        let mut cache = album_art_cache.lock().await;
        cache.set(key, art.clone());
    }

    Ok(art)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(name: &str) -> Key {
        ("artist".to_string(), name.to_string())
    }

    fn blob(len: usize) -> Bytes {
        Bytes::from(vec![0u8; len])
    }

    #[test]
    fn evicts_least_recently_used_when_over_budget() {
        let mut cache = AlbumArtCache::with_max_bytes(30);
        cache.set(key("a"), blob(10));
        cache.set(key("b"), blob(10));
        cache.set(key("c"), blob(10));
        // "a" becomes the most recently used, so "b" is the eviction candidate.
        assert!(cache.get(&key("a")).is_some());
        cache.set(key("d"), blob(10));

        assert!(cache.get(&key("b")).is_none());
        assert!(cache.get(&key("a")).is_some());
        assert!(cache.get(&key("c")).is_some());
        assert!(cache.get(&key("d")).is_some());
        assert_eq!(cache.bytes, 30);
    }

    #[test]
    fn replacing_an_entry_updates_its_size() {
        let mut cache = AlbumArtCache::with_max_bytes(100);
        cache.set(key("a"), blob(40));
        cache.set(key("a"), blob(10));
        assert_eq!(cache.bytes, 10);
        assert_eq!(cache.order.len(), 1);
    }

    #[test]
    fn keeps_newest_entry_even_if_larger_than_budget() {
        let mut cache = AlbumArtCache::with_max_bytes(10);
        cache.set(key("a"), blob(5));
        cache.set(key("big"), blob(50));
        assert!(cache.get(&key("a")).is_none());
        assert!(cache.get(&key("big")).is_some());
        assert_eq!(cache.bytes, 50);
    }

    #[test]
    fn placeholder_costs_nothing() {
        let mut cache = AlbumArtCache::with_max_bytes(10);
        for i in 0..100 {
            cache.set(key(&i.to_string()), Bytes::from_static(FALLBACK_COVER));
        }
        assert_eq!(cache.bytes, 0);
        assert_eq!(cache.cache.len(), 100);
    }
}
