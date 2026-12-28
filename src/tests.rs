use crate::{clean, platform::*, scan::*};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering::Relaxed},
};
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let d = std::env::temp_dir().join(format!(
            "rustycleaner-fixture-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Relaxed)
        ));
        fs::create_dir(&d).unwrap();
        Self(d)
    }
    fn put(&self, name: &str, bytes: &[u8]) -> Stamp {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, bytes).unwrap();
        Stamp::from(path.clone(), &fs::metadata(path).unwrap())
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn selected(s: Stamp) -> Item {
    let mut r = Item::new("Caches", "test", Risk::Safe, "test", &s.path).with(vec![s]);
    r.selected = true;
    r
}
fn perform(row: &mut Item, cfg: &Settings, dry: bool) {
    clean::apply(
        std::slice::from_mut(row),
        cfg,
        dry,
        &Meter::default(),
        &mut vec![],
    )
    .unwrap();
}
#[test]
fn preview_then_remove_only_selection() {
    let d = Fixture::new();
    let a = d.put("a.txt", b"delete");
    let b = d.put("b.txt", b"stay");
    let mut item = selected(a.clone());
    perform(&mut item, &Settings::default(), true);
    assert_eq!(item.status, "Verified");
    assert!(a.path.exists());
    perform(&mut item, &Settings::default(), false);
    assert!(!a.path.exists());
    assert!(b.path.exists())
}
#[test]
fn newly_created_files_survive() {
    let d = Fixture::new();
    let a = d.put("cache/first.txt", b"first");
    let mut row = selected(a.clone());
    row.path = d.0.join("cache");
    let new = d.put("cache/later.txt", b"later");
    perform(&mut row, &Settings::default(), false);
    assert!(!a.path.exists() && new.path.exists())
}
#[test]
fn changed_file_survives() {
    let d = Fixture::new();
    let f = d.put("file", b"old");
    let mut r = selected(f.clone());
    fs::write(&f.path, b"new contents").unwrap();
    perform(&mut r, &Settings::default(), false);
    assert!(f.path.exists());
    assert_eq!(r.status, "1 skipped")
}
#[test]
fn protection_is_recursive_and_component_aware() {
    let d = Fixture::new();
    let a = d.put("keep/a", b"safe");
    let b = d.put("keeper/b", b"remove");
    let cfg = Settings {
        protected: vec![d.0.join("KEEP")],
        ..Default::default()
    };
    perform(&mut selected(a.clone()), &cfg, false);
    perform(&mut selected(b.clone()), &cfg, false);
    assert!(a.path.exists());
    assert!(!b.path.exists())
}
#[test]
fn git_project_added_after_scan() {
    let d = Fixture::new();
    let a = d.put("project/deep/a", b"file");
    d.put("project/.git", b"gitdir");
    perform(&mut selected(a.clone()), &Settings::default(), false);
    assert!(a.path.exists())
}
#[test]
fn hard_links_are_kept() {
    let d = Fixture::new();
    let f = d.put("a", b"1");
    fs::hard_link(&f.path, d.0.join("b")).unwrap();
    perform(&mut selected(f.clone()), &Settings::default(), false);
    assert!(f.path.exists())
}
#[test]
fn duplicate_must_still_match() {
    let d = Fixture::new();
    let a = d.put("a", b"x");
    let b = d.put("b", b"y");
    let mut r = selected(a.clone());
    r.keep = Some(b);
    perform(&mut r, &Settings::default(), false);
    assert!(a.path.exists())
}
#[test]
fn duplicate_keeps_original() {
    let d = Fixture::new();
    let a = d.put("a", b"x");
    let b = d.put("b", b"x");
    let mut r = selected(a.clone());
    r.keep = Some(b.clone());
    perform(&mut r, &Settings::default(), false);
    assert!(!a.path.exists() && b.path.exists())
}
#[test]
fn running_process_blocks_removal() {
    let d = Fixture::new();
    let a = d.put("a", b"x");
    let mut r = selected(a.clone()).block(
        std::env::current_exe()
            .unwrap()
            .file_stem()
            .unwrap()
            .to_string_lossy()
            .to_lowercase(),
    );
    perform(&mut r, &Settings::default(), false);
    assert!(a.path.exists());
    assert!(r.status.starts_with("Close"))
}
#[test]
fn walk_and_exclude() {
    let d = Fixture::new();
    d.put("sub/a", b"123");
    d.put("sub/b", b"456");
    d.put("ignore/a", b"678");
    let cfg = Settings {
        protected: vec![d.0.join("ignore")],
        ..Default::default()
    };
    let result = scan(&d.0, &cfg, &Meter::default()).unwrap();
    assert_eq!(result.total, 6);
    assert_eq!(result.seen, 2);
    assert_eq!(result.skipped, 1)
}
#[test]
fn cancellation_is_read_only() {
    let d = Fixture::new();
    let m = Meter::default();
    m.cancel.store(true, Relaxed);
    assert!(scan(&d.0, &Settings::default(), &m).is_err())
}
#[test]
fn duplicate_groups_keep_one_and_reject_same_size_mismatch() {
    let d = Fixture::new();
    let bytes = vec![7u8; MB as usize];
    let a = d.put("a", &bytes);
    let b = d.put("b", &bytes);
    let c = d.put("c", &vec![8u8; MB as usize]);
    let cfg = Settings {
        dup_mb: 1,
        ..Default::default()
    };
    let rows = classify(
        vec![a, b, c.clone()],
        &cfg,
        &Guard::new(&cfg),
        &Meter::default(),
    );
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].category, "Duplicates");
    assert_ne!(rows[0].keep.as_ref().unwrap().path, rows[0].path);
    assert_ne!(rows[0].path, c.path);
}
#[test]
fn missing_original_blocks_duplicate_cleanup() {
    let d = Fixture::new();
    let a = d.put("a", b"data");
    let b = d.put("b", b"data");
    fs::remove_file(&b.path).unwrap();
    let mut r = selected(a.clone());
    r.keep = Some(b);
    perform(&mut r, &Settings::default(), false);
    assert!(a.path.exists())
}
#[test]
fn managed_actions_cannot_enter_cleanup() {
    let d = Fixture::new();
    let a = d.put("a", b"data");
    let mut r = selected(a.clone()).managed("ms-settings:appsfeatures", 1);
    perform(&mut r, &Settings::default(), false);
    assert!(a.path.exists())
}
#[test]
fn scope_change_is_rejected() {
    let d = Fixture::new();
    let a = d.put("a", b"data");
    let mut r = selected(a.clone());
    r.path = d.0.join("other");
    perform(&mut r, &Settings::default(), false);
    assert!(a.path.exists())
}
#[test]
fn locked_file_survives() {
    use std::os::windows::fs::OpenOptionsExt;
    let d = Fixture::new();
    let f = d.put("a", b"x");
    let handle = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&f.path)
        .unwrap();
    let mut r = selected(f.clone());
    perform(&mut r, &Settings::default(), false);
    drop(handle);
    assert!(f.path.exists());
    assert_eq!(r.status, "1 skipped")
}
#[test]
fn detects_shader_and_browser_rules() {
    let g = Guard::new(&Settings::default());
    for (name, cat) in [
        (r"NVIDIA\DXCache", "Caches"),
        (r"Google\Chrome\User Data\Default\Cache", "Browsers"),
        (r"pip\cache", "Developer"),
    ] {
        let p = Path::new(&g.local).join(name);
        let row = crate::rules::folder(&p, &key(&p), &g).unwrap();
        assert_eq!(row.category, cat);
        assert_eq!(row.risk, Risk::Safe);
        assert!(!row.selected);
    }
}

#[test]
fn map_shows_parent_and_child_on_different_levels() {
    let d = Fixture::new();
    d.put("Users/example/Documents/project/data", b"abcdef");
    let r = scan(&d.0, &Settings::default(), &Meter::default()).unwrap();
    assert_eq!(r.map.children.len(), 1);
    assert_eq!(r.map.children[0].name, "Users");
    let (parent, path) = r.map.at(&d.0, &[0]);
    assert_eq!(path, d.0.join("Users"));
    assert_eq!(parent.children.len(), 1);
    assert_eq!(parent.children[0].name, "example");
    assert_eq!(parent.bytes, 6);
    assert_eq!(parent.direct, 0);
    let (leaf, path) = r.map.at(&d.0, &[0, 0, 0, 0]);
    assert_eq!(path, d.0.join("Users/example/Documents/project"));
    assert_eq!(leaf.direct, 6);
    assert!(leaf.children.is_empty());
}
#[test]
fn equal_size_siblings_stay_visible_and_totals_reconcile() {
    let d = Fixture::new();
    d.put("A/file", b"1234");
    d.put("B/file", b"5678");
    d.put("loose", b"abc");
    let m = Meter::default();
    let r = scan(&d.0, &Settings::default(), &m).unwrap();
    assert_eq!(r.map.children.len(), 2);
    assert_eq!(r.map.direct, 3);
    assert_eq!(
        r.map.direct + r.map.children.iter().map(|n| n.bytes).sum::<u64>(),
        11
    );
    assert_eq!(m.scanned_bytes.load(Relaxed), r.total);
    assert!(m.finalizing.load(Relaxed));
}
#[test]
fn comparison_progress_only_counts_same_size_candidates() {
    let d = Fixture::new();
    let bytes = vec![42u8; MB as usize];
    let a = d.put("a", &bytes);
    let b = d.put("b", &bytes);
    let c = d.put("c", b"solo");
    let m = Meter::default();
    m.hashing.store(true, Relaxed);
    let cfg = Settings {
        dup_mb: 1,
        ..Default::default()
    };
    let _ = classify(vec![a, b, c], &cfg, &Guard::new(&cfg), &m);
    assert_eq!(m.compare_bytes.load(Relaxed), 2 * MB);
    assert_eq!(m.compared.load(Relaxed), 2 * MB);
}
#[test]
fn tiny_space_map_entries_remain_distinguishable() {
    use crate::controller::share;
    assert_eq!(share(1, 100000), "<0.1%");
    assert_eq!(share(99999, 100000), ">99.9%");
    assert_eq!(share(100000, 100000), "100.0%");
    assert_eq!(share(7, 20), "35.0%");
}
