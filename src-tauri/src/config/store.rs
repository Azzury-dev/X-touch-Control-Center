//! Configuration persistence (JSON in Tauri's app data directory).

use std::fs;
use std::path::PathBuf;

use parking_lot::RwLock;

use super::model::AppConfig;
use super::presets;

/// Configuration shared between the Tauri commands and the engine.
/// Every change is applied to a copy, saved, then published: if writing fails, the
/// in-memory configuration is left untouched.
pub struct ConfigStore {
    path: PathBuf,
    config: RwLock<AppConfig>,
}

impl ConfigStore {
    /// Loads `path`, or the default configuration when the file is missing.
    /// An unreadable file is set aside (`.bak`) rather than silently overwritten.
    pub fn load(path: PathBuf) -> Self {
        let config = match fs::read_to_string(&path) {
            Ok(text) => match serde_json::from_str::<AppConfig>(&text) {
                Ok(mut config) => {
                    config.normalize();
                    config
                }
                Err(e) => {
                    log::error!("unreadable configuration ({e}), backed up as .bak and replaced with the defaults");
                    let _ = fs::copy(&path, path.with_extension("json.bak"));
                    presets::default_config()
                }
            },
            Err(_) => presets::default_config(),
        };
        let store = ConfigStore { path, config: RwLock::new(config) };
        if let Err(e) = store.save(&store.get()) {
            log::error!("{e}");
        }
        store
    }

    pub fn get(&self) -> AppConfig {
        self.config.read().clone()
    }

    pub fn path(&self) -> &PathBuf {
        &self.path
    }

    /// Applies `change` to a copy, normalizes, saves, then publishes it.
    pub fn update<R>(&self, change: impl FnOnce(&mut AppConfig) -> Result<R, String>) -> Result<AppConfig, String> {
        let mut guard = self.config.write();
        let mut next = guard.clone();
        change(&mut next)?;
        next.normalize();
        self.save(&next)?;
        *guard = next.clone();
        Ok(next)
    }

    /// Atomic write: temporary file, then rename.
    fn save(&self, config: &AppConfig) -> Result<(), String> {
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        }
        let json = serde_json::to_string_pretty(config).map_err(|e| e.to_string())?;
        let tmp = self.path.with_extension("json.tmp");
        fs::write(&tmp, json).map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
        fs::rename(&tmp, &self.path).map_err(|e| format!("cannot write {}: {e}", self.path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("xtouch-cc-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir.join("config.json")
    }

    #[test]
    fn creates_default_then_persists_updates() {
        let path = temp_path("persist");
        let store = ConfigStore::load(path.clone());
        assert!(path.exists());

        store
            .update(|c| {
                c.profiles[0].name = "Renamed".into();
                Ok(())
            })
            .unwrap();
        let reloaded = ConfigStore::load(path.clone());
        assert_eq!(reloaded.get().profiles[0].name, "Renamed");
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn failed_update_leaves_config_untouched() {
        let path = temp_path("failed");
        let store = ConfigStore::load(path.clone());
        let before = store.get();
        let result = store.update(|c| {
            c.profiles[0].name = "never".into();
            Err::<(), _>("rejected".to_string())
        });
        assert!(result.is_err());
        assert_eq!(store.get(), before);
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn broken_file_is_backed_up() {
        let path = temp_path("broken");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "{ not json").unwrap();
        let store = ConfigStore::load(path.clone());
        assert_eq!(store.get(), presets::default_config());
        assert!(path.with_extension("json.bak").exists());
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }
}
