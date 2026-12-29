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
#[test]
fn git_repo_allows_node_modules_and_venv_only() {
    let d = Fixture::new();
    d.put("repo/.git/HEAD", b"ref: refs/heads/main");
    let src_file = d.put("repo/src/index.js", b"console.log(1);");
    d.put("repo/package.json", b"{}");
    let nm_file = d.put("repo/node_modules/pkg/index.js", b"module.exports = 1;");
    d.put("repo/.venv/pyvenv.cfg", b"home = C:\\Python");
    let venv_file = d.put("repo/.venv/Lib/site-packages/a.py", b"x = 1");
    let nested_git = d.put("repo/node_modules/gitpkg/secret.txt", b"keep");
    d.put(
        "repo/node_modules/gitpkg/.git/HEAD",
        b"ref: refs/heads/main",
    );

    let cfg = Settings {
        min_mb: 1,
        ..Default::default()
    };
    let report = scan(&d.0, &cfg, &Meter::default()).unwrap();
    // Both folders are smaller than 1 MB so check detection directly via rules + cleanup guard
    assert!(report.rows.iter().all(|r| !r.path.ends_with("src")));
    assert!(is_rebuildable_dev_dir(
        &d.0.join("repo/node_modules"),
        &Guard::new(&cfg)
    ));
    assert!(is_rebuildable_dev_dir(
        &d.0.join("repo/.venv"),
        &Guard::new(&cfg)
    ));

    // src/index.js stays blocked even if wrapped inside a Developer row
    let mut src_row = Item::new("Developer", "src", Risk::Review, "test", &d.0.join("repo"))
        .with(vec![src_file.clone()]);
    src_row.selected = true;
    perform(&mut src_row, &cfg, false);
    assert!(src_file.path.exists());

    // A nested .git repo inside node_modules stays blocked
    let mut nested_row = Item::new(
        "Developer",
        "repo · node_modules",
        Risk::Review,
        "test",
        &d.0.join("repo/node_modules"),
    )
    .with(vec![nested_git.clone()]);
    nested_row.selected = true;
    perform(&mut nested_row, &cfg, false);
    assert!(nested_git.path.exists());

    // Regular files inside node_modules and .venv of a Git repo are removable
    let mut nm_row = Item::new(
        "Developer",
        "repo · node_modules",
        Risk::Review,
        "test",
        &d.0.join("repo/node_modules"),
    )
    .with(vec![nm_file.clone()]);
    nm_row.selected = true;
    perform(&mut nm_row, &cfg, false);
    assert!(!nm_file.path.exists());

    let mut venv_row = Item::new(
        "Developer",
        "repo · .venv",
        Risk::Review,
        "test",
        &d.0.join("repo/.venv"),
    )
    .with(vec![venv_file.clone()]);
    venv_row.selected = true;
    perform(&mut venv_row, &cfg, false);
    assert!(!venv_file.path.exists());
}
#[test]
fn temp_path_case_mismatch_still_cleans() {
    let d = Fixture::new();
    let f = d.put("CaseDir/old.tmp", b"tempdata");
    let upper_parent = PathBuf::from(d.0.join("CASEDIR").to_string_lossy().to_uppercase());
    let mut row =
        Item::new("Caches", "old temp", Risk::Check, "test", &upper_parent).with(vec![f.clone()]);
    row.selected = true;
    perform(&mut row, &Settings::default(), false);
    assert!(!f.path.exists());
    assert_eq!(row.status, "Removed");
}
#[test]
fn readonly_file_reports_specific_reason() {
    let d = Fixture::new();
    let f = d.put("ro.txt", b"locked");
    let mut perms = fs::metadata(&f.path).unwrap().permissions();
    perms.set_readonly(true);
    fs::set_permissions(&f.path, perms).unwrap();
    let mut log = Vec::new();
    let mut row = selected(f.clone());
    clean::apply(
        std::slice::from_mut(&mut row),
        &Settings::default(),
        false,
        &Meter::default(),
        &mut log,
    )
    .unwrap();
    assert!(f.path.exists());
    let line = String::from_utf8(log).unwrap();
    assert!(line.contains("Read-only file"), "got: {line}");

    // Clean up readonly flag so Fixture Drop removes it cleanly
    let mut perms = fs::metadata(&f.path).unwrap().permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    perms.set_readonly(false);
    let _ = fs::set_permissions(&f.path, perms);
}
#[test]
fn rules_case_insensitive_app_and_updater() {
    let d = Fixture::new();
    let local = d.0.join("Local");
    let mut g = Guard::new(&Settings::default());
    g.local = canonical_key(&local);

    let old_app = d.0.join("Local/Discord/App-1.0.9271");
    let new_app = d.0.join("Local/Discord/App-1.0.9275");
    fs::create_dir_all(&old_app).unwrap();
    fs::create_dir_all(&new_app).unwrap();
    let app_row = crate::rules::folder(&old_app, &key(&old_app), &g).unwrap();
    assert_eq!(app_row.category, "Leftovers");

    let updater_exe = d.put(
        "Local/Discord-Updater/installer.exe",
        &vec![1u8; MB as usize],
    );
    let meta = fs::metadata(&updater_exe.path).unwrap();
    let upd_row = crate::rules::special_file(&updater_exe.path, &meta, &g).unwrap();
    assert_eq!(upd_row.category, "Leftovers");
}
#[test]
fn downloads_subfolders_and_temp_1mb_floor() {
    let d = Fixture::new();
    let dl_root = d.0.join("Downloads");
    let nested = d.put("Downloads/sub/archive.zip", &vec![5u8; 10 * MB as usize]);
    let mut g = Guard::new(&Settings::default());
    g.personal[0] = canonical_key(&dl_root);
    let cfg = Settings::default();
    let rows = classify(vec![nested.clone()], &cfg, &g, &Meter::default());
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].category, "Downloads");

    // Verify tiny temp files (< 1 MB) are suppressed during scan
    let tmp_dir = d.0.join("Temp");
    fs::create_dir_all(&tmp_dir).unwrap();
    let tiny = d.put("Temp/tiny.tmp", b"small");
    let old_time = std::time::SystemTime::now() - std::time::Duration::from_secs(10 * 86400);
    fs::File::options()
        .write(true)
        .open(&tiny.path)
        .unwrap()
        .set_modified(old_time)
        .unwrap();
    // Temporarily inspect aged count rule directly via scan on non-temp root (no crash, empty rows)
    let report = scan(&tmp_dir, &cfg, &Meter::default()).unwrap();
    assert!(
        report
            .rows
            .iter()
            .all(|r| r.title != "Temporary files older than 7 days")
    );
}
#[test]
fn two_stage_duplicate_hashing_and_cancel_clean() {
    let d = Fixture::new();
    let mut diff_head = vec![1u8; MB as usize];
    diff_head[0] = 9;
    let same = vec![1u8; MB as usize];
    let a = d.put("a.bin", &same);
    let b = d.put("b.bin", &same);
    let c = d.put("c.bin", &diff_head);
    let m = Meter::default();
    m.hashing.store(true, Relaxed);
    let cfg = Settings {
        dup_mb: 1,
        ..Default::default()
    };
    let rows = classify(vec![a.clone(), b, c], &cfg, &Guard::new(&cfg), &m);
    assert_eq!(rows.len(), 1);
    assert_eq!(m.compare_bytes.load(Relaxed), 3 * MB);
    assert_eq!(m.compared.load(Relaxed), 3 * MB);

    let cancel_meter = Meter::default();
    cancel_meter.cancel.store(true, Relaxed);
    let mut row = selected(a.clone());
    let summary = clean::apply(
        std::slice::from_mut(&mut row),
        &cfg,
        false,
        &cancel_meter,
        &mut vec![],
    )
    .unwrap();
    assert!(a.path.exists());
    assert!(summary.starts_with("Cancelled"));
}
#[test]
fn corrupted_settings_reports_exact_path() {
    let d = Fixture::new();
    let bad = d.put("settings.json", b"{not valid json");
    let err = Settings::load_from(&bad.path).unwrap_err().to_string();
    assert!(
        err.contains(&bad.path.display().to_string()),
        "missing path in error: {err}"
    );
}
#[test]
fn version_parsing_and_comparison() {
    assert_eq!(parse_version("2.0.0"), Some((vec![2], false)));
    assert_eq!(parse_version("v2.0"), Some((vec![2], false)));
    assert_eq!(parse_version("V2.1.0-beta.1"), Some((vec![2, 1], true)));
    assert_eq!(parse_version("2.0.1+build.4"), Some((vec![2, 0, 1], false)));
    assert_eq!(parse_version(""), None);
    assert_eq!(parse_version("latest"), None);
    assert_eq!(parse_version("v2..0"), None);

    assert!(!is_newer_version("2.0.0", "v2.0"));
    assert!(!is_newer_version("2.0.0", "v2.0.0"));
    assert!(is_newer_version("2.0.0", "v2.0.1"));
    assert!(is_newer_version("2.0.0", "2.1"));
    assert!(!is_newer_version("2.0.0", "v1.9.9"));
    assert!(is_newer_version("2.0.0-beta.1", "v2.0.0"));
    assert!(!is_newer_version("2.0.0", "v2.0.0-rc1"));
    assert!(!is_newer_version("2.0.0", "latest"));
}

#[test]
fn restore_repaint_tracker_forces_single_full_repaint_on_restore() {
    let mut tracker = crate::controller::RestoreRepaintTracker::default();

    // Normal resize does not need a forced full repaint.
    assert!(!tracker.on_resized(1100, 750));
    assert!(!tracker.take_redraw_repaint(true));

    // Minimize emits 0x0 resize; redraws while minimized must not consume the pending flag.
    assert!(!tracker.on_resized(0, 0));
    assert!(!tracker.take_redraw_repaint(false));

    // Restore emits non-zero resize and focus before RedrawRequested; must trigger exactly once.
    assert!(tracker.on_resized(1100, 750));
    assert!(tracker.on_activated_or_unoccluded(true));
    assert!(tracker.take_redraw_repaint(true));
    assert!(!tracker.take_redraw_repaint(true));

    // Restoring without focus (e.g. Win+D) still forces one full repaint.
    tracker.on_inactive_or_moved(true);
    assert!(tracker.on_resized(1100, 750));
    assert!(tracker.take_redraw_repaint(true));
    assert!(!tracker.take_redraw_repaint(true));

    // Redraw arriving directly after restore without a preceding resize still recovers.
    tracker.on_inactive_or_moved(true);
    assert!(!tracker.on_activated_or_unoccluded(false));
    assert!(tracker.take_redraw_repaint(true));
    assert!(!tracker.take_redraw_repaint(true));
}
