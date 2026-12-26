//! Local disk boundary. Consult the kernel's cached mount table before looking
//! up a path. Refresh it for direct selections and before reading file bodies.
use crate::scan::platform::is_dataless;
use std::ffi::{CStr, OsStr};
use std::fs::{File, Metadata};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::{
    ffi::OsStrExt,
    fs::{MetadataExt, OpenOptionsExt},
};
use std::path::{Component, Path, PathBuf};
pub const SKIP: &str = "Choose a downloaded folder on a local disk. Network mounts, links and cloud placeholders are skipped.";

pub fn configure() -> io::Result<()> {
    unsafe extern "C" {
        fn setiopolicy_np(kind: i32, scope: i32, policy: i32) -> i32;
    }
    // Darwin sys/resource.h: VFS_MATERIALIZE_DATALESS_FILES and
    // VFS_TRIGGER_RESOLVE, process scope, OFF. No global settings change.
    for kind in [3, 5] {
        if unsafe { setiopolicy_np(kind, 0, 1) } != 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

pub fn mounts() -> io::Result<Vec<libc::statfs>> {
    // Unlike getmntinfo, getfsstat fills caller-owned memory. MNT_NOWAIT
    // avoids querying network servers for up-to-date space figures.
    let mut n = unsafe { libc::getfsstat(std::ptr::null_mut(), 0, libc::MNT_NOWAIT) };
    for _ in 0..3 {
        if n < 0 {
            return Err(io::Error::last_os_error());
        }
        let count = n as usize + 16;
        let bytes = (count * size_of::<libc::statfs>()).try_into().map_err(|_| io::ErrorKind::InvalidData)?;
        let mut data = Vec::with_capacity(count);
        n = unsafe { libc::getfsstat(data.as_mut_ptr(), bytes, libc::MNT_NOWAIT) };
        if n > 0 && (n as usize) < count {
            // SAFETY: the kernel initialized n records in the supplied buffer.
            unsafe { data.set_len(n as usize) };
            return Ok(data);
        }
    }
    Err(io::Error::other(SKIP))
}
pub fn field(s: &[libc::c_char]) -> &OsStr {
    // SAFETY: signed bytes have the same representation as u8.
    let b = unsafe { std::slice::from_raw_parts(s.as_ptr().cast::<u8>(), s.len()) };
    OsStr::from_bytes(CStr::from_bytes_until_nul(b).map_or(&[][..], CStr::to_bytes))
}
pub fn disk(m: &libc::statfs) -> bool {
    m.f_flags & libc::MNT_LOCAL as u32 != 0
        && field(&m.f_mntfromname).as_bytes().strip_prefix(b"/dev/disk").is_some_and(|s| s.first().is_some_and(u8::is_ascii_digit))
}

/// Identity and modification time captured at listing, before a review opens.
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileId {
    pub dev: u64,
    pub ino: u64,
    pub mtime: i64,
    pub nanos: i64,
}
impl FileId {
    pub fn of(md: &Metadata) -> Self {
        Self { dev: md.dev(), ino: md.ino(), mtime: md.mtime(), nanos: md.mtime_nsec() }
    }
}
#[derive(Clone)]
pub struct Boundary {
    excluded: Vec<PathBuf>,
}
impl Boundary {
    pub fn current() -> io::Result<Self> {
        let excluded = mounts()?.iter().filter(|m| !disk(m)).map(|m| PathBuf::from(field(&m.f_mntonname).to_ascii_lowercase())).collect();
        Ok(Self { excluded })
    }
    pub fn permits(&self, p: &Path) -> bool {
        if !p.is_absolute() || p.to_str().is_none() || p.components().any(|c| matches!(c, Component::ParentDir)) {
            return false;
        }
        let lower = PathBuf::from(p.as_os_str().to_ascii_lowercase());
        let alias = lower.strip_prefix("/system/volumes/data").ok().map(|rest| Path::new("/").join(rest));
        !self.excluded.iter().any(|m| lower.starts_with(m) || alias.as_ref().is_some_and(|v| v.starts_with(m)))
    }
    pub fn check(&self, p: &Path) -> io::Result<Metadata> {
        if !self.permits(p) {
            return Err(io::Error::other(SKIP));
        }
        let md = p.symlink_metadata()?;
        if md.is_symlink() || is_dataless(&md) {
            return Err(io::Error::other(SKIP));
        }
        Ok(md)
    }
}
pub fn checked(p: &Path) -> io::Result<Metadata> {
    let boundary = Boundary::current()?;
    // Never canonicalize through an unchecked link.
    let mut path = PathBuf::new();
    for c in p.components() {
        path.push(c);
        if path != p {
            boundary.check(&path)?;
        }
    }
    let md = boundary.check(p)?;
    let mut fs: libc::statfs = unsafe { std::mem::zeroed() };
    let c = std::ffi::CString::new(p.as_os_str().as_bytes())?;
    if unsafe { libc::statfs(c.as_ptr(), &mut fs) } != 0 || !disk(&fs) {
        return Err(io::Error::other(SKIP));
    }
    Ok(md)
}
pub fn folder(p: &Path) -> bool {
    checked(p).is_ok_and(|m| m.is_dir())
}
/// Check both names and identity before a reader can access file contents.
/// A second hard link could point into a protected directory outside the scan.
pub fn readable_metadata(path: &Path) -> io::Result<Metadata> {
    if crate::safety::private_path(path) {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, crate::safety::PRIVATE));
    }
    let md = checked(path)?;
    if !md.is_file() || md.nlink() != 1 {
        return Err(io::Error::other("Content comparison requires a regular file with a single link"));
    }
    Ok(md)
}

pub fn open(p: &Path) -> io::Result<File> {
    let before = readable_metadata(p)?;
    let f = File::options().read(true).custom_flags(libc::O_NOFOLLOW_ANY | libc::O_NONBLOCK).open(p)?;
    let md = f.metadata()?;
    if !md.is_file() || md.nlink() != 1 || is_dataless(&md) || FileId::of(&before) != FileId::of(&md) {
        return Err(io::Error::other(SKIP));
    }
    // Check the kernel's path too, including filesystem aliases and renames.
    let mut buf = [0u8; libc::PATH_MAX as usize];
    // SAFETY: F_GETPATH writes at most PATH_MAX bytes to the caller's buffer.
    if unsafe { libc::fcntl(f.as_raw_fd(), libc::F_GETPATH, buf.as_mut_ptr()) } < 0 {
        return Err(io::Error::last_os_error());
    }
    let name = CStr::from_bytes_until_nul(&buf).map_err(|_| io::ErrorKind::InvalidData)?;
    let resolved = Path::new(OsStr::from_bytes(name.to_bytes()));
    if !resolved.is_absolute() || crate::safety::private_path(resolved) {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, crate::safety::PRIVATE));
    }
    Ok(f)
}

/// macOS often gives tests a path under /var, a symlink to /private/var.
/// Resolve only the system temporary root, before creating test entries.
#[cfg(test)]
pub fn test_dir() -> PathBuf {
    std::env::temp_dir().canonicalize().expect("resolve the test directory")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn remote_mount_aliases_are_rejected_before_lookup() {
        configure().unwrap();
        let b = Boundary { excluded: vec!["/volumes/share".into(), "/users/me/nested".into()] };
        for p in [
            "/Volumes/Share",
            "/Volumes/share/data",
            "/System/Volumes/Data/Volumes/SHARE/folder",
            "/Users/me/nested/entry",
            "/Users/me/../folder",
            "relative",
        ] {
            assert!(!b.permits(p.as_ref()));
        }
        assert!(b.permits("/Volumes/Share2".as_ref()));
        assert!(folder(Path::new("/")));
        assert!(!folder(Path::new("/dev")));
        let mut mount: libc::statfs = unsafe { std::mem::zeroed() };
        for (dst, byte) in mount.f_mntfromname.iter_mut().zip(b"/dev/disk99") {
            *dst = *byte as i8;
        }
        assert!(!disk(&mount));
        mount.f_flags = libc::MNT_LOCAL as u32;
        assert!(disk(&mount));
    }
}
