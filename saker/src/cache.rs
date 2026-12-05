use std::collections::HashMap;
use std::env;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::model::unix_timestamp_secs;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CacheLookup<T> {
    Fresh(T),
    Stale(T),
    Miss,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Record<T> {
    key: String,
    stored_at_unix_secs: u64,
    value: T,
}

#[derive(Debug, Clone)]
pub struct DurableCache<T> {
    entries: Arc<Mutex<HashMap<String, Record<T>>>>,
    dir: Option<PathBuf>,
    fresh_ttl: Duration,
    stale_ttl: Duration,
}

impl<T: Serialize + DeserializeOwned + Clone> DurableCache<T> {
    #[cfg(test)]
    #[must_use]
    pub fn new_in_memory(fresh_ttl: Duration, stale_ttl: Duration) -> Self {
        Self::new_with_dir(None, fresh_ttl, stale_ttl)
    }

    #[must_use]
    pub fn from_env(namespace: &str, fresh_ttl: Duration, stale_ttl: Duration) -> Self {
        let base = env::var_os("SAKER_CACHE_DIR")
            .filter(|path| !path.to_string_lossy().trim().is_empty())
            .map_or_else(|| PathBuf::from(".saker-cache"), PathBuf::from);
        Self::new_with_dir(Some(base.join(namespace)), fresh_ttl, stale_ttl)
    }

    #[must_use]
    pub fn new_with_dir(dir: Option<PathBuf>, fresh_ttl: Duration, stale_ttl: Duration) -> Self {
        let dir = dir.filter(|path| match fs::create_dir_all(path) {
            Ok(()) => true,
            Err(error) => {
                tracing::warn!(?path, %error, "Using memory-only cache");
                false
            }
        });
        Self {
            entries: Arc::default(),
            dir,
            fresh_ttl,
            stale_ttl: stale_ttl.max(fresh_ttl),
        }
    }

    fn entries(&self) -> MutexGuard<'_, HashMap<String, Record<T>>> {
        self.entries.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn lookup(&self, record: &Record<T>, now: u64) -> CacheLookup<T> {
        let age = now.saturating_sub(record.stored_at_unix_secs);
        if age <= self.fresh_ttl.as_secs() {
            CacheLookup::Fresh(record.value.clone())
        } else if age <= self.stale_ttl.as_secs() {
            CacheLookup::Stale(record.value.clone())
        } else {
            CacheLookup::Miss
        }
    }

    #[must_use]
    pub fn get(&self, key: &str) -> CacheLookup<T> {
        let mut entries = self.entries();
        if let Some(record) = entries.get(key) {
            let hit = self.lookup(record, unix_timestamp_secs());
            if !matches!(hit, CacheLookup::Miss) {
                return hit;
            }
            entries.remove(key);
        }

        let Some(dir) = &self.dir else {
            return CacheLookup::Miss;
        };
        // Serialize expiry and replacement across independent cache instances.
        let directory_lock = lock_directory(dir);
        let path = dir.join(format!("{:016x}.json", fnv1a(key)));
        let Some(record) = fs::read(&path)
            .ok()
            .and_then(|data| serde_json::from_slice::<Record<T>>(&data).ok())
            .filter(|record| record.key == key)
        else {
            return CacheLookup::Miss;
        };
        let hit = self.lookup(&record, unix_timestamp_secs());
        if matches!(hit, CacheLookup::Miss) {
            if directory_lock.is_ok() {
                let _ = fs::remove_file(path);
            }
        } else {
            entries.insert(key.to_owned(), record);
        }
        hit
    }

    pub fn insert(&self, key: &str, value: T) {
        let mut entries = self.entries();
        let now = unix_timestamp_secs();
        entries.retain(|_, record| {
            now.saturating_sub(record.stored_at_unix_secs) <= self.stale_ttl.as_secs()
        });
        let record = Record {
            key: key.to_owned(),
            stored_at_unix_secs: now,
            value,
        };
        if let Some(dir) = &self.dir
            && let Err(error) = write_record(dir, &record)
        {
            tracing::warn!(?dir, %error, "Could not persist cache entry");
        }
        entries.insert(key.to_owned(), record);
    }
}

fn fnv1a(key: &str) -> u64 {
    key.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

fn lock_directory(dir: &Path) -> io::Result<File> {
    let file = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(dir.join(".lock"))?;
    file.lock()?;
    Ok(file)
}

fn write_record<T: Serialize>(dir: &Path, record: &Record<T>) -> io::Result<()> {
    let hash = fnv1a(&record.key);
    let data = serde_json::to_vec(record)?;
    let _lock = lock_directory(dir)?;
    let temp = dir.join(format!("{hash:016x}.tmp.{}", std::process::id()));
    let result = fs::write(&temp, data)
        .and_then(|()| fs::rename(&temp, dir.join(format!("{hash:016x}.json"))));
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRESH: Duration = Duration::from_mins(1);
    const STALE: Duration = Duration::from_mins(2);

    #[test]
    fn fresh_value_is_shared_by_clones() {
        let cache = DurableCache::new_in_memory(FRESH, STALE);
        cache.insert("key", 7);
        assert_eq!(cache.clone().get("key"), CacheLookup::Fresh(7));
    }

    #[test]
    fn backdated_entry_is_stale() {
        let cache = DurableCache::new_in_memory(FRESH, STALE);
        cache.insert("key", 7);
        cache.entries().get_mut("key").unwrap().stored_at_unix_secs -= 90;
        assert_eq!(cache.get("key"), CacheLookup::Stale(7));
    }

    #[test]
    fn expired_entry_is_evicted() {
        let cache = DurableCache::new_in_memory(FRESH, STALE);
        cache.insert("key", 7);
        cache.entries().get_mut("key").unwrap().stored_at_unix_secs -= 180;
        assert_eq!(cache.get("key"), CacheLookup::Miss);
        assert!(cache.entries().is_empty());
    }

    fn temp_dir(test: &str) -> PathBuf {
        env::temp_dir().join(format!("saker-cache-{test}-{}", std::process::id()))
    }

    #[test]
    fn persistent_hit_populates_memory() {
        let dir = temp_dir("persistent");
        let open = || DurableCache::new_with_dir(Some(dir.clone()), FRESH, STALE);
        open().insert("key", 7);
        let reader = open();
        assert_eq!(reader.get("key"), CacheLookup::Fresh(7));
        fs::remove_dir_all(dir).unwrap();
        assert_eq!(reader.get("key"), CacheLookup::Fresh(7));
    }

    #[test]
    fn disk_records_become_stale_then_expire() {
        let dir = temp_dir("expiry");
        let cache = DurableCache::<u32>::new_with_dir(Some(dir.clone()), FRESH, STALE);
        let now = unix_timestamp_secs();
        let mut record = Record {
            key: "key".into(),
            stored_at_unix_secs: now - 90,
            value: 7,
        };
        write_record(&dir, &record).unwrap();
        assert_eq!(cache.get("key"), CacheLookup::Stale(7));

        record.stored_at_unix_secs = now - 180;
        write_record(&dir, &record).unwrap();
        let reader = DurableCache::<u32>::new_with_dir(Some(dir.clone()), FRESH, STALE);
        assert_eq!(reader.get("key"), CacheLookup::Miss);
        assert!(!dir.join(format!("{:016x}.json", fnv1a("key"))).exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn corrupt_or_mismatched_record_is_a_miss() {
        let dir = temp_dir("corrupt");
        let cache = DurableCache::<u32>::new_with_dir(Some(dir.clone()), FRESH, STALE);
        let path = dir.join(format!("{:016x}.json", fnv1a("key")));
        fs::write(&path, b"{").unwrap();
        assert_eq!(cache.get("key"), CacheLookup::Miss);
        let other = Record {
            key: "other".to_owned(),
            stored_at_unix_secs: unix_timestamp_secs(),
            value: 9,
        };
        fs::write(&path, serde_json::to_vec(&other).unwrap()).unwrap();
        assert_eq!(cache.get("key"), CacheLookup::Miss);
        assert!(path.exists());
        fs::remove_dir_all(dir).unwrap();
    }
}
