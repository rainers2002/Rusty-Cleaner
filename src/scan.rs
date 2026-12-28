use crate::platform::*;
use rayon::prelude::*;
use std::{
    collections::{HashMap, HashSet},
    fs::{self, Metadata},
    io::{self, Read},
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    time::SystemTime,
};
pub const MB: u64 = 1024 * 1024;
const PREFIX_BYTES: usize = 16 * 1024;
pub fn size(n: u64) -> String {
    let mut x = n as f64;
    for unit in ["B", "KB", "MB", "GB", "TB"] {
        if x < 1024.0 || unit == "TB" {
            return if x >= 100.0 || unit == "B" {
                format!("{x:.0} {unit}")
            } else {
                format!("{x:.1} {unit}")
            };
        }
        x /= 1024.;
    }
    unreachable!()
}
#[derive(Clone, Debug)]
pub struct Stamp {
    pub path: PathBuf,
    pub len: u64,
    pub modified: u64,
    pub created: u64,
}
impl Stamp {
    pub fn from(path: PathBuf, m: &Metadata) -> Self {
        Self {
            path,
            len: m.len(),
            modified: m.last_write_time(),
            created: m.creation_time(),
        }
    }
    pub fn matches(&self, m: &Metadata) -> bool {
        m.is_file()
            && regular(m)
            && m.len() == self.len
            && m.last_write_time() == self.modified
            && m.creation_time() == self.created
    }
}
pub fn regular(m: &Metadata) -> bool {
    m.file_attributes() & (0x400 | 0x1000 | 0x40000 | 0x400000) == 0
}
pub fn under(p: &str, parent: &str) -> bool {
    p == parent
        || p.strip_prefix(parent)
            .is_some_and(|s| parent.ends_with('\\') || s.starts_with('\\'))
}
pub struct Guard {
    pub excluded: Vec<String>,
    pub personal: Vec<String>,
    pub local: String,
    pub home: String,
    pub temp: String,
    pub roaming: String,
}
impl Guard {
    pub fn new(cfg: &Settings) -> Self {
        let mut dirs = cfg.protected.clone();
        let home = var("USERPROFILE");
        let local = var("LOCALAPPDATA");
        let roam = var("APPDATA");
        dirs.extend([
            data(),
            local.join("DiskCleaner"),
            local.join("RustSift"),
            home.join(".claude"),
            local.join("Claude-Data"),
            local.join("AnthropicClaude"),
            roam.join("Claude"),
            var("ProgramFiles").join("WindowsApps"),
        ]);
        if let Ok(p) = std::env::current_exe() {
            dirs.push(p)
        }
        let mut excluded = Vec::new();
        for p in dirs {
            excluded.push(key(&p));
            let ck = canonical_key(&p);
            if !excluded.contains(&ck) {
                excluded.push(ck);
            }
        }
        Self {
            excluded,
            personal: personal().iter().map(|p| canonical_key(p)).collect(),
            local: canonical_key(&local),
            home: canonical_key(&home),
            temp: canonical_key(&var("TEMP")),
            roaming: canonical_key(&roam),
        }
    }
    pub fn blocked(&self, k: &str) -> bool {
        self.excluded.iter().any(|e| under(k, e))
    }
    pub fn in_personal(&self, k: &str) -> bool {
        self.personal.iter().any(|e| under(k, e) && e != k)
    }
}
pub fn is_rebuildable_dev_dir(p: &Path, g: &Guard) -> bool {
    let k = canonical_key(p);
    let in_app = (under(&k, &g.local) && !under(&k, &g.temp))
        || under(&k, &g.roaming)
        || under(&k, &format!(r"{}\appdata\locallow", g.home));
    if in_app {
        return false;
    }
    let name = leaf(p).to_lowercase();
    (name == "node_modules" && p.parent().is_some_and(|d| d.join("package.json").is_file()))
        || (matches!(name.as_str(), ".venv" | "venv") && p.join("pyvenv.cfg").is_file())
}
#[derive(Default)]
pub struct Meter {
    pub seen: AtomicU64,
    pub skipped: AtomicU64,
    pub cancel: AtomicBool,
    pub hashing: AtomicBool,
    pub scanned_bytes: AtomicU64,
    pub compare_bytes: AtomicU64,
    pub compared: AtomicU64,
    pub finalizing: AtomicBool,
    pub done: AtomicU64,
}
impl Meter {
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Relaxed)
    }
}
#[derive(PartialEq, Eq, PartialOrd, Ord, Clone, Copy, Debug)]
pub enum Risk {
    Safe,
    Check,
    Review,
    Manage,
}
impl Risk {
    pub fn text(self) -> &'static str {
        match self {
            Self::Safe => "Safe",
            Self::Check => "Check first",
            Self::Review => "Your call",
            Self::Manage => "Manage",
        }
    }
}
#[derive(Clone, Debug)]
pub enum Action {
    Files,
    Open(String),
    System(&'static str, &'static str),
}
#[derive(Clone, Debug)]
pub struct Item {
    pub category: &'static str,
    pub title: String,
    pub risk: Risk,
    pub reason: String,
    pub path: PathBuf,
    pub bytes: u64,
    pub files: Vec<Stamp>,
    pub blocker: String,
    pub keep: Option<Stamp>,
    pub action: Action,
    pub selected: bool,
    pub status: String,
}
impl Item {
    pub fn new(
        cat: &'static str,
        title: impl Into<String>,
        risk: Risk,
        reason: impl Into<String>,
        p: &Path,
    ) -> Self {
        Self {
            category: cat,
            title: title.into(),
            risk,
            reason: reason.into(),
            path: p.to_owned(),
            bytes: 0,
            files: vec![],
            blocker: String::new(),
            keep: None,
            action: Action::Files,
            selected: false,
            status: String::new(),
        }
    }
    pub fn with(mut self, files: Vec<Stamp>) -> Self {
        self.bytes = files.iter().map(|f| f.len).sum();
        self.files = files;
        self
    }
    pub fn managed(mut self, url: impl Into<String>, bytes: u64) -> Self {
        self.action = Action::Open(url.into());
        self.bytes = bytes;
        self.risk = Risk::Manage;
        self
    }
    pub fn block(mut self, n: impl Into<String>) -> Self {
        self.blocker = n.into();
        self
    }
    pub fn can_select(&self) -> bool {
        self.risk != Risk::Manage && self.status != "Removed"
    }
}
// Each node owns only its immediate children. No subtree is counted twice
// on a single screen, even for chains such as Users / account / AppData.
#[derive(Default)]
pub struct MapNode {
    pub name: std::ffi::OsString,
    pub bytes: u64,
    pub direct: u64,
    pub children: Vec<MapNode>,
}
impl MapNode {
    pub fn at(&self, root: &Path, trail: &[usize]) -> (&Self, PathBuf) {
        let mut path = root.to_path_buf();
        let mut current = self;
        for &idx in trail {
            let Some(next) = current.children.get(idx) else {
                break;
            };
            current = next;
            path.push(&current.name);
        }
        (current, path)
    }
}
#[derive(Default)]
pub struct Report {
    pub rows: Vec<Item>,
    pub map: MapNode,
    pub total: u64,
    pub skipped: u64,
    pub seen: u64,
}
#[derive(Default)]
struct Branch {
    rows: Vec<Item>,
    files: Vec<Stamp>,
    personal: Vec<Stamp>,
    map: MapNode,
}
impl Branch {
    fn merge(&mut self, mut other: Self) {
        self.map.bytes += other.map.bytes;
        self.rows.append(&mut other.rows);
        self.files.append(&mut other.files);
        self.personal.append(&mut other.personal);
        if other.map.bytes > 0 {
            self.map.children.push(other.map)
        }
    }
}
pub fn has_git(path: &Path) -> bool {
    match fs::symlink_metadata(path.join(".git")) {
        Ok(_) => true,
        Err(e) => e.kind() != io::ErrorKind::NotFound,
    }
}
struct Walker<'a> {
    g: &'a Guard,
    m: &'a Meter,
    cfg: &'a Settings,
    scope: bool,
}
impl Walker<'_> {
    fn walk(&self, p: &Path, depth: usize, capture: bool, inside_project: bool) -> Branch {
        let mut out = Branch::default();
        if self.m.cancelled() {
            return out;
        }
        let k = key(p);
        if depth > 160
            || self.g.blocked(&k)
            || matches!(
                leaf(p).to_lowercase().as_str(),
                ".git" | "system volume information" | "recovery" | "boot" | "windowsapps"
            )
        {
            self.m.skipped.fetch_add(1, Relaxed);
            return out;
        }
        let Ok(list) = fs::read_dir(p) else {
            self.m.skipped.fetch_add(1, Relaxed);
            return out;
        };
        let mut folders = vec![];
        let mut files = vec![];
        let mut project = inside_project;
        for entry in list {
            if self.m.cancelled() {
                return out;
            }
            let Ok(e) = entry else {
                self.m.skipped.fetch_add(1, Relaxed);
                continue;
            };
            let Ok(meta) = e.metadata() else {
                self.m.skipped.fetch_add(1, Relaxed);
                continue;
            };
            if e.file_name().eq_ignore_ascii_case(".git") {
                project = true
            }
            if !regular(&meta) {
                self.m.skipped.fetch_add(1, Relaxed);
                continue;
            }
            if meta.is_dir() {
                folders.push(e.path())
            } else if meta.is_file() {
                self.m.seen.fetch_add(1, Relaxed);
                out.map.bytes += meta.len();
                if meta.len() > 0 && meta.file_attributes() & 4 == 0 {
                    files.push((e.path(), meta))
                }
            }
        }
        out.map.direct = out.map.bytes;
        self.m.scanned_bytes.fetch_add(out.map.direct, Relaxed);
        let dev_exception = !capture && p.parent().is_some() && is_rebuildable_dev_dir(p, self.g);
        let eligible = (!project || dev_exception) && !capture && p.parent().is_some();
        let mut rule = if eligible {
            crate::rules::folder(p, &k, self.g)
        } else {
            None
        };
        let collect = capture
            || rule
                .as_ref()
                .is_some_and(|i| matches!(i.action, Action::Files));
        let personal = self.g.in_personal(&k)
            || self.g.personal.contains(&k)
            || (self.scope
                && !under(&k, &format!(r"{}\appdata", self.g.home))
                && !k.contains(r"\$recycle.bin")
                && !k.contains(r"\steamapps\"));
        let tmp = under(&k, &self.g.temp);
        let mut old = vec![];
        for (file, meta) in files {
            if collect {
                if !self.g.blocked(&key(&file)) {
                    out.files.push(Stamp::from(file, &meta))
                }
            } else if !project {
                if tmp {
                    if meta
                        .modified()
                        .ok()
                        .and_then(|t| SystemTime::now().duration_since(t).ok())
                        .is_some_and(|d| d.as_secs() >= 7 * 86400)
                        && !self.g.blocked(&key(&file))
                    {
                        old.push(Stamp::from(file, &meta))
                    }
                } else if personal
                    && meta.len() >= (10 * MB).min(self.cfg.dup_mb * MB)
                    && !self.g.blocked(&key(&file))
                {
                    out.personal.push(Stamp::from(file, &meta));
                } else if let Some(item) = crate::rules::special_file(&file, &meta, self.g) {
                    out.rows.push(item)
                }
            }
        }
        if !old.is_empty() {
            out.rows.push(
                Item::new(
                    "Caches",
                    format!("Old temporary files · {}", leaf(p)),
                    Risk::Check,
                    "Temporary files unchanged for at least seven days. Check for unsaved work.",
                    p,
                )
                .with(old),
            )
        }
        let descend = |dir: &PathBuf| self.walk(dir, depth + 1, collect, project);
        if depth < 5 && folders.len() > 1 {
            for child in folders.par_iter().map(descend).collect::<Vec<_>>() {
                out.merge(child)
            }
        } else {
            for dir in folders {
                out.merge(descend(&dir))
            }
        }
        if let Some(mut item) = rule.take() {
            if item.risk == Risk::Manage {
                item.bytes = out.map.bytes
            } else {
                item = item.with(std::mem::take(&mut out.files))
            }
            let threshold = match item.category {
                "Browsers" | "Recycle Bin" => MB,
                "Games" | "Windows" => 1,
                _ => self.cfg.min_mb * MB,
            };
            if item.bytes >= threshold {
                out.rows.push(item)
            }
        }
        out.map.name = p.file_name().unwrap_or_default().into();
        out.map
            .children
            .sort_unstable_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.name.cmp(&b.name)));
        out
    }
}
pub fn hash(mut reader: impl Read, m: &Meter) -> io::Result<blake3::Hash> {
    let mut h = blake3::Hasher::new();
    let mut b = vec![0; 256 * 1024];
    loop {
        if m.cancelled() {
            return Err(io::Error::other("Cancelled"));
        }
        let n = reader.read(&mut b)?;
        if n == 0 {
            break;
        }
        h.update(&b[..n]);
        if m.hashing.load(Relaxed) {
            m.compared.fetch_add(n as u64, Relaxed);
        }
    }
    Ok(h.finalize())
}
fn hash_prefix(path: &Path, m: &Meter) -> io::Result<blake3::Hash> {
    if m.cancelled() {
        return Err(io::Error::other("Cancelled"));
    }
    let mut f = fs::File::open(path)?;
    let mut buf = [0u8; PREFIX_BYTES];
    let mut total = 0;
    while total < buf.len() {
        if m.cancelled() {
            return Err(io::Error::other("Cancelled"));
        }
        let n = f.read(&mut buf[total..])?;
        if n == 0 {
            break;
        }
        total += n;
    }
    Ok(blake3::hash(&buf[..total]))
}
fn hash_full_counted(s: &Stamp, m: &Meter) -> Option<blake3::Hash> {
    let mut reader = match fs::File::open(&s.path) {
        Ok(f) => f,
        Err(_) => {
            m.skipped.fetch_add(1, Relaxed);
            m.compared.fetch_add(s.len, Relaxed);
            return None;
        }
    };
    let mut h = blake3::Hasher::new();
    let mut b = vec![0; 256 * 1024];
    let mut local_read = 0u64;
    loop {
        if m.cancelled() {
            return None;
        }
        match reader.read(&mut b) {
            Ok(0) => break,
            Ok(n) => {
                h.update(&b[..n]);
                local_read += n as u64;
                if m.hashing.load(Relaxed) {
                    m.compared.fetch_add(n as u64, Relaxed);
                }
            }
            Err(_) => {
                m.skipped.fetch_add(1, Relaxed);
                if m.hashing.load(Relaxed) {
                    m.compared
                        .fetch_add(s.len.saturating_sub(local_read), Relaxed);
                }
                return None;
            }
        }
    }
    if m.hashing.load(Relaxed) && s.len > local_read {
        m.compared.fetch_add(s.len - local_read, Relaxed);
    }
    Some(h.finalize())
}
pub(crate) fn classify(mut files: Vec<Stamp>, cfg: &Settings, g: &Guard, m: &Meter) -> Vec<Item> {
    files.sort_by_key(|s| {
        let k = key(&s.path);
        (s.len, under(&k, &g.personal[0]), s.modified, k)
    });
    let mut out = vec![];
    let expected = files
        .chunk_by(|a, b| a.len == b.len)
        .filter(|g| g.len() > 1 && g[0].len >= cfg.dup_mb * MB)
        .map(|g| g[0].len * g.len() as u64)
        .sum();
    m.compare_bytes.store(expected, Relaxed);
    for group in files.chunk_by(|a, b| a.len == b.len) {
        if m.cancelled() {
            return vec![];
        }
        let compare = group.len() > 1 && group[0].len >= cfg.dup_mb * MB;
        let full_hashes: Vec<Option<blake3::Hash>> = if compare {
            // Stage 1: fast 16 KB prefix hash in parallel to reject non-duplicates cheaply.
            let prefixes: Vec<Option<blake3::Hash>> = group
                .par_iter()
                .map(|s| {
                    if m.cancelled() {
                        return None;
                    }
                    match hash_prefix(&s.path, m) {
                        Ok(h) => Some(h),
                        Err(_) => {
                            m.skipped.fetch_add(1, Relaxed);
                            m.compared.fetch_add(s.len, Relaxed);
                            None
                        }
                    }
                })
                .collect();
            if m.cancelled() {
                return vec![];
            }
            let mut freq = HashMap::<blake3::Hash, usize>::new();
            for h in prefixes.iter().flatten() {
                *freq.entry(*h).or_default() += 1;
            }
            // Stage 2: full-content BLAKE3 only for colliding prefixes, in parallel.
            group
                .par_iter()
                .zip(prefixes.par_iter())
                .map(|(s, p)| match p {
                    Some(ph) if freq.get(ph).copied().unwrap_or(0) > 1 => hash_full_counted(s, m),
                    Some(_) => {
                        if m.hashing.load(Relaxed) {
                            m.compared.fetch_add(s.len, Relaxed);
                        }
                        None
                    }
                    None => None,
                })
                .collect()
        } else {
            vec![None; group.len()]
        };
        if m.cancelled() {
            return vec![];
        }
        let mut kept = HashMap::<blake3::Hash, &Stamp>::new();
        let mut matched = HashSet::new();
        let base = out.len();
        for (s, digest_opt) in group.iter().zip(full_hashes) {
            if m.cancelled() {
                return vec![];
            }
            if let Some(digest) = digest_opt {
                if let Some(original) = kept.get(&digest) {
                    let mut row = Item::new(
                        "Duplicates",
                        leaf(&s.path),
                        Risk::Check,
                        format!(
                            "Same contents. RustyCleaner will verify both copies again and keep {}",
                            original.path.display()
                        ),
                        &s.path,
                    )
                    .with(vec![s.clone()]);
                    row.keep = Some((*original).clone());
                    matched.insert(original.path.clone());
                    out.push(row);
                    continue;
                } else {
                    kept.insert(digest, s);
                }
            }
            let k = key(&s.path);
            let download = under(&k, &g.personal[0]) && k != g.personal[0];
            if (download && s.len >= 10 * MB) || s.len >= cfg.big_gb * 1024 * MB {
                out.push(Item::new(if download{"Downloads"}else{"Large files"},leaf(&s.path),Risk::Review,"Personal file. Verify that you no longer need it before permanent removal.",&s.path).with(vec![s.clone()]))
            }
        }
        let unique = out.split_off(base);
        out.extend(
            unique
                .into_iter()
                .filter(|row| !matched.contains(&row.path)),
        );
    }
    out
}
pub fn scan(root: &Path, cfg: &Settings, m: &Meter) -> io::Result<Report> {
    if !root.is_absolute()
        || root
            .ancestors()
            .any(|a| fs::symlink_metadata(a).map_or(true, |x| !regular(&x) || !x.is_dir()))
    {
        return Err(io::Error::other(
            "Choose a local folder without links or cloud placeholders",
        ));
    }
    let g = Guard::new(cfg);
    if g.blocked(&key(root)) {
        return Err(io::Error::other("This folder is protected"));
    }
    let scope = root.components().count() >= 3
        && !under(&g.home, &key(root))
        && !under(&key(root), &g.local)
        && !under(&key(root), &g.roaming)
        && !["WINDIR", "ProgramFiles", "ProgramFiles(x86)", "ProgramData"]
            .iter()
            .any(|name| under(&key(root), &canonical_key(&var(name))));
    let w = Walker {
        g: &g,
        m,
        cfg,
        scope,
    };
    let project = root.ancestors().skip(1).any(has_git);
    let mut result = w.walk(root, 0, false, project);
    if m.cancelled() {
        return Err(io::Error::other("Scan cancelled"));
    }
    m.hashing.store(true, Relaxed);
    result.rows.extend(classify(result.personal, cfg, &g, m));
    m.finalizing.store(true, Relaxed);
    let mut aged = vec![];
    result.rows.retain_mut(|r| {
        if r.category == "Caches" && r.title.starts_with("Old temporary files · ") {
            aged.append(&mut r.files);
            false
        } else {
            true
        }
    });
    let aged_bytes: u64 = aged.iter().map(|f| f.len).sum();
    if aged_bytes >= MB {
        let raw_dir = if under(&canonical_key(root), &g.temp) {
            root.to_owned()
        } else {
            var("TEMP")
        };
        let dir = canonical_path(&raw_dir);
        result.rows.push(
            Item::new(
                "Caches",
                "Temporary files older than 7 days",
                Risk::Check,
                "Check for unsaved work before removing these files.",
                &dir,
            )
            .with(aged),
        );
    }
    if root.parent().is_none() {
        crate::rules::system(root, &mut result.rows)
    }
    if m.cancelled() {
        return Err(io::Error::other("Scan cancelled"));
    }

    result
        .rows
        .sort_by_key(|i| (i.risk, std::cmp::Reverse(i.bytes)));
    Ok(Report {
        rows: result.rows,
        total: result.map.bytes,
        map: result.map,
        skipped: m.skipped.load(Relaxed),
        seen: m.seen.load(Relaxed),
    })
}
