//! Every cleanup route consumes an explicitly approved, in-memory review.
//! A snapshot covers the entire selected subtree, including hidden entries.
use crate::{
    dupes::{in_library, remove},
    safety::{Rules, Verdict},
    storage,
};
use std::{
    collections::{BTreeMap, HashSet},
    fs::Metadata,
    io,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
};

#[derive(Clone, Debug, PartialEq, Eq)]
struct Stamp {
    id: (u64, u64),
    dir: bool,
    len: u64,
    modified: (i64, i64),
    changed: (i64, i64),
}
impl Stamp {
    fn of(m: &Metadata) -> Self {
        Self { id: (m.dev(), m.ino()), dir: m.is_dir(), len: m.len(), modified: (m.mtime(), m.mtime_nsec()), changed: (m.ctime(), m.ctime_nsec()) }
    }
}
type Snapshot = BTreeMap<PathBuf, Stamp>;
fn snapshot(path: &Path, cancel: &AtomicBool) -> io::Result<Snapshot> {
    let rules = Rules::current();
    let boundary = storage::Boundary::current()?;
    let root = storage::checked(path)?;
    if crate::scan::platform::is_volume_root(path) || crate::settings::home_dir().is_none() {
        return Err(io::Error::other("Protected location"));
    }
    let mut work = vec![path.to_owned()];
    let mut entries = Snapshot::new();
    while let Some(p) = work.pop() {
        if cancel.load(Ordering::Relaxed) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let name = p.to_str().ok_or(io::ErrorKind::InvalidData)?;
        if let Verdict::Forbidden(reason) = rules.check(name) {
            return Err(io::Error::other(reason));
        }
        if in_library(name)
            || name
                .split('/')
                .any(|part| matches!(part.to_ascii_lowercase().as_str(), ".trash" | ".trashes") || part.to_ascii_lowercase().ends_with(".app"))
        {
            return Err(io::Error::other("Protected library, app or private folder"));
        }
        let m = boundary.check(&p)?;
        if root.dev() != m.dev() || (!m.is_dir() && !m.is_file()) {
            return Err(io::Error::other("Mount or special file inside selection"));
        }
        if m.is_dir() {
            for e in std::fs::read_dir(&p)? {
                work.push(e?.path());
            }
        }
        entries.insert(p, Stamp::of(&m));
    }
    Ok(entries)
}

pub enum Selection {
    Nodes(Vec<(u32, String, bool, u64, crate::storage::FileId)>),
    Duplicates(Vec<remove::Batch>),
}

struct Item {
    node: Option<u32>,
    path: PathBuf,
    size: u64,
    expected: Snapshot,
    keep: Option<(PathBuf, Stamp)>,
}
fn current(t: &remove::Target, size: u64) -> io::Result<Stamp> {
    let m = storage::readable_metadata(t.path.as_ref())?;
    let stamp = Stamp::of(&m);
    if !m.is_file() || stamp.len != size || stamp.id != t.identity || stamp.modified != t.mtime || t.identity.1 == 0 {
        return Err(io::Error::other("Changed since comparison"));
    }
    Ok(stamp)
}

#[derive(Default)]
pub struct Review {
    items: Vec<Item>,
    pub skipped: Vec<String>,
}
impl Review {
    pub fn prepare(selection: Selection, cancel: &AtomicBool) -> Self {
        let mut review = Self::default();
        match selection {
            Selection::Nodes(nodes) => {
                for (node, name, dir, size, id) in nodes {
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    let path = PathBuf::from(name);
                    match snapshot(&path, cancel) {
                        Ok(expected)
                            if expected[&path].dir == dir
                                && id.ino != 0
                                && expected[&path].id == (id.dev, id.ino)
                                && expected[&path].modified == (id.mtime, id.nanos) =>
                        {
                            review.items.push(Item { path, node: Some(node), size, expected, keep: None })
                        }
                        Ok(_) => review.skipped.push(format!("{} — changed since scan. Rescan to review", path.display())),
                        Err(e) => review.skipped.push(format!("{} — {e}", path.display())),
                    }
                }
            }
            Selection::Duplicates(batches) => {
                let targets: HashSet<_> = batches.iter().flat_map(|b| b.remove.iter().map(|t| t.identity)).collect();
                for b in batches {
                    let keep = b
                        .keep
                        .iter()
                        .filter(|k| !targets.contains(&k.identity))
                        .find_map(|k| current(k, b.size).ok().map(|s| (PathBuf::from(&k.path), s)));
                    for t in b.remove {
                        if cancel.load(Ordering::Relaxed) {
                            return review;
                        }
                        let path = PathBuf::from(&t.path);
                        let prepare = || {
                            let stamp = current(&t, b.size)?;
                            let expected = snapshot(&path, cancel)?;
                            if expected[&path] != stamp || keep.is_none() {
                                return Err(io::Error::other("Changed file or no independent retained copy"));
                            }
                            Ok(Item { node: None, path: path.clone(), size: if t.frees { b.size } else { 0 }, expected, keep: keep.clone() })
                        };
                        match prepare() {
                            Ok(item) => review.items.push(item),
                            Err(e) => review.skipped.push(format!("{} — {e}", t.path)),
                        }
                    }
                }
            }
        }
        review
    }
    pub fn count(&self) -> usize {
        self.items.len()
    }
    pub fn lines(&self) -> impl Iterator<Item = String> + '_ {
        self.items
            .iter()
            .map(|i| {
                let mut text = format!("Trash  ·  {}   {}", crate::tree::fmt_size(i.size), i.path.display());
                if let Some((k, _)) = &i.keep {
                    text.push_str(&format!("\nKeep    {}", k.display()));
                }
                if let Verdict::Caution(reason) = Rules::current().check(&i.path.to_string_lossy()) {
                    text.push_str(&format!("\nCaution  ·  {}", crate::i18n::tr_reason(&reason)))
                }
                text
            })
            .chain(self.skipped.iter().map(|s| format!("Skipped  ·  {s}")))
    }
    pub fn confirm(self, enabled: bool, confirmed: bool) -> Option<Approved> {
        (enabled && confirmed && !self.items.is_empty() && !crate::scan::demo::enabled()).then_some(Approved(self.items))
    }
}

pub struct Approved(Vec<Item>);
#[derive(Default)]
pub struct DeleteProgress {
    pub total: AtomicU64,
    pub done: AtomicU64,
    pub freed: AtomicU64,
    pub errors: Mutex<Vec<String>>,
    pub sounded: AtomicBool,
    pub completed: Mutex<Vec<u32>>,
    pub removed: Mutex<Vec<String>>,
    pub finished: AtomicBool,
    pub cancel: AtomicBool,
}
impl Approved {
    pub fn start(self) -> Arc<DeleteProgress> {
        let job = Arc::new(DeleteProgress::default());
        job.total.store(self.0.len() as u64, Ordering::Relaxed);
        let worker = job.clone();
        std::thread::spawn(move || self.run(&worker, trash));
        job
    }
    fn run(self, p: &DeleteProgress, mut send: impl FnMut(&Path) -> io::Result<()>) {
        for item in self.0 {
            if p.cancel.load(Ordering::Relaxed) {
                break;
            }
            let path = &item.path;
            let mut attempt = || {
                if let Some((keeper, stamp)) = &item.keep {
                    remove::verify(path, keeper, stamp.len, &p.cancel)?;
                    if Stamp::of(&storage::readable_metadata(keeper)?) != *stamp {
                        return Err(io::Error::other("Retained copy changed"));
                    }
                }
                if snapshot(path, &p.cancel)? != item.expected || p.cancel.load(Ordering::Relaxed) {
                    return Err(io::Error::other("Changed or cancelled"));
                }
                send(path)
            };
            match attempt() {
                Ok(()) => {
                    p.freed.fetch_add(item.size, Ordering::Relaxed);
                    if let Some(id) = item.node {
                        p.completed.lock().unwrap().push(id)
                    } else {
                        p.removed.lock().unwrap().push(path.to_string_lossy().into_owned())
                    }
                }
                Err(e) => p.errors.lock().unwrap().push(format!("{} — {e}", path.display())),
            }
            p.done.fetch_add(1, Ordering::Relaxed);
        }
        p.finished.store(true, Ordering::Release);
    }
}
fn trash(path: &Path) -> io::Result<()> {
    use objc2_foundation::{NSFileManager, NSString, NSURL};
    let name = NSString::from_str(path.to_str().ok_or(io::ErrorKind::InvalidData)?);
    let url = NSURL::fileURLWithPath(&name);
    NSFileManager::defaultManager().trashItemAtURL_resultingItemURL_error(&url, None).map_err(|e| io::Error::other(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        scan::{local, ScanLimits},
        storage::FileId,
    };
    use std::{fs, os::unix::fs::symlink};
    fn fixture(tag: &str) -> PathBuf {
        let root = crate::storage::test_dir().join(format!("sqd-offline-{tag}-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        root
    }
    fn selection(path: &Path) -> Selection {
        let m = path.symlink_metadata().unwrap();
        Selection::Nodes(vec![(1, path.to_str().unwrap().into(), m.is_dir(), m.len(), FileId::of(&m))])
    }
    fn review(s: Selection) -> Review {
        Review::prepare(s, &AtomicBool::new(false))
    }
    fn batch(path: &Path, keeper: &Path) -> Selection {
        let target = |p: &Path| {
            let m = p.metadata().unwrap();
            remove::Target { path: p.to_str().unwrap().into(), identity: (m.dev(), m.ino()), mtime: (m.mtime(), m.mtime_nsec()), frees: true }
        };
        Selection::Duplicates(vec![remove::Batch { size: path.metadata().unwrap().len(), remove: vec![target(path)], keep: vec![target(keeper)] }])
    }
    fn blocked(approved: Approved) {
        let progress = DeleteProgress::default();
        approved.run(&progress, |_| panic!("unexpected move"));
        assert_eq!(progress.errors.lock().unwrap().len(), 1);
    }
    #[test]
    fn gates_and_trash_failure() {
        let dir = fixture("gates");
        let p = dir.join("example");
        fs::write(&p, b"example").unwrap();
        assert!(review(Selection::Nodes(vec![])).confirm(true, true).is_none());
        assert!(review(selection(&p)).confirm(false, true).is_none());
        assert!(review(selection(&p)).confirm(true, false).is_none());
        let job = DeleteProgress::default();
        job.cancel.store(true, Ordering::Relaxed);
        review(selection(&p)).confirm(true, true).unwrap().run(&job, |_| panic!("cancelled"));
        assert_eq!(job.done.load(Ordering::Relaxed), 0);
        let job = DeleteProgress::default();
        review(selection(&p)).confirm(true, true).unwrap().run(&job, |_| Err(io::Error::other("Trash unavailable")));
        assert_eq!(job.errors.lock().unwrap().len(), 1);
        assert_eq!(fs::read(&p).unwrap(), b"example");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn protected_descendants_and_links() {
        let dir = fixture("protect");
        let rules = Rules::for_os(crate::safety::Os::Mac, Some("/Users/test"));
        for name in [".ssh", ".gnupg", ".aws", ".kube", ".docker", "Library/Keychains"] {
            assert!(rules.check(&format!("/Users/test/{name}/secret").to_uppercase()).is_forbidden());
            let private = dir.join(name);
            fs::create_dir_all(&private).unwrap();
            assert_eq!(review(selection(&private)).count(), 0);
            assert_eq!(review(selection(&dir)).count(), 0);
            fs::remove_dir(&private).unwrap();
        }
        let library = dir.join("photos.photoslibrary");
        fs::create_dir(&library).unwrap();
        assert_eq!(review(selection(&dir)).count(), 0);
        let link = dir.join("alias");
        symlink(&library, &link).unwrap();
        assert_eq!(review(selection(&link)).count(), 0);
        assert!(!storage::folder(&link));
        assert!(!storage::folder(&link.join("child")));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn private_paths_block_hashing_review_and_verification() {
        use crate::dupes::hash::{file, Kind};
        let root = fixture("private-review");
        let ordinary = root.join("sample.bin");
        let sample = vec![7; 131072];
        fs::write(&ordinary, &sample).unwrap();
        let cancel = AtomicBool::new(false);
        let bytes = AtomicU64::new(0);
        for name in ["nested/.ssh/sample", "nested/Cookies.sqlite-shm", "nested/Login Data", "nested/Key4.db", "nested/.aws/config"] {
            let path = root.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, &sample).unwrap();
            assert_eq!(storage::open(&path).unwrap_err().kind(), io::ErrorKind::PermissionDenied);
            for kind in [Kind::Full, Kind::Sample, Kind::Partial] {
                assert!(file(&path, kind, sample.len() as u64, &cancel, &bytes).is_err());
            }
            assert_eq!(bytes.load(Ordering::Relaxed), 0);
            assert_eq!(review(selection(&path)).count(), 0);
            assert_eq!(review(selection(&root.join("nested"))).count(), 0);
            for (a, b) in [(&path, &ordinary), (&ordinary, &path)] {
                assert_eq!(review(batch(a, b)).count(), 0);
                assert_eq!(remove::verify(a, b, sample.len() as u64, &cancel).unwrap_err().kind(), io::ErrorKind::PermissionDenied);
            }
            fs::remove_dir_all(root.join("nested")).unwrap();
        }
        let keeper = root.join("keeper");
        fs::write(&keeper, &sample).unwrap();
        let approved = review(batch(&ordinary, &keeper)).confirm(true, true).unwrap();
        fs::hard_link(&keeper, root.join("Cookies")).unwrap();
        assert!(storage::open(&keeper).is_err());
        blocked(approved);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn scan_identity_and_changed_descendants() {
        let dir = fixture("identity");
        let p = dir.join("sample");
        fs::write(&p, vec![1; 150_000]).unwrap();
        let t = local::scan_blocking(&dir, ScanLimits::default(), Arc::default());
        let id = t.find_child(t.root, "sample").unwrap();
        let selected = || Selection::Nodes(vec![(id, t.path(id), false, t.get(id).size, t.get(id).file_id)]);
        let before = review(selected()).confirm(true, true).unwrap();
        fs::rename(&p, dir.join("old")).unwrap();
        fs::write(&p, vec![1; 150_000]).unwrap();
        assert_eq!(review(selected()).count(), 0);
        blocked(before);
        let approved = review(selection(&dir)).confirm(true, true).unwrap();
        fs::write(&p, b"modified").unwrap();
        blocked(approved);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn sampled_matches_cannot_authorize_removal() {
        use crate::dupes::hash::{file, Kind};
        let dir = fixture("sample");
        let a = dir.join("a");
        let b = dir.join("b");
        let mut data = vec![1; 6 << 20];
        fs::write(&a, &data).unwrap();
        data[100_000] = 2;
        fs::write(&b, &data).unwrap();
        let hash = |p: &Path| file(p, Kind::Sample, data.len() as u64, &AtomicBool::default(), &AtomicU64::default()).unwrap();
        assert_eq!(hash(&a), hash(&b));
        blocked(review(batch(&a, &b)).confirm(true, true).unwrap());
        fs::write(&a, &data).unwrap();
        let progress = DeleteProgress::default();
        review(batch(&a, &b)).confirm(true, true).unwrap().run(&progress, |p| {
            assert_eq!(p, a);
            fs::rename(p, dir.join("mock-trash"))
        });
        assert_eq!(progress.removed.lock().unwrap().len(), 1);
        assert!(b.is_file());
        fs::hard_link(&b, &a).unwrap();
        assert_eq!(review(batch(&a, &b)).count(), 0);
        fs::remove_file(&a).unwrap();
        fs::write(&a, &data).unwrap();
        let approved = review(batch(&a, &b)).confirm(true, true).unwrap();
        fs::remove_file(&b).unwrap();
        blocked(approved);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    #[ignore = "Moves only a newly created synthetic file to the macOS Trash"]
    fn native_trash() {
        let dir = fixture("native");
        let p = dir.join(format!("SquirrelDisk-Offline-test-{}.txt", std::process::id()));
        fs::write(&p, "Disposable SquirrelDisk Offline Trash test").unwrap();
        let progress = DeleteProgress::default();
        review(selection(&p)).confirm(true, true).unwrap().run(&progress, trash);
        assert!(!p.exists(), "{:?}", progress.errors.lock().unwrap());
        fs::remove_dir(dir).unwrap();
    }
}
