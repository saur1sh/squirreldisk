//! Lists the mounted volumes worth scanning.

use crate::storage::{disk, field, mounts};

#[derive(Clone, Debug, PartialEq)]
pub struct Volume {
    pub name: String,
    pub mount: String,
    pub total: u64,
    pub available: u64,
    pub removable: bool,
    pub fs: String,
    pub is_boot: bool,
}

impl Volume {
    pub fn used(&self) -> u64 {
        self.total.saturating_sub(self.available)
    }
    pub fn used_frac(&self) -> f32 {
        if self.total == 0 {
            0.0
        } else {
            self.used() as f32 / self.total as f32
        }
    }
}

pub fn refresh(volumes: &mut Vec<Volume>, last: &mut std::time::Instant, now: std::time::Instant) {
    if now.saturating_duration_since(*last) > std::time::Duration::from_secs(5) {
        *volumes = list();
        *last = now;
    }
}

pub fn list() -> Vec<Volume> {
    if crate::scan::demo::enabled() {
        return crate::scan::demo::volumes()
            .into_iter()
            .map(|(name, mount, total, available, removable)| Volume {
                name: name.into(),
                mount: mount.into(),
                total,
                available,
                removable,
                fs: "apfs".into(),
                is_boot: mount == "/",
            })
            .collect();
    }
    let mut out = Vec::new();
    for m in mounts().unwrap_or_default().iter().filter(|m| disk(m)) {
        let path = std::path::Path::new(field(&m.f_mntonname));
        let is_boot = path == std::path::Path::new("/");
        if !is_boot && path.parent() != Some(std::path::Path::new("/Volumes")) {
            continue;
        }
        let Some(mount) = path.to_str() else { continue };
        let Some((total, available)) = crate::scan::platform::volume_space(path) else { continue };
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("Startup disk").to_owned();
        out.push(Volume {
            name,
            mount: mount.into(),
            total,
            available,
            removable: !is_boot,
            fs: field(&m.f_fstypename).to_string_lossy().into_owned(),
            is_boot,
        });
    }
    out.sort_by_key(|v| (!v.is_boot, v.removable, v.mount.clone()));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn home_refresh_across_an_hour() {
        let mut disks = Vec::new();
        let start = std::time::Instant::now();
        let mut last = start;
        for seconds in [4, 6, 3599, 3600, 3601, 3606, 7200] {
            refresh(&mut disks, &mut last, start + std::time::Duration::from_secs(seconds));
            if seconds < 5 {
                assert!(disks.is_empty())
            } else {
                assert!(disks.iter().any(|d| d.is_boot));
                assert!(disks.iter().all(|d| crate::storage::folder(d.mount.as_ref())));
            }
        }
        assert_eq!(last.duration_since(start).as_secs(), 7200);
        assert!(crate::scan::platform::placeholder(0x40000000));
        assert!(!crate::scan::platform::placeholder(0x20));
    }
}
