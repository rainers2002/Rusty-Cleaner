use crate::{clean, platform::*, scan::*, ui::*};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::{
    cell::RefCell,
    fs,
    path::PathBuf,
    rc::Rc,
    sync::{
        Arc,
        atomic::Ordering::Relaxed,
        mpsc::{self, Receiver},
    },
    time::Duration,
};
enum Output {
    Scan(std::io::Result<Report>),
    Clean(Vec<Item>, std::io::Result<String>),
}
struct State {
    drives: Vec<PathBuf>,
    root: PathBuf,
    cfg: Settings,
    report: Report,
    trail: Vec<usize>,
    filters: Vec<String>,
    focus: usize,
    meter: Arc<Meter>,
    job: Option<Receiver<Output>>,
    valid: bool,
}
pub(crate) fn share(part: u64, total: u64) -> String {
    let pct = part as f64 * 100.0 / total.max(1) as f64;
    if part > 0 && pct < 0.1 {
        "<0.1%".into()
    } else if part < total && pct > 99.9 {
        ">99.9%".into()
    } else {
        format!("{pct:.1}%")
    }
}
fn strings(values: impl Iterator<Item = String>) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from(
        values.map(SharedString::from).collect::<Vec<_>>(),
    ))
}
fn dialog(ui: &App, mode: i32, title: &str, text: &str, button: &str) {
    ui.set_heading(title.into());
    ui.set_detail(text.into());
    ui.set_confirm(button.into());
    ui.set_modal(mode);
}
impl State {
    fn location(&self, ui: &App) {
        let (total, free) = capacity(&self.root);
        ui.set_location(
            if self.root.parent().is_none() {
                format!("Local drive  ({})", self.root.display())
            } else {
                self.root.display().to_string()
            }
            .into(),
        );
        ui.set_storage(format!("{} free  /  {} total", size(free), size(total)).into());
        ui.set_used(total.saturating_sub(free) as f32 / total.max(1) as f32)
    }
    fn reset(&mut self, ui: &App) {
        self.trail.clear();
        self.report = Report::default();
        ui.set_scanned(false);
        ui.set_query("".into());
        ui.set_filter(0);
        ui.set_status("Ready   ·   Nothing is removed during a scan.".into());
        self.location(ui);
        self.refresh(ui)
    }
    fn visible(&self, ui: &App, r: &Item) -> bool {
        let q = ui.get_query().to_lowercase();
        (ui.get_filter() == 0
            || self
                .filters
                .get(ui.get_filter() as usize)
                .is_some_and(|s| s == r.category))
            && (q.is_empty() || r.title.to_lowercase().contains(&q) || key(&r.path).contains(&q))
    }
    fn refresh(&self, ui: &App) {
        let mut rows = vec![];
        let mut count = 0;
        let mut total = 0;
        match ui.get_page() {
            0 => {
                for (id, r) in self.report.rows.iter().enumerate() {
                    if r.selected {
                        count += 1;
                        total += r.bytes
                    }
                    if !self.visible(ui, r) {
                        continue;
                    }
                    rows.push(Entry {
                        id: id as i32,
                        title: r.title.clone().into(),
                        sub: format!("{}   ·   {}", r.category, r.path.display()).into(),
                        amount: if r.bytes == 0 {
                            "—".into()
                        } else {
                            size(r.bytes).into()
                        },
                        tag: if r.status.is_empty() {
                            r.risk.text().into()
                        } else {
                            r.status.clone().into()
                        },
                        risk: if r.can_select() { r.risk as i32 } else { 3 },
                        checked: r.selected,
                        ..Default::default()
                    });
                }
                ui.set_summary(
                    format!(
                        "{} items   ·   {} files scanned   ·   {} paths skipped",
                        rows.len(),
                        self.report.seen,
                        self.report.skipped
                    )
                    .into(),
                );
            }
            1 => {
                let (node, path) = self.report.map.at(&self.root, &self.trail);
                ui.set_map_path(path.display().to_string().into());
                ui.set_below_root(!self.trail.is_empty());
                let ratio = |n: u64| n as f32 / node.bytes.max(1) as f32;
                for (id, child) in node.children.iter().enumerate() {
                    let fraction = ratio(child.bytes);
                    rows.push(Entry {
                        id: id as i32,
                        title: child.name.to_string_lossy().into_owned().into(),
                        sub: if child.children.is_empty() {
                            "Files only".into()
                        } else {
                            format!(
                                "{} subfolder{}",
                                child.children.len(),
                                if child.children.len() == 1 { "" } else { "s" }
                            )
                            .into()
                        },
                        amount: size(child.bytes).into(),
                        tag: format!("{}    ›", share(child.bytes, node.bytes)).into(),
                        fraction,
                        risk: 2,
                        ..Default::default()
                    });
                }
                if node.direct > 0 {
                    let fraction = ratio(node.direct);
                    let pos = node.children.partition_point(|c| c.bytes >= node.direct);
                    rows.insert(
                        pos,
                        Entry {
                            id: -1,
                            title: "Files in this folder".into(),
                            sub: "Open in File Explorer".into(),
                            amount: size(node.direct).into(),
                            tag: share(node.direct, node.bytes).into(),
                            fraction,
                            risk: 0,
                            ..Default::default()
                        },
                    );
                }
                ui.set_summary(
                    format!(
                        "{} total   ·   {}",
                        size(node.bytes),
                        if node.children.is_empty() {
                            "No subfolders with scanned files".to_string()
                        } else {
                            format!(
                                "{} folder{}   ·   Select a folder to see what’s inside.",
                                node.children.len(),
                                if node.children.len() == 1 { "" } else { "s" }
                            )
                        }
                    )
                    .into(),
                );
            }
            _ => {
                for (id, p) in self.cfg.protected.iter().enumerate() {
                    rows.push(Entry {
                        id: id as i32,
                        title: leaf(p).into(),
                        sub: p.display().to_string().into(),
                        tag: "Unprotect".into(),
                        risk: 1,
                        ..Default::default()
                    })
                }
            }
        }
        ui.set_rows(ModelRc::new(VecModel::from(rows)));
        ui.set_any(count > 0);
        ui.set_selection(format!("{count} selected   ·   {}", size(total)).into())
    }
    fn click(&mut self, ui: &App, id: usize, tick: bool) {
        if ui.get_busy() || ui.get_modal() != 0 {
            return;
        }
        self.focus = id;
        match ui.get_page() {
            0 => {
                if let Some(row) = self.report.rows.get_mut(id) {
                    if tick && row.can_select() {
                        row.selected = !row.selected;
                        self.refresh(ui);
                        return;
                    }
                    let mut detail = format!(
                        "{}   ·   {}\n\n{}\n\n{}",
                        row.category,
                        row.risk.text(),
                        row.reason,
                        row.path.display()
                    );
                    if !row.files.is_empty() {
                        detail.push_str(&format!(
                            "\n\n{} files   ·   {}\n",
                            row.files.len(),
                            size(row.bytes)
                        ));
                        for f in row.files.iter().take(100) {
                            detail.push_str(&format!("\n{}     {}", size(f.len), f.path.display()))
                        }
                        if row.files.len() > 100 {
                            detail.push_str(
                                "\nShowing the first 100 files. Test run logs include all paths.",
                            )
                        }
                    }
                    let button = match row.action {
                        Action::System(..) => "Request admin approval",
                        Action::Open(..) => "Open in Windows",
                        Action::Files if row.selected => "Deselect",
                        Action::Files if row.can_select() => "Select",
                        _ => "",
                    };
                    dialog(ui, 1, &row.title, &detail, button)
                }
            }
            1 => {
                let (node, path) = self.report.map.at(&self.root, &self.trail);
                if id < node.children.len() {
                    self.trail.push(id);
                    self.refresh(ui);
                } else if node.direct > 0 {
                    open_folder(ui, &path);
                }
            }
            _ => {
                if let Some(p) = self.cfg.protected.get(id) {
                    dialog(
                        ui,
                        3,
                        "Remove protection?",
                        &format!("Future scans can include this location.\n\n{}", p.display()),
                        "Unprotect",
                    )
                }
            }
        }
    }
    fn start(&mut self, ui: &App, preview: Option<bool>) {
        if !self.valid {
            dialog(
                ui,
                4,
                "Cannot load settings",
                "Check settings.json in the RustyCleaner, RustSift or DiskCleaner application data folder. Scanning is disabled until exclusions can be loaded.",
                "",
            );
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.job = Some(rx);
        self.meter = Arc::new(Meter::default());
        let meter = self.meter.clone();
        let cfg = self.cfg.clone();
        let root = self.root.clone();
        ui.set_busy(true);
        ui.set_scan_progress(-1.);
        ui.set_scan_phase("Discovering files".into());
        ui.set_scanning(preview.is_none());
        let mut rows = if preview.is_some() {
            std::mem::take(&mut self.report.rows)
        } else {
            vec![]
        };
        ui.set_status(
            if preview.is_none() {
                "Starting scan…"
            } else {
                "Rechecking selected files…"
            }
            .into(),
        );
        std::thread::spawn(move || {
            let result = if let Some(dry) = preview {
                let note = clean::run(&mut rows, &cfg, dry, &meter);
                Output::Clean(rows, note)
            } else {
                Output::Scan(scan(&root, &cfg, &meter))
            };
            let _ = tx.send(result);
        });
    }
    fn update(&mut self, ui: &App) {
        let Some(rx) = &self.job else { return };
        match rx.try_recv() {
            Ok(Output::Scan(Ok(report))) => {
                self.trail.clear();
                self.report = report;
                self.filters = self
                    .report
                    .rows
                    .iter()
                    .map(|r| r.category.to_string())
                    .collect();
                self.filters.sort();
                self.filters.dedup();
                self.filters.insert(0, "All categories".into());
                ui.set_filters(strings(self.filters.iter().cloned()));
                ui.set_filter(0);
                ui.set_query("".into());
                ui.set_scanned(true);
                ui.set_status("Scan complete   ·   Select a row to inspect its files. Select safe applies to visible results.".into());
            }
            Ok(Output::Scan(Err(e))) => ui.set_status(e.to_string().into()),
            Ok(Output::Clean(rows, result)) => {
                self.report.rows = rows;
                let note = result.unwrap_or_else(|e| format!("Stopped · {e}"));
                ui.set_status(note.clone().into());
                dialog(
                    ui,
                    4,
                    "Activity summary",
                    &format!(
                        "{note}\n\nActivity logs contain file-level results. Scan again to refresh the space map and estimates."
                    ),
                    "",
                )
            }
            Err(mpsc::TryRecvError::Empty) => {
                ui.set_status(
                    if ui.get_scanning() {
                        let m = &self.meter;
                        let total = m.compare_bytes.load(Relaxed);
                        let mut progress = -1.;
                        let phase = if m.cancelled() {
                            "Cancelling scan"
                        } else if m.finalizing.load(Relaxed) {
                            "Preparing results"
                        } else if m.hashing.load(Relaxed) {
                            if total > 0 {
                                progress = (m.compared.load(Relaxed) as f32 / total as f32).min(1.);
                            }
                            "Comparing duplicates"
                        } else {
                            "Discovering files"
                        };
                        ui.set_scan_phase(phase.into());
                        ui.set_scan_progress(progress);
                        if progress >= 0. {
                            format!(
                                "{} of {} compared   ·   {:.0}%",
                                size(m.compared.load(Relaxed).min(total)),
                                size(total),
                                100. * progress
                            )
                        } else {
                            format!(
                                "{} files   ·   {} scanned",
                                m.seen.load(Relaxed),
                                size(m.scanned_bytes.load(Relaxed))
                            )
                        }
                    } else {
                        format!(
                            "Checking selection   ·   {} files processed",
                            self.meter.done.load(Relaxed)
                        )
                    }
                    .into(),
                );
                return;
            }
            Err(_) => {
                ui.set_status("Worker stopped. Please scan again.".into());
                self.report = Report::default();
                ui.set_scanned(false)
            }
        }
        self.job = None;
        ui.set_scanning(false);
        ui.set_busy(false);
        self.location(ui);
        self.refresh(ui);
    }
    fn save(&mut self, ui: &App, old: Settings) {
        if !self.valid || self.cfg.save().is_err() {
            self.cfg = old;
            ui.set_status("Settings could not be saved.".into())
        } else {
            self.reset(ui);
            ui.set_status("Exclusions updated. Scan again to refresh results.".into())
        }
    }
    fn action(&mut self, ui: &App, cmd: &str) {
        if ui.get_busy() {
            if cmd == "scan" && ui.get_scanning() {
                self.meter.cancel.store(true, Relaxed)
            }
            return;
        }
        if ui.get_modal() > 0 && !matches!(cmd, "show" | "confirm") {
            return;
        }
        match cmd {
            "map-up" => {
                self.trail.pop();
            }
            "map-root" => self.trail.clear(),
            "map-open" => {
                let (_, path) = self.report.map.at(&self.root, &self.trail);
                open_folder(ui, &path)
            }
            "scan" => self.start(ui, None),
            "folder" => {
                if let Some(p) = choose() {
                    self.root = p;
                    ui.set_drive(-1);
                    self.reset(ui)
                }
            }
            "add" => {
                if let Some(p) = choose()
                    && !self.cfg.protected.iter().any(|a| key(a) == key(&p))
                {
                    let old = self.cfg.clone();
                    self.cfg.protected.push(p);
                    self.save(ui, old);
                }
            }
            "about" => dialog(ui, 5, "RustyCleaner   /   2.0", "", ""),
            "logs" => {
                let p = data().join("logs");
                let _ = fs::create_dir_all(&p);
                open_folder(ui, &p)
            }
            "theme" => {
                if self.valid {
                    let dark = !ui.get_dark();
                    self.cfg.theme = if dark { "Dark" } else { "Light" }.into();
                    ui.set_dark(dark);
                    if self.cfg.save().is_err() {
                        ui.set_status("Could not save theme.".into())
                    }
                }
            }
            "safe" | "clear" => {
                let visible: Vec<_> = self
                    .report
                    .rows
                    .iter()
                    .map(|r| self.visible(ui, r))
                    .collect();
                for (r, show) in self.report.rows.iter_mut().zip(visible) {
                    if cmd == "clear" {
                        r.selected = false
                    } else if show && r.risk == Risk::Safe && r.can_select() {
                        r.selected = true
                    }
                }
            }
            "show" => {
                if let Some(r) = self.report.rows.get(self.focus) {
                    open_folder(ui, &r.path)
                }
            }
            "test" if ui.get_any() => self.start(ui, Some(true)),
            "clean" if ui.get_any() => {
                let mut text = format!(
                    "{}\n\nThis permanently removes files without using the Recycle Bin. Review all selected items, including any hidden by filters.\n",
                    ui.get_selection()
                );
                for r in self.report.rows.iter().filter(|r| r.selected) {
                    text.push_str(&format!(
                        "\n{}   ·   {}   ·   {} files\n{}\n",
                        r.title,
                        size(r.bytes),
                        r.files.len(),
                        r.path.display()
                    ))
                }
                dialog(
                    ui,
                    2,
                    "Permanently remove selected files?",
                    &text,
                    "Delete permanently",
                )
            }
            "confirm" => {
                let mode = ui.get_modal();
                ui.set_modal(0);
                match mode {
                    1 => {
                        if let Some(row) = self.report.rows.get_mut(self.focus) {
                            let ok = match &row.action {
                                Action::Files => {
                                    if row.can_select() {
                                        row.selected = !row.selected
                                    }
                                    true
                                }
                                Action::Open(url) => {
                                    if url == "cleanmgr.exe" {
                                        launch(var("WINDIR").join("System32").join(url), "", false)
                                    } else {
                                        launch(url, "", false)
                                    }
                                }
                                Action::System(exe, args) => {
                                    launch(var("WINDIR").join("System32").join(exe), args, true)
                                }
                            };
                            if !ok {
                                ui.set_status("Action cancelled or unavailable.".into())
                            }
                        }
                    }
                    2 if ui.get_any() => self.start(ui, Some(false)),
                    3 => {
                        let old = self.cfg.clone();
                        self.cfg.protected.remove(self.focus);
                        self.save(ui, old)
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        if !ui.get_busy() {
            self.refresh(ui)
        }
    }
}
fn open_folder(ui: &App, p: &std::path::Path) {
    let folder = if p.is_dir() {
        p
    } else {
        p.parent().unwrap_or(p)
    };
    if !folder.is_dir() || !launch(folder, "", false) {
        ui.set_status("Folder is unavailable.".into())
    }
}
pub fn run() -> Result<(), slint::PlatformError> {
    let ui = App::new()?;
    let drives = drives();
    let root = drives
        .first()
        .cloned()
        .unwrap_or_else(|| PathBuf::from(r"C:\"));
    ui.set_drives(strings(drives.iter().map(|d| d.display().to_string())));
    ui.set_drive(0);
    let settings = Settings::load();
    let valid = settings.is_ok();
    let cfg = settings.unwrap_or_default();
    ui.set_dark(cfg.theme != "Light");
    let mut state = State {
        root,
        drives,
        cfg,
        valid,
        report: Report::default(),
        trail: vec![],
        focus: 0,
        filters: vec![],
        meter: Arc::default(),
        job: None,
    };
    state.reset(&ui);
    if !valid {
        ui.set_status("Could not load folder exclusions. Check settings.json.".into())
    }
    let state = Rc::new(RefCell::new(state));
    macro_rules! callback{($name:ident,|$s:ident,$u:ident $(,$arg:ident)*|$body:block)=>{{
        let st=state.clone();let weak=ui.as_weak();
        ui.$name(move|$($arg),*|{if let Some($u)=weak.upgrade()&&let Ok(mut borrow)=st.try_borrow_mut(){let $s=&mut *borrow;$body}});
    }}}
    callback!(on_action, |s, u, cmd| { s.action(&u, &cmd) });
    callback!(on_click_row, |s, u, id, tick| {
        s.click(&u, id as usize, tick)
    });
    callback!(on_change_drive, |s, u, i| {
        if !u.get_busy()
            && let Some(p) = s.drives.get(i as usize)
        {
            s.root = p.clone();
            s.reset(&u)
        }
    });
    callback!(on_change_filter, |s, u, i| {
        u.set_filter(i);
        s.refresh(&u)
    });
    callback!(on_navigate, |s, u, i| {
        if !u.get_busy() && u.get_modal() == 0 {
            u.set_page(i);
            s.refresh(&u)
        }
    });
    let close = ui.as_weak();
    ui.window().on_close_requested(move || {
        if let Some(app) = close.upgrade()
            && app.get_busy()
            && !app.get_scanning()
        {
            app.set_status("Wait for the current operation to finish.".into());
            return slint::CloseRequestResponse::KeepWindowShown;
        }
        slint::CloseRequestResponse::HideWindow
    });
    let timer = slint::Timer::default();
    let weak = ui.as_weak();
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(150),
        move || {
            if let Some(ui) = weak.upgrade()
                && let Ok(mut st) = state.try_borrow_mut()
            {
                st.update(&ui)
            }
        },
    );
    ui.run()
}
