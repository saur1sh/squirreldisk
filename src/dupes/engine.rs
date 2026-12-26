//! In-memory comparison. Bucket by size and fingerprint, with a work queue per local disk.
use super::hash::{self, Kind, PART};
use super::walk::{self, Counters, Found};
use std::collections::{BTreeMap, BinaryHeap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// A place to compare.
#[derive(Clone, Debug, PartialEq)]
pub enum Spec {
    Local(PathBuf),
}

#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// Smaller files are ignored.
    pub min_size: u64,
    /// Read every byte of big files instead of samples.
    pub exact: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options { min_size: 64 * 1024, exact: true }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct FoundFile {
    pub place: usize,
    pub path: String,
    pub mtime: i64,
    pub identity: (u64, u64),
    pub nanos: i64,
    pub shares_data: bool,
}

/// Files with identical content.
#[derive(Clone, Debug, PartialEq)]
pub struct FoundGroup {
    /// Stable while the group exists.
    pub key: u64,
    pub size: u64,
    /// Full fingerprint, in hex.
    pub digest: String,
    pub files: Vec<FoundFile>,
}

#[derive(Clone, Debug, Default)]
pub struct PlaceStatus {
    pub done: bool,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Status {
    pub walking: bool,
    pub done: bool,
    pub files: u64,
    pub bytes: u64,
    /// Files that share their size with another one.
    pub candidates: u64,
    /// Bytes to read to compare them, and read so far.
    pub to_read: u64,
    pub read: u64,
    pub errors: u64,
    pub elapsed: Duration,
    pub places: Vec<PlaceStatus>,
}

impl Status {
    /// Progress of the comparison once listing is over.
    pub fn fraction(&self) -> Option<f32> {
        if self.done {
            Some(1.0)
        } else if self.walking || self.to_read == 0 {
            None
        } else {
            Some((self.read as f64 / self.to_read as f64).clamp(0.0, 0.99) as f32)
        }
    }
}

struct Inner {
    cancel: AtomicBool,
    walking: AtomicBool,
    done: AtomicBool,
    candidates: AtomicU64,
    to_read: AtomicU64,
    read: AtomicU64,
    hash_errors: AtomicU64,
    counters: Vec<Counters>,
    places: Mutex<Vec<PlaceStatus>>,
    results: Mutex<Results>,
    started: Instant,
    finished: Mutex<Option<Duration>>,
}

/// A running (or finished) comparison. Dropping it stops it.
pub struct Finder {
    inner: Arc<Inner>,
}

impl Finder {
    pub fn start(specs: Vec<Spec>, opts: Options) -> Finder {
        let inner = Arc::new(Inner {
            cancel: AtomicBool::new(false),
            walking: AtomicBool::new(true),
            done: AtomicBool::new(false),
            candidates: AtomicU64::new(0),
            to_read: AtomicU64::new(0),
            read: AtomicU64::new(0),
            hash_errors: AtomicU64::new(0),
            counters: specs.iter().map(|_| Counters::default()).collect(),
            places: Mutex::new(vec![PlaceStatus::default(); specs.len()]),
            results: Mutex::new(Results::default()),
            started: Instant::now(),
            finished: Mutex::new(None),
        });
        let i = inner.clone();
        std::thread::Builder::new().name("dupes".into()).spawn(move || coordinate(i, specs, opts)).expect("spawn dupes thread");
        Finder { inner }
    }

    pub fn cancel(&self) {
        self.inner.cancel.store(true, Ordering::Relaxed);
    }

    pub fn is_done(&self) -> bool {
        self.inner.done.load(Ordering::Relaxed)
    }

    pub fn status(&self) -> Status {
        let i = &self.inner;
        Status {
            walking: i.walking.load(Ordering::Relaxed),
            done: i.done.load(Ordering::Relaxed),
            files: i.counters.iter().map(|c| c.files.load(Ordering::Relaxed)).sum(),
            bytes: i.counters.iter().map(|c| c.bytes.load(Ordering::Relaxed)).sum(),
            candidates: i.candidates.load(Ordering::Relaxed),
            to_read: i.to_read.load(Ordering::Relaxed),
            read: i.read.load(Ordering::Relaxed),
            errors: i.hash_errors.load(Ordering::Relaxed) + i.counters.iter().map(|c| c.errors.load(Ordering::Relaxed)).sum::<u64>(),
            elapsed: i.finished.lock().unwrap().unwrap_or_else(|| i.started.elapsed()),
            places: i.places.lock().unwrap().clone(),
        }
    }

    /// The size buckets whose groups changed since `seen`, with their
    /// groups now (none: the bucket has no duplicates any more). Only what
    /// changed is copied: with tens of thousands of groups, copying them
    /// all a few times a second is what made the screen lag.
    pub fn changes_since(&self, seen: &mut u64) -> Option<Vec<(u64, Vec<FoundGroup>)>> {
        let r = self.inner.results.lock().unwrap();
        if r.version == *seen {
            return None;
        }
        let since = *seen;
        *seen = r.version;
        Some(r.buckets.iter().filter(|(_, (v, _))| *v > since).map(|(size, (_, g))| (*size, g.clone())).collect())
    }
}

impl Drop for Finder {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// Groups by size bucket, each with the version that last changed it.
#[derive(Default)]
struct Results {
    version: u64,
    buckets: HashMap<u64, (u64, Vec<FoundGroup>)>,
}

// ---------------------------------------------------------------------------
// work queues: one per disk

struct Job {
    prio: u64,
    seq: u64,
    idx: usize,
    kind: Kind,
    path: String,
    size: u64,
}

impl PartialEq for Job {
    fn eq(&self, o: &Self) -> bool {
        self.seq == o.seq
    }
}
impl Eq for Job {}
impl PartialOrd for Job {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Job {
    /// Biggest savings first; quick fingerprints before full ones; then in order.
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        self.prio.cmp(&o.prio).then(o.kind.cmp(&self.kind)).then(o.seq.cmp(&self.seq))
    }
}

#[derive(Default)]
struct Queue {
    st: Mutex<(BinaryHeap<Job>, bool)>,
    cv: Condvar,
}

impl Queue {
    fn push(&self, j: Job) {
        self.st.lock().unwrap().0.push(j);
        self.cv.notify_one();
    }
    fn close(&self) {
        let mut st = self.st.lock().unwrap();
        st.1 = true;
        st.0.clear();
        self.cv.notify_all();
    }
    fn pop(&self) -> Option<Job> {
        let mut st = self.st.lock().unwrap();
        loop {
            if let Some(j) = st.0.pop() {
                return Some(j);
            }
            if st.1 {
                return None;
            }
            st = self.cv.wait(st).unwrap();
        }
    }
}

#[derive(Clone, PartialEq)]
enum ExecKind {
    Local(u64),
}

struct Exec {
    kind: ExecKind,
    queue: Arc<Queue>,
}

enum Msg {
    Found { place: usize, f: Found },
    WalkDone { place: usize, error: Option<String> },
    Hashed { idx: usize, kind: Kind, result: Result<Vec<u8>, String> },
}

// ---------------------------------------------------------------------------
// coordinator

struct Entry {
    place: usize,
    exec: usize,
    path: String,
    size: u64,
    mtime: i64,
    nanos: i64,
    dev: u64,
    ino: u64,
    clone: Option<u64>,
    hashes: [Option<Vec<u8>>; 3],
    pending: u8,
    failed: u8,
}

fn slot(k: Kind) -> usize {
    match k {
        Kind::Partial => 0,
        Kind::Full => 1,
        Kind::Sample => 2,
    }
}

fn bit(k: Kind) -> u8 {
    1 << slot(k)
}

impl Entry {
    fn has(&self, k: Kind) -> bool {
        self.hashes[slot(k)].is_some()
    }
    fn hash(&self, k: Kind) -> Option<&Vec<u8>> {
        self.hashes[slot(k)].as_ref()
    }
}

struct State {
    inner: Arc<Inner>,
    execs: Vec<Exec>,
    entries: Vec<Entry>,
    buckets: HashMap<u64, Vec<usize>>,
    /// (machine, device, inode) of the files already listed.
    seen: HashSet<(usize, u64, u64)>,
    seen_paths: HashSet<(usize, String)>,
    outstanding: usize,
    seq: u64,
    /// Fingerprint that confirms big files: sampled, or full in exact mode.
    confirm: Kind,
}

fn coordinate(inner: Arc<Inner>, specs: Vec<Spec>, opts: Options) {
    let (tx, rx) = channel::<Msg>();
    // executors, shared by places on the same disk
    let mut execs: Vec<Exec> = Vec::new();
    let mut place_exec = Vec::new();
    for spec in &specs {
        let kind = match spec {
            Spec::Local(p) => ExecKind::Local(if crate::storage::folder(p) { crate::scan::platform::device_of(p).unwrap_or(0) } else { 0 }),
        };
        let e = match execs.iter().position(|e| e.kind == kind) {
            Some(e) => e,
            None => {
                execs.push(Exec { kind, queue: Arc::new(Queue::default()) });
                execs.len() - 1
            }
        };
        place_exec.push(e);
    }
    let boot = crate::scan::platform::device_of(Path::new("/"));
    for e in &execs {
        let threads = match &e.kind {
            // the startup SSD reads fast in parallel; external disks, often
            // spinning or on USB, are kinder to fewer readers
            ExecKind::Local(d) if Some(*d) == boot => 4,
            ExecKind::Local(_) => 2,
        };
        for _ in 0..threads {
            let (q, tx, inner) = (e.queue.clone(), tx.clone(), inner.clone());
            std::thread::spawn(move || hash_worker(q, tx, inner));
        }
    }
    for (k, spec) in specs.iter().enumerate() {
        let (tx, inner, spec) = (tx.clone(), inner.clone(), spec.clone());
        std::thread::spawn(move || {
            let error = list_place(k, &spec, opts.min_size, &inner, &tx).err();
            let _ = tx.send(Msg::WalkDone { place: k, error });
        });
    }
    drop(tx);

    let mut st = State {
        inner: inner.clone(),
        execs,
        entries: Vec::new(),
        buckets: HashMap::new(),
        seen: HashSet::new(),
        seen_paths: HashSet::new(),
        outstanding: 0,
        seq: 0,
        confirm: if opts.exact { Kind::Full } else { Kind::Sample },
    };
    let mut walkers = specs.len();
    let mut dirty: HashSet<u64> = HashSet::new();
    let mut last_publish = Instant::now();
    loop {
        if inner.cancel.load(Ordering::Relaxed) {
            break;
        }
        let first = match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(m) => Some(m),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        // handle everything waiting, then update the touched buckets once
        for m in first.into_iter().chain(std::iter::from_fn(|| rx.try_recv().ok()).take(20_000)) {
            match m {
                Msg::Found { place, f } => {
                    if let Some(size) = st.add(place, place_exec[place], f) {
                        dirty.insert(size);
                    }
                }
                Msg::WalkDone { place, error } => {
                    walkers -= 1;
                    let mut ps = inner.places.lock().unwrap();
                    ps[place].done = true;
                    ps[place].error = error;
                }
                Msg::Hashed { idx, kind, result } => {
                    st.outstanding -= 1;
                    let e = &mut st.entries[idx];
                    e.pending &= !bit(kind);
                    match result {
                        Ok(h) => {
                            e.hashes[slot(kind)] = Some(h);
                        }
                        Err(_) => {
                            e.failed |= bit(kind);
                            inner.hash_errors.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                    dirty.insert(e.size);
                }
            }
        }
        inner.walking.store(walkers > 0, Ordering::Relaxed);
        // regrouping is cheap per bucket, but not every few microseconds
        if !dirty.is_empty() && (last_publish.elapsed() > Duration::from_millis(150) || walkers == 0) {
            let sizes: Vec<u64> = dirty.drain().collect();
            let mut results = Vec::new();
            for size in sizes {
                st.schedule(size);
                results.push((size, st.regroup(size)));
            }
            let mut r = inner.results.lock().unwrap();
            let next = r.version + 1;
            let mut changed = false;
            for (size, groups) in results {
                // most fingerprints change nothing a screen would show
                let same = match r.buckets.get(&size) {
                    Some((_, old)) => *old == groups,
                    None => groups.is_empty(),
                };
                if !same {
                    r.buckets.insert(size, (next, groups));
                    changed = true;
                }
            }
            if changed {
                r.version = next;
            }
            last_publish = Instant::now();
        }
        if walkers == 0 && st.outstanding == 0 && dirty.is_empty() {
            break;
        }
    }
    for e in &st.execs {
        e.queue.close();
    }
    inner.walking.store(false, Ordering::Relaxed);
    *inner.finished.lock().unwrap() = Some(inner.started.elapsed());
    inner.done.store(true, Ordering::Relaxed);
}

impl State {
    /// Takes in a listed file; returns its bucket when it is new.
    fn add(&mut self, place: usize, exec: usize, f: Found) -> Option<u64> {
        // the same file reached twice (overlapping places, hard links)
        let machine = usize::MAX;
        if f.ino != 0 {
            if !self.seen.insert((machine, f.dev, f.ino)) {
                return None;
            }
        } else if !self.seen_paths.insert((machine, f.path.clone())) {
            return None;
        }
        let idx = self.entries.len();
        self.entries.push(Entry {
            place,
            exec,
            path: f.path,
            size: f.size,
            mtime: f.mtime,
            nanos: f.nanos,
            dev: f.dev,
            ino: f.ino,
            clone: f.clone,
            hashes: [None, None, None],
            pending: 0,
            failed: 0,
        });
        let b = self.buckets.entry(f.size).or_default();
        b.push(idx);
        let n = b.len() as u64;
        self.inner.candidates.fetch_add(
            if n == 2 {
                2
            } else if n > 2 {
                1
            } else {
                0
            },
            Ordering::Relaxed,
        );
        (n >= 2).then_some(f.size)
    }

    /// Asks for the fingerprints that can tell this bucket's files apart.
    fn schedule(&mut self, size: u64) {
        let members = self.buckets.get(&size).cloned().unwrap_or_default();
        if members.len() < 2 {
            return;
        }
        let prio = size.saturating_mul(members.len() as u64 - 1);
        // small files are read whole at once
        if size <= 2 * PART {
            for &m in &members {
                self.need(m, Kind::Full, prio);
            }
            return;
        }
        for &m in &members {
            self.need(m, Kind::Partial, prio);
        }
        let mut by_partial: HashMap<&Vec<u8>, Vec<usize>> = HashMap::new();
        for &m in &members {
            if let Some(h) = self.entries[m].hash(Kind::Partial) {
                by_partial.entry(h).or_default().push(m);
            }
        }
        let alike: Vec<usize> = by_partial.into_values().filter(|v| v.len() > 1).flatten().collect();
        for m in alike {
            self.need(m, self.confirm, prio);
        }
    }

    fn need(&mut self, idx: usize, kind: Kind, prio: u64) {
        let e = &mut self.entries[idx];
        if e.has(kind) || e.pending & bit(kind) != 0 || e.failed & bit(kind) != 0 {
            return;
        }
        e.pending |= bit(kind);
        self.inner.to_read.fetch_add(hash::cost(kind, e.size), Ordering::Relaxed);
        self.seq += 1;
        self.outstanding += 1;
        self.execs[e.exec].queue.push(Job { prio, seq: self.seq, idx, kind, path: e.path.clone(), size: e.size });
    }

    /// Groups of identical files in a bucket: files linked by any equal full fingerprint.
    fn regroup(&self, size: u64) -> Vec<FoundGroup> {
        let members = self.buckets.get(&size).cloned().unwrap_or_default();
        if members.len() < 2 {
            return Vec::new();
        }
        let mut comps = BTreeMap::new();
        for m in members {
            let e = &self.entries[m];
            if let Some(h) = e.hash(Kind::Full).or_else(|| e.hash(Kind::Sample)) {
                comps.entry(h).or_insert_with(Vec::new).push(m);
            }
        }
        let mut out = Vec::new();
        for (fingerprint, mut v) in comps {
            if v.len() < 2 {
                continue;
            }
            v.sort_by(|a, b| self.entries[*a].path.cmp(&self.entries[*b].path));
            let min = *v.iter().min().unwrap();
            let digest = hash::to_hex(fingerprint);
            // APFS clones of each other share their data
            let mut clones: HashMap<(u64, u64), usize> = HashMap::new();
            for m in &v {
                let e = &self.entries[*m];
                if let Some(c) = e.clone {
                    *clones.entry((e.dev, c)).or_default() += 1;
                }
            }
            let files = v
                .iter()
                .map(|m| {
                    let e = &self.entries[*m];
                    let shares = e.clone.is_some_and(|c| clones.get(&(e.dev, c)).copied().unwrap_or(0) > 1);
                    FoundFile { place: e.place, path: e.path.clone(), mtime: e.mtime, identity: (e.dev, e.ino), nanos: e.nanos, shares_data: shares }
                })
                .collect();
            out.push(FoundGroup { key: (size.rotate_left(17)) ^ (min as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15), size, digest, files });
        }
        out
    }
}

// ---------------------------------------------------------------------------
// listing places

fn list_place(place: usize, spec: &Spec, min_size: u64, inner: &Arc<Inner>, tx: &Sender<Msg>) -> Result<(), String> {
    let counters = &inner.counters[place];
    match spec {
        Spec::Local(root) => {
            if crate::safety::private_path(root) {
                return Err(crate::safety::PRIVATE.into());
            }
            if !crate::storage::folder(root) {
                return Err(crate::storage::SKIP.into());
            }
            let tx = Mutex::new(tx.clone());
            let emit = |f: Found| {
                let _ = tx.lock().unwrap().send(Msg::Found { place, f });
            };
            walk::walk(root, min_size, crate::scan::local::thread_count(), &inner.cancel, counters, &emit);
            Ok(())
        }
    }
}

fn hash_worker(q: Arc<Queue>, tx: Sender<Msg>, inner: Arc<Inner>) {
    while let Some(job) = q.pop() {
        if inner.cancel.load(Ordering::Relaxed) {
            break;
        }
        let result = hash::file(Path::new(&job.path), job.kind, job.size, &inner.cancel, &inner.read);
        if tx.send(Msg::Hashed { idx: job.idx, kind: job.kind, result }).is_err() {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait(f: &Finder) {
        let t = Instant::now();
        while !f.is_done() {
            assert!(t.elapsed() < Duration::from_secs(30));
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn private_files_never_enter_comparison() {
        use std::fs;
        let root = crate::storage::test_dir().join(format!("sqd-private-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let sample = vec![0x53; 131072];
        for name in [
            "ordinary/first.bin",
            ".ssh/placeholder.bin",
            ".AWS/placeholder.bin",
            "Library/Application Support/Google/Chrome/Default/placeholder.bin",
            "Library/Application Support/Firefox/Profiles/sample/placeholder.bin",
            "Library/Safari/placeholder.bin",
            "Library/Keychains/placeholder.bin",
            "nested/Login Data-wal",
            "nested/Network/Cookies",
            "nested/logins.json",
            "nested/.env.local",
        ] {
            let path = root.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, &sample).unwrap();
        }
        fs::hard_link(root.join(".ssh/placeholder.bin"), root.join("ordinary/alias.bin")).unwrap();

        let direct = Finder::start(vec![Spec::Local(root.join("Library/Application Support/Google/Chrome/Default"))], Options::default());
        wait(&direct);
        assert_eq!(direct.status().places[0].error.as_deref(), Some(crate::safety::PRIVATE));
        assert_eq!(direct.status().read, 0);

        for exact in [false, true] {
            let finder = Finder::start(vec![Spec::Local(root.clone())], Options { exact, ..Options::default() });
            wait(&finder);
            let status = finder.status();
            assert_eq!((status.files, status.read, status.errors), (1, 0, 0));
        }
        // Two independent ordinary files still qualify, including a similar folder name.
        fs::create_dir(root.join(".ssh-backups")).unwrap();
        fs::write(root.join(".ssh-backups/second.bin"), &sample).unwrap();
        let finder = Finder::start(vec![Spec::Local(root.clone())], Options::default());
        wait(&finder);
        assert_eq!(finder.status().read, 2 * sample.len() as u64);
        let matches = finder.changes_since(&mut 0).unwrap();
        assert_eq!(matches[0].1[0].files.len(), 2);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn finds_duplicates_across_places() {
        let dir = crate::storage::test_dir().join(format!("sqd-dupes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["a/sub", "b", "c"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let big: Vec<u8> = (0..400_000u32).map(|i| (i * 7 % 251) as u8).collect();
        let mut big2 = big.clone();
        big2[200_000] ^= 1; // same size and ends, different middle
        let small = vec![5u8; 3000];
        std::fs::write(dir.join("a/IMG_1.HEIC"), &big).unwrap();
        std::fs::write(dir.join("b/IMG_1.HEIC"), &big).unwrap();
        std::fs::write(dir.join("c/copy.HEIC"), &big).unwrap();
        std::fs::write(dir.join("a/sub/other.HEIC"), &big2).unwrap();
        std::fs::write(dir.join("a/s1"), &small).unwrap();
        std::fs::write(dir.join("b/s2"), &small).unwrap();
        std::fs::write(dir.join("c/alone"), vec![1u8; 3000]).unwrap();
        std::fs::write(dir.join("c/s3"), &small).unwrap();
        std::fs::hard_link(dir.join("a/s1"), dir.join("c/hardlink")).unwrap();
        let specs = vec![Spec::Local(dir.join("a")), Spec::Local(dir.join("b")), Spec::Local(dir.join("c")), Spec::Local(dir.join("a/sub"))];
        let f = Finder::start(specs.clone(), Options { min_size: 1000, exact: false });
        wait(&f);
        let mut seen = 0;
        let mut groups: Vec<FoundGroup> = f.changes_since(&mut seen).unwrap().into_iter().flat_map(|(_, g)| g).collect();
        groups.sort_by_key(|g| g.size);
        assert_eq!(groups.len(), 2, "{groups:#?}");
        assert_eq!(groups[0].size, 3000);
        assert_eq!(groups[0].files.len(), 2);
        assert!(groups[0].files.iter().all(|f| f.path.ends_with("/s2") || f.path.ends_with("/s3")));
        assert_eq!(groups[1].size, 400_000);
        let names: Vec<&str> = groups[1].files.iter().map(|x| x.path.rsplit('/').next().unwrap()).collect();
        assert_eq!(names.len(), 3, "{names:?}");
        assert!(!names.contains(&"other.HEIC"));
        let st = f.status();
        assert!(st.done && !st.walking);
        assert_eq!(st.places.iter().filter(|p| p.error.is_some()).count(), 0);
        // exact mode finds the same
        let f = Finder::start(specs, Options { min_size: 1000, exact: true });
        wait(&f);
        let mut seen = 0;
        assert_eq!(f.changes_since(&mut seen).unwrap().into_iter().flat_map(|(_, g)| g).count(), 2);
        // nothing new since
        assert!(f.changes_since(&mut seen).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
