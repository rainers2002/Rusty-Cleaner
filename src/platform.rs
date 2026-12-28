use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    env,
    ffi::{OsStr, OsString},
    fs, io,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Storage::FileSystem::*,
    System::{Com::*, Diagnostics::ToolHelp::*},
    UI::{Shell::*, WindowsAndMessaging::*},
};

pub fn wide(p: impl AsRef<OsStr>) -> Vec<u16> {
    p.as_ref().encode_wide().chain([0]).collect()
}
fn string(buf: &[u16]) -> OsString {
    OsString::from_wide(buf.split(|c| *c == 0).next().unwrap())
}
pub fn var(name: &str) -> PathBuf {
    env::var_os(name)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"?:\unavailable"))
}
pub fn data() -> PathBuf {
    var("LOCALAPPDATA").join("RustyCleaner")
}
pub fn key(p: &Path) -> String {
    p.to_string_lossy().to_lowercase().replace('/', "\\")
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
pub fn choose() -> Option<PathBuf> {
    unsafe {
        let hr = CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        let mut name = [0u16; 260];
        let title = wide("Select a folder");
        let info = BROWSEINFOW {
            pszDisplayName: name.as_mut_ptr(),
            lpszTitle: title.as_ptr(),
            ulFlags: 0x41,
            ..Default::default()
        };
        let id = SHBrowseForFolderW(&info);
        let ok = !id.is_null() && SHGetPathFromIDListW(id, name.as_mut_ptr()) != 0;
        CoTaskMemFree(id.cast());
        if hr >= 0 {
            CoUninitialize()
        }
        ok.then(|| PathBuf::from(string(&name)))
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
                let mut n = 0;
                while *ptr.add(n) != 0 {
                    n += 1
                }
                out[i] = PathBuf::from(OsString::from_wide(std::slice::from_raw_parts(ptr, n)));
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
    pub fn load() -> io::Result<Self> {
        for dir in [
            data(),
            var("LOCALAPPDATA").join("RustSift"),
            var("LOCALAPPDATA").join("DiskCleaner"),
        ] {
            let p = dir.join("settings.json");
            if p.try_exists()? {
                let s = fs::read_to_string(p)?;
                let cfg: Self = serde_json::from_str(s.trim_start_matches('\u{feff}'))?;
                if cfg.protected.iter().any(|p| !p.is_absolute())
                    || [cfg.min_mb, cfg.big_gb, cfg.dup_mb]
                        .iter()
                        .any(|v| *v == 0 || *v > 1000000)
                {
                    return Err(io::Error::other("Invalid settings"));
                }
                return Ok(cfg);
            }
        }
        Ok(Self::default())
    }
    pub fn save(&self) -> io::Result<()> {
        fs::create_dir_all(data())?;
        let temp = data().join(format!("settings-{}.tmp", std::process::id()));
        fs::write(&temp, serde_json::to_vec_pretty(self)?)?;
        fs::rename(temp, data().join("settings.json"))
    }
}
