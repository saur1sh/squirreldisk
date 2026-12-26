use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub fn home_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("USERPROFILE").map(PathBuf::from)
    }
    #[cfg(not(windows))]
    {
        std::env::var_os("HOME").map(PathBuf::from)
    }
}

fn config_dir() -> Option<PathBuf> {
    home_dir().map(|h| h.join("Library/Application Support/SquirrelDisk Offline"))
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Settings {
    pub theme: String,
    /// "auto" (follow the system) or a language code.
    pub language: String,
    pub sound: bool,
    pub volume: f32,
    pub shader_fx: bool,
    pub rings: usize,
    /// "sunburst" (default) or "treemap".
    pub chart_style: String,
    pub watch_fs: bool,
    /// Stripes in the charts over what can be cleaned (see `cleanup`).
    pub cleanup_stripes: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: "Hazelnut".into(),
            language: "auto".into(),
            sound: false,
            volume: 0.6,
            shader_fx: true,
            rings: 6,
            chart_style: "sunburst".into(),
            watch_fs: true,
            cleanup_stripes: true,
        }
    }
}

impl Settings {
    fn path() -> Option<PathBuf> {
        config_dir().map(|d| d.join("settings.json"))
    }

    pub fn load() -> Settings {
        Self::path().and_then(|p| crate::storage::open(&p).ok().and_then(|f| serde_json::from_reader::<_, Settings>(f).ok())).unwrap_or_default()
    }

    pub fn save(&self) {
        if crate::scan::demo::enabled() {
            return; // demo recordings must not touch the user's settings
        }
        let _ = self.write_preferences();
    }
    fn write_preferences(&self) -> std::io::Result<()> {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let Some(home) = home_dir() else { return Ok(()) };
        let mut dir = home;
        for component in ["Library", "Application Support", "SquirrelDisk Offline"] {
            if !crate::storage::folder(&dir) {
                return Ok(());
            }
            dir.push(component);
            match std::fs::create_dir(&dir) {
                Ok(()) => (),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
                Err(e) => return Err(e),
            }
        }
        if !crate::storage::folder(&dir) {
            return Ok(());
        }
        let tmp = dir.join(format!(".settings-{}", std::process::id()));
        let mut file = std::fs::OpenOptions::new().create_new(true).write(true).mode(0o600).custom_flags(libc::O_NOFOLLOW_ANY).open(&tmp)?;
        file.write_all(&serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(tmp, dir.join("settings.json"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preferences_are_allowlisted() {
        let value = serde_json::to_value(Settings::default()).unwrap();
        let mut keys: Vec<_> = value.as_object().unwrap().keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(keys, ["chart_style", "cleanup_stripes", "language", "rings", "shader_fx", "sound", "theme", "volume", "watch_fs"]);
    }
}
