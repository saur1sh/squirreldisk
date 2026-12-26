//! Verification of a candidate against a distinct, retained file.
use crate::storage;
use std::io::{self, Read};
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Debug)]
pub struct Target {
    pub path: String,
    pub identity: (u64, u64),
    pub mtime: (i64, i64),
    pub frees: bool,
}
#[derive(Clone, Debug)]
pub struct Batch {
    pub size: u64,
    pub remove: Vec<Target>,
    pub keep: Vec<Target>,
}

pub fn verify(a: &Path, b: &Path, size: u64, cancel: &AtomicBool) -> io::Result<()> {
    let (mut x, mut y) = (storage::open(a)?, storage::open(b)?);
    let (am, bm) = (x.metadata()?, y.metadata()?);
    if (am.dev(), am.ino()) == (bm.dev(), bm.ino()) || am.len() != size || bm.len() != size {
        return Err(io::Error::other("File changed or is another hard link"));
    }
    let (mut left, mut right) = (vec![0; 128 * 1024], vec![0; 128 * 1024]);
    let mut remaining = size;
    while remaining > 0 {
        if cancel.load(Ordering::Relaxed) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let n = remaining.min(left.len() as u64) as usize;
        x.read_exact(&mut left[..n])?;
        y.read_exact(&mut right[..n])?;
        if left[..n] != right[..n] {
            return Err(io::Error::other("Contents differ"));
        }
        remaining -= n as u64;
    }
    if x.read(&mut [0])? != 0 || y.read(&mut [0])? != 0 {
        return Err(io::Error::other("File grew"));
    }
    Ok(())
}
