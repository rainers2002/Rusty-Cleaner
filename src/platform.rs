use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    env,
    ffi::{OsStr, OsString, c_void},
    fs, io,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Networking::WinHttp::*,
    Storage::FileSystem::*,
    System::{
        Com::*,
        Console::{ATTACH_PARENT_PROCESS, AttachConsole},
        Diagnostics::ToolHelp::*,
    },
    UI::{Shell::*, WindowsAndMessaging::*},
};

pub fn attach_console() {
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}
pub fn wide(p: impl AsRef<OsStr>) -> Vec<u16> {
    p.as_ref().encode_wide().chain([0]).collect()
}
fn string(buf: &[u16]) -> OsString {
    OsString::from_wide(buf.split(|c| *c == 0).next().unwrap())
}
unsafe fn ptr_to_os_string(ptr: *const u16) -> OsString {
    let mut n = 0;
    unsafe {
        while *ptr.add(n) != 0 {
            n += 1;
        }
        OsString::from_wide(std::slice::from_raw_parts(ptr, n))
    }
}
pub fn var(name: &str) -> PathBuf {
    env::var_os(name)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"?:\unavailable"))
}
pub fn data() -> PathBuf {
    var("LOCALAPPDATA").join("RustyCleaner")
}
pub fn strip_verbatim(p: &str) -> String {
    if let Some(rest) = p.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = p.strip_prefix(r"\\?\") {
        rest.to_owned()
    } else {
        p.to_owned()
    }
}
pub fn key(p: &Path) -> String {
    p.to_string_lossy().to_lowercase().replace('/', "\\")
}
pub fn canonical_path(p: &Path) -> PathBuf {
    match fs::canonicalize(p) {
        Ok(c) => PathBuf::from(strip_verbatim(&c.to_string_lossy())),
        Err(_) => p.to_owned(),
    }
}
pub fn canonical_key(p: &Path) -> String {
    key(&canonical_path(p))
}
pub fn leaf(p: &Path) -> String {
    p.file_name().unwrap_or_default().to_string_lossy().into()
}
pub fn drives() -> Vec<PathBuf> {
    let mask = unsafe { GetLogicalDrives() };
    (0..26)
        .filter(|n| mask & (1 << n) != 0)
        .map(|n| PathBuf::from(format!("{}:\\", (b'A' + n) as char)))
        .filter(|p| {
            matches!(unsafe { GetDriveTypeW(wide(p).as_ptr()) }, 2 | 3) && capacity(p).0 > 0
        })
        .collect()
}
pub fn capacity(p: &Path) -> (u64, u64) {
    let (mut total, mut free) = (0, 0);
    unsafe {
        GetDiskFreeSpaceExW(wide(p).as_ptr(), &mut free, &mut total, null_mut());
    }
    (total, free)
}
const IID_IFILE_DIALOG: windows_sys::core::GUID =
    windows_sys::core::GUID::from_u128(0x42f85136_db7e_439c_85f1_e4075d135fc8);

unsafe fn choose_modern(owner: HWND) -> Result<Option<PathBuf>, i32> {
    let mut dialog: *mut c_void = null_mut();
    let hr = unsafe {
        CoCreateInstance(
            &FileOpenDialog,
            null_mut(),
            CLSCTX_INPROC_SERVER,
            &IID_IFILE_DIALOG,
            &mut dialog,
        )
    };
    if hr < 0 || dialog.is_null() {
        return Err(hr);
    }
    let vtbl = unsafe { *(dialog as *const *const usize) };
    let release: unsafe extern "system" fn(*mut c_void) -> u32 =
        unsafe { std::mem::transmute(*vtbl.add(2)) };
    let show: unsafe extern "system" fn(*mut c_void, HWND) -> i32 =
        unsafe { std::mem::transmute(*vtbl.add(3)) };
    let set_options: unsafe extern "system" fn(*mut c_void, u32) -> i32 =
        unsafe { std::mem::transmute(*vtbl.add(9)) };
    let get_options: unsafe extern "system" fn(*mut c_void, *mut u32) -> i32 =
        unsafe { std::mem::transmute(*vtbl.add(10)) };
    let set_title: unsafe extern "system" fn(*mut c_void, *const u16) -> i32 =
        unsafe { std::mem::transmute(*vtbl.add(17)) };
    let get_result: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32 =
        unsafe { std::mem::transmute(*vtbl.add(20)) };

    let mut chosen = None;
    let mut opts = 0u32;
    let title = wide("Select a folder");
    let ok = unsafe { get_options(dialog, &mut opts) >= 0 }
        && unsafe {
            set_options(
                dialog,
                opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST,
            ) >= 0
        }
        && unsafe { set_title(dialog, title.as_ptr()) >= 0 }
        && unsafe { show(dialog, owner) >= 0 };
    if ok {
        let mut item: *mut c_void = null_mut();
        if unsafe { get_result(dialog, &mut item) >= 0 } && !item.is_null() {
            let ivtbl = unsafe { *(item as *const *const usize) };
            let item_release: unsafe extern "system" fn(*mut c_void) -> u32 =
                unsafe { std::mem::transmute(*ivtbl.add(2)) };
            let get_display_name: unsafe extern "system" fn(
                *mut c_void,
                i32,
                *mut *mut u16,
            ) -> i32 = unsafe { std::mem::transmute(*ivtbl.add(5)) };
            let mut ptr: *mut u16 = null_mut();
            if unsafe { get_display_name(item, SIGDN_FILESYSPATH, &mut ptr) >= 0 } && !ptr.is_null()
            {
                chosen = Some(PathBuf::from(unsafe { ptr_to_os_string(ptr) }));
                unsafe { CoTaskMemFree(ptr.cast()) };
            }
            unsafe { item_release(item) };
        }
    }
    unsafe { release(dialog) };
    Ok(chosen)
}
pub fn choose() -> Option<PathBuf> {
    unsafe {
        let hr = CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        let owner = GetForegroundWindow();
        let chosen = match choose_modern(owner) {
            Ok(result) => result,
            Err(_) => {
                let mut name = [0u16; 260];
                let title = wide("Select a folder");
                let info = BROWSEINFOW {
                    hwndOwner: owner,
                    pszDisplayName: name.as_mut_ptr(),
                    lpszTitle: title.as_ptr(),
                    ulFlags: 0x241,
                    ..Default::default()
                };
                let id = SHBrowseForFolderW(&info);
                let ok = !id.is_null() && SHGetPathFromIDListW(id, name.as_mut_ptr()) != 0;
                CoTaskMemFree(id.cast());
                ok.then(|| PathBuf::from(string(&name)))
            }
        };
        if hr >= 0 {
            CoUninitialize()
        }
        chosen
    }
}
pub fn launch(path: impl AsRef<OsStr>, args: &str, admin: bool) -> bool {
    unsafe {
        let op = wide(if admin { "runas" } else { "open" });
        let result = ShellExecuteW(
            null_mut(),
            op.as_ptr(),
            wide(path).as_ptr(),
            wide(args).as_ptr(),
            null(),
            SW_SHOWNORMAL,
        );
        result as isize > 32
    }
}
pub fn processes() -> io::Result<HashSet<String>> {
    unsafe {
        let h = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if h == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        let mut item = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut names = HashSet::new();
        if Process32FirstW(h, &mut item) != 0 {
            loop {
                names.insert(
                    string(&item.szExeFile)
                        .to_string_lossy()
                        .to_lowercase()
                        .trim_end_matches(".exe")
                        .to_owned(),
                );
                if Process32NextW(h, &mut item) == 0 {
                    break;
                }
            }
        }
        CloseHandle(h);
        if names.is_empty() {
            return Err(io::Error::other("Cannot check running apps"));
        }
        Ok(names)
    }
}
pub fn personal() -> Vec<PathBuf> {
    let home = var("USERPROFILE");
    let mut out: Vec<_> = [
        "Downloads",
        "Desktop",
        "Documents",
        "Pictures",
        "Music",
        "Videos",
    ]
    .iter()
    .map(|n| home.join(n))
    .collect();
    for (i, id) in [
        FOLDERID_Downloads,
        FOLDERID_Desktop,
        FOLDERID_Documents,
        FOLDERID_Pictures,
        FOLDERID_Music,
        FOLDERID_Videos,
    ]
    .iter()
    .enumerate()
    {
        unsafe {
            let mut ptr = null_mut();
            if SHGetKnownFolderPath(id, 0, null_mut(), &mut ptr) >= 0 {
                out[i] = PathBuf::from(ptr_to_os_string(ptr));
                CoTaskMemFree(ptr.cast())
            }
        }
    }
    out
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    #[serde(rename = "Protected")]
    pub protected: Vec<PathBuf>,
    #[serde(rename = "Theme")]
    pub theme: String,
    #[serde(rename = "MinMB")]
    pub min_mb: u64,
    #[serde(rename = "BigFileMinGB")]
    pub big_gb: u64,
    #[serde(rename = "DuplicateMinMB")]
    pub dup_mb: u64,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            protected: vec![],
            theme: "Dark".into(),
            min_mb: 50,
            big_gb: 1,
            dup_mb: 50,
        }
    }
}
impl Settings {
    pub fn load_from(path: &Path) -> io::Result<Self> {
        let s = fs::read_to_string(path)
            .map_err(|e| io::Error::other(format!("{} — {e}", path.display())))?;
        let cfg: Self = serde_json::from_str(s.trim_start_matches('\u{feff}'))
            .map_err(|e| io::Error::other(format!("{} — {e}", path.display())))?;
        if cfg.protected.iter().any(|p| !p.is_absolute())
            || [cfg.min_mb, cfg.big_gb, cfg.dup_mb]
                .iter()
                .any(|v| *v == 0 || *v > 1_000_000)
        {
            return Err(io::Error::other(format!(
                "Invalid protected path or threshold in {}",
                path.display()
            )));
        }
        Ok(cfg)
    }
    pub fn load() -> io::Result<Self> {
        for dir in [
            data(),
            var("LOCALAPPDATA").join("RustSift"),
            var("LOCALAPPDATA").join("DiskCleaner"),
        ] {
            let p = dir.join("settings.json");
            if p.try_exists()
                .map_err(|e| io::Error::other(format!("{} — {e}", p.display())))?
            {
                return Self::load_from(&p);
            }
        }
        Ok(Self::default())
    }
    pub fn save(&self) -> io::Result<()> {
        fs::create_dir_all(data())?;
        let temp = data().join(format!("settings-{}.tmp", std::process::id()));
        fs::write(&temp, serde_json::to_vec_pretty(self)?)?;
        if let Err(e) = fs::rename(&temp, data().join("settings.json")) {
            let _ = fs::remove_file(&temp);
            return Err(e);
        }
        Ok(())
    }
    pub fn reset() -> io::Result<Self> {
        let cfg = Self::default();
        cfg.save()?;
        Ok(cfg)
    }
}

pub const REPO_URL: &str = "https://github.com/rainers2002/Rusty-Cleaner";
pub const RELEASES_URL: &str = "https://github.com/rainers2002/Rusty-Cleaner/releases/latest";

#[derive(Clone, Debug)]
pub struct ReleaseInfo {
    pub tag: String,
    pub name: String,
    pub url: String,
    pub notes: String,
}

#[derive(Deserialize)]
struct GithubRelease {
    tag_name: String,
    name: Option<String>,
    html_url: Option<String>,
    body: Option<String>,
}

pub fn parse_version(raw: &str) -> Option<(Vec<u32>, bool)> {
    let s = raw.trim();
    let s = s
        .strip_prefix('v')
        .or_else(|| s.strip_prefix('V'))
        .unwrap_or(s);
    if s.is_empty() {
        return None;
    }
    let (base, prerelease) = match s.find(['-', '+']) {
        Some(idx) => {
            let (head, tail) = s.split_at(idx);
            let is_pre = tail.starts_with('-') && tail.len() > 1;
            (head, is_pre)
        }
        None => (s, false),
    };
    if base.is_empty() {
        return None;
    }
    let mut parts = Vec::new();
    for seg in base.split('.') {
        if seg.is_empty() || !seg.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        parts.push(seg.parse::<u32>().ok()?);
    }
    while parts.len() > 1 && parts.last() == Some(&0) {
        parts.pop();
    }
    Some((parts, prerelease))
}

pub fn is_newer_version(current: &str, latest: &str) -> bool {
    let (Some((cur, cur_pre)), Some((lat, lat_pre))) =
        (parse_version(current), parse_version(latest))
    else {
        return false;
    };
    match lat.cmp(&cur) {
        std::cmp::Ordering::Greater => true,
        std::cmp::Ordering::Less => false,
        std::cmp::Ordering::Equal => cur_pre && !lat_pre,
    }
}

struct WinHttpHandle(*mut c_void);
impl Drop for WinHttpHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                WinHttpCloseHandle(self.0);
            }
        }
    }
}

fn truncate_notes(raw: &str, max_chars: usize) -> String {
    let normalized = raw.replace("\r\n", "\n");
    let trimmed = normalized.trim();
    if trimmed.chars().count() <= max_chars {
        trimmed.to_string()
    } else {
        let cut: String = trimmed.chars().take(max_chars).collect();
        format!("{}…", cut.trim_end())
    }
}

pub fn latest_release() -> io::Result<ReleaseInfo> {
    let agent = wide(format!("RustyCleaner/{}", env!("CARGO_PKG_VERSION")));
    let mut raw_session = unsafe {
        WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        )
    };
    if raw_session.is_null() {
        raw_session = unsafe {
            WinHttpOpen(
                agent.as_ptr(),
                WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                null(),
                null(),
                0,
            )
        };
    }
    if raw_session.is_null() {
        return Err(io::Error::last_os_error());
    }
    let session = WinHttpHandle(raw_session);

    unsafe {
        WinHttpSetTimeouts(session.0, 5_000, 5_000, 5_000, 10_000);
    }

    let host = wide("api.github.com");
    let raw_connect =
        unsafe { WinHttpConnect(session.0, host.as_ptr(), INTERNET_DEFAULT_HTTPS_PORT, 0) };
    if raw_connect.is_null() {
        return Err(io::Error::last_os_error());
    }
    let connect = WinHttpHandle(raw_connect);

    let verb = wide("GET");
    let path = wide("/repos/rainers2002/Rusty-Cleaner/releases/latest");
    let raw_request = unsafe {
        WinHttpOpenRequest(
            connect.0,
            verb.as_ptr(),
            path.as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        )
    };
    if raw_request.is_null() {
        return Err(io::Error::last_os_error());
    }
    let request = WinHttpHandle(raw_request);

    let headers =
        wide("Accept: application/vnd.github+json\r\nX-GitHub-Api-Version: 2022-11-28\r\n");
    let hdr_len = (headers.len() - 1) as u32;
    let sent = unsafe { WinHttpSendRequest(request.0, headers.as_ptr(), hdr_len, null(), 0, 0, 0) };
    if sent == 0 {
        return Err(io::Error::last_os_error());
    }

    if unsafe { WinHttpReceiveResponse(request.0, null_mut()) } == 0 {
        return Err(io::Error::last_os_error());
    }

    let mut status: u32 = 0;
    let mut status_len: u32 = std::mem::size_of::<u32>() as u32;
    let ok = unsafe {
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&mut status as *mut u32).cast::<c_void>(),
            &mut status_len,
            null_mut(),
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    match status {
        200 => {}
        404 => {
            return Err(io::Error::other(
                "No published GitHub releases were found yet.",
            ));
        }
        403 | 429 => {
            return Err(io::Error::other(
                "GitHub API rate limit reached. Try again later or open the releases page.",
            ));
        }
        _ => {
            return Err(io::Error::other(format!("GitHub returned HTTP {status}.")));
        }
    }

    const MAX_BODY: usize = 256 * 1024;
    let mut body = Vec::new();
    loop {
        let mut avail: u32 = 0;
        if unsafe { WinHttpQueryDataAvailable(request.0, &mut avail) } == 0 {
            return Err(io::Error::last_os_error());
        }
        if avail == 0 {
            break;
        }
        let to_read = (avail as usize).min(MAX_BODY.saturating_sub(body.len()));
        if to_read == 0 {
            return Err(io::Error::other("GitHub response was unexpectedly large."));
        }
        let start = body.len();
        body.resize(start + to_read, 0);
        let mut read: u32 = 0;
        if unsafe {
            WinHttpReadData(
                request.0,
                body[start..].as_mut_ptr().cast::<c_void>(),
                to_read as u32,
                &mut read,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        body.truncate(start + read as usize);
        if read == 0 {
            break;
        }
    }

    let parsed: GithubRelease = serde_json::from_slice(&body)
        .map_err(|e| io::Error::other(format!("Invalid response from GitHub: {e}")))?;
    let url = parsed
        .html_url
        .filter(|u| u.starts_with("https://github.com/rainers2002/Rusty-Cleaner/"))
        .unwrap_or_else(|| RELEASES_URL.to_string());
    let name = parsed
        .name
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| parsed.tag_name.clone());
    let notes = parsed
        .body
        .as_deref()
        .map(|b| truncate_notes(b, 500))
        .unwrap_or_default();

    Ok(ReleaseInfo {
        tag: parsed.tag_name.trim().to_string(),
        name,
        url,
        notes,
    })
}
