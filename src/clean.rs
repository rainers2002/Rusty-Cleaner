use crate::{platform::*, scan::*};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    path::{Component, Path},
    sync::atomic::Ordering::Relaxed,
    time::{SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::Storage::FileSystem::*;

fn validate(p: &Path, g: &Guard, allow_git_dev: bool) -> io::Result<()> {
    let k = key(p);
    if p.to_str().is_none()
        || !p.is_absolute()
        || p.components().count() < 4
        || !matches!(p.components().next(),Some(Component::Prefix(x)) if matches!(x.kind(),std::path::Prefix::Disk(_)))
        || k[2..].contains(':')
        || p.components().any(|c| matches!(c, Component::ParentDir))
        || g.blocked(&k)
    {
        return Err(io::Error::other("Protected path"));
    }
    for path in [
        "WINDIR",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramData",
        "PUBLIC",
    ] {
        if under(&k, &canonical_key(&var(path))) {
            return Err(io::Error::other("System folder"));
        }
    }
    if k.contains(r"\.git\")
        || [
            r"\windows\",
            r"\$recycle.bin\",
            r"\program files\",
            r"\program files (x86)\",
            r"\system volume information\",
            r"\.git\",
        ]
        .iter()
        .any(|s| k[2..].starts_with(s))
    {
        return Err(io::Error::other("Restricted folder"));
    }
    let mut inside_dev = false;
    for ancestor in p.ancestors().skip(1) {
        let meta = fs::symlink_metadata(ancestor)?;
        if !regular(&meta) || !meta.is_dir() {
            return Err(io::Error::other("Link or placeholder folder"));
        }
        if has_git(ancestor) && !(allow_git_dev && inside_dev) {
            return Err(io::Error::other("Protected Git project"));
        }
        if allow_git_dev && is_rebuildable_dev_dir(ancestor, g) {
            inside_dev = true;
        }
    }
    Ok(())
}
// Use a single locked file handle for identity checks and disposition.
// No recursive directory deletion and no command lines assembled from file names.
fn checked_file(s: &Stamp, g: &Guard, delete: bool, allow_git_dev: bool) -> io::Result<File> {
    validate(&s.path, g, allow_git_dev)?;
    let access = 0x80000000u32 | if delete { DELETE } else { 0 };
    let f = OpenOptions::new()
        .read(true)
        .access_mode(access)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(&s.path)?;
    if !s.matches(&f.metadata()?) {
        return Err(io::Error::other("Changed since scan"));
    }
    let mut buf = vec![0u16; 32768];
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    let h = f.as_raw_handle();
    let n = unsafe { GetFinalPathNameByHandleW(h, buf.as_mut_ptr(), buf.len() as u32, 0) } as usize;
    if n == 0 || n >= buf.len() || unsafe { GetFileInformationByHandle(h, &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    if info.dwFileAttributes & FILE_ATTRIBUTE_READONLY != 0 {
        return Err(io::Error::other("Read-only file"));
    }
    if info.dwFileAttributes & FILE_ATTRIBUTE_SYSTEM != 0 {
        return Err(io::Error::other("System file"));
    }
    if info.nNumberOfLinks != 1 {
        return Err(io::Error::other("Hard-linked file"));
    }
    let actual = key(Path::new(&strip_verbatim(&String::from_utf16_lossy(
        &buf[..n],
    ))));
    if actual != canonical_key(&s.path) {
        return Err(io::Error::other("Redirected path"));
    }
    Ok(f)
}
fn one(
    s: &Stamp,
    keep: Option<&Stamp>,
    g: &Guard,
    dry: bool,
    m: &Meter,
    allow_git_dev: bool,
) -> io::Result<()> {
    let source = checked_file(s, g, true, allow_git_dev)?;
    let survivor = keep
        .map(|other| checked_file(other, g, false, false))
        .transpose()?;
    if let Some(other) = &survivor
        && hash(&source, m)? != hash(other, m)?
    {
        return Err(io::Error::other("Copies no longer match"));
    }
    if !dry && !m.cancelled() {
        let mark = FILE_DISPOSITION_INFO { DeleteFile: true };
        if unsafe {
            SetFileInformationByHandle(
                source.as_raw_handle(),
                FileDispositionInfo,
                (&mark as *const FILE_DISPOSITION_INFO).cast(),
                size_of_val(&mark) as u32,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
    } else if m.cancelled() {
        return Err(io::Error::other("Cancelled"));
    }
    drop(source);
    drop(survivor);
    Ok(())
}
pub fn apply(
    rows: &mut [Item],
    cfg: &Settings,
    dry: bool,
    m: &Meter,
    log: &mut dyn Write,
) -> io::Result<String> {
    let g = Guard::new(cfg);
    let mut bytes = 0;
    let mut skipped = 0;
    let mut count = 0;
    let has_selected = rows
        .iter()
        .any(|r| r.selected && r.can_select() && matches!(r.action, Action::Files));
    let running = if has_selected {
        processes()?
    } else {
        std::collections::HashSet::new()
    };
    let mut cancelled = false;
    for row in rows.iter_mut().filter(|r| r.selected && r.can_select()) {
        if m.cancelled() {
            cancelled = true;
            break;
        }
        if !matches!(row.action, Action::Files) {
            continue;
        }
        let mut bad = 0;
        let blocker = row
            .blocker
            .split('|')
            .find(|n| !n.is_empty() && running.contains(*n));
        let row_key = canonical_key(&row.path);
        let allow_git_dev = row.category == "Developer" && is_rebuildable_dev_dir(&row.path, &g);
        let mut row_cancelled = false;
        for file in &row.files {
            if m.cancelled() {
                cancelled = true;
                row_cancelled = true;
                break;
            }
            let result = if let Some(name) = blocker {
                Err(io::Error::other(format!("Close {name} first")))
            } else if !under(&canonical_key(&file.path), &row_key) {
                Err(io::Error::other("Outside selection"))
            } else {
                one(file, row.keep.as_ref(), &g, dry, m, allow_git_dev)
            };
            let note = match result {
                Ok(()) => {
                    bytes += file.len;
                    count += 1;
                    if dry {
                        "Would remove".to_string()
                    } else {
                        "Removed".to_string()
                    }
                }
                Err(e) => {
                    bad += 1;
                    skipped += 1;
                    e.to_string()
                }
            };
            m.done.fetch_add(1, Relaxed);
            writeln!(
                log,
                "{}",
                serde_json::json!({"path":file.path.to_string_lossy(),"size":file.len,"result":note,"preview":dry})
            )?;
        }
        row.status = if row_cancelled {
            "Cancelled".into()
        } else if let Some(n) = blocker {
            format!("Close {n}")
        } else if bad > 0 {
            format!("{bad} skipped")
        } else if dry {
            "Verified".into()
        } else {
            "Removed".into()
        };
        if !dry && !row_cancelled {
            row.selected = false
        }
    }
    log.flush()?;
    let label = if cancelled {
        "Cancelled  ·  "
    } else if dry {
        "Preview  ·  Eligible "
    } else {
        "Removed "
    };
    Ok(format!(
        "{label}{} across {count} files   ·   {skipped} skipped",
        size(bytes)
    ))
}
pub fn run(rows: &mut [Item], cfg: &Settings, dry: bool, m: &Meter) -> io::Result<String> {
    let mut cfg = cfg.clone();
    cfg.protected.extend(Settings::load()?.protected);
    let dir = data().join("logs");
    fs::create_dir_all(&dir)?;
    let log_path = dir.join(format!(
        "{}-{}.jsonl",
        if dry { "preview" } else { "clean" },
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    let log = File::create_new(log_path)?;
    apply(rows, &cfg, dry, m, &mut io::BufWriter::new(log))
}
