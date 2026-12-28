use crate::{platform::*, scan::*};
use Risk::*;
use std::{collections::HashSet, fs, path::Path};
use winreg::{RegKey, enums::*};

fn browser(k: &str, g: &Guard) -> Option<(&'static str, &'static str)> {
    for (base, folder, title, exe) in [
        (&g.local, r"google\chrome\user data", "Chrome", "chrome"),
        (&g.local, r"microsoft\edge\user data", "Edge", "msedge"),
        (
            &g.local,
            r"bravesoftware\brave-browser\user data",
            "Brave",
            "brave",
        ),
        (&g.local, r"vivaldi\user data", "Vivaldi", "vivaldi"),
        (&g.local, r"opera software\opera stable", "Opera", "opera"),
        (
            &g.local,
            r"opera software\opera gx stable",
            "Opera GX",
            "opera",
        ),
        (&g.roaming, r"opera software\opera stable", "Opera", "opera"),
        (
            &g.roaming,
            r"opera software\opera gx stable",
            "Opera GX",
            "opera",
        ),
        (&g.local, r"mozilla\firefox\profiles", "Firefox", "firefox"),
        (
            &g.roaming,
            r"mozilla\firefox\profiles",
            "Firefox",
            "firefox",
        ),
    ] {
        if under(k, &format!(r"{base}\{folder}")) {
            return Some((title, exe));
        }
    }
    None
}
fn game(p: &Path) -> Item {
    let dir = p.parent().unwrap().parent().unwrap();
    let mut row = Item::new(
        "Games",
        format!("{} · Steam", leaf(p)),
        Manage,
        "Check installed games and leftover folders in Steam before uninstalling.",
        p,
    )
    .managed("steam://open/games", 0);
    if let Ok(entries) = fs::read_dir(dir) {
        for e in entries.flatten() {
            let path = e.path();
            let n = leaf(&path);
            if !n.starts_with("appmanifest_")
                || !n.ends_with(".acf")
                || !e.file_type().is_ok_and(|t| t.is_file())
                || !e.metadata().is_ok_and(|m| m.len() < 2 * MB)
            {
                continue;
            }
            let Ok(text) = fs::read_to_string(path) else {
                continue;
            };
            let field = |key: &str| {
                text.lines()
                    .find(|line| line.trim_start().starts_with(&format!("\"{key}\"")))
                    .and_then(|line| line.split('"').nth(3))
            };
            if field("installdir").is_some_and(|s| s.eq_ignore_ascii_case(&leaf(p)))
                && let Some(id) = field("appid").and_then(|v| v.parse::<u32>().ok())
            {
                row.title = format!("{} · Steam", field("name").unwrap_or("Game"));
                row.reason="Opens Steam’s uninstall dialog. Confirm the game and check local saves in Steam.".into();
                row.action = Action::Open(format!("steam://uninstall/{id}"));
                break;
            }
        }
    }
    row
}
pub fn folder(p: &Path, k: &str, g: &Guard) -> Option<Item> {
    let name = leaf(p).to_lowercase();
    let parent = p.parent()?;
    if parent.ends_with(r"steamapps\common") || key(parent).ends_with(r"\steamapps\common") {
        return Some(game(p));
    }
    if key(parent).ends_with(r"\epic games") {
        return Some(
            Item::new(
                "Games",
                format!("{} · Epic", leaf(p)),
                Manage,
                "Use the library menu to uninstall or verify this game.",
                p,
            )
            .managed("com.epicgames.launcher://library", 0),
        );
    }
    if k.contains(r"\$recycle.bin\") && name.starts_with("$r") && leaf(parent).starts_with("S-1-") {
        return Some(recycle(p, 0));
    }
    let in_app = under(k, &g.local)
        || under(k, &g.roaming)
        || under(k, &format!(r"{}\appdata\locallow", g.home));
    if in_app {
        let rel = k.strip_prefix(&g.local).unwrap_or("");
        if matches!(
            rel,
            r"\nvidia\dxcache"
                | r"\nvidia\glcache"
                | r"\d3dscache"
                | r"\amd\dxcache"
                | r"\amd\dxccache"
                | r"\amd\glcache"
                | r"\intel\shadercache"
        ) || [
            r"\appdata\locallow\nvidia\dxcache",
            r"\appdata\locallow\nvidia\perdriverversion\dxcache",
            r"\appdata\locallow\intel\shadercache",
        ]
        .iter()
        .any(|suffix| k == format!("{}{suffix}", g.home))
        {
            return Some(Item::new(
                "Caches",
                format!("{} · {}", leaf(parent), leaf(p)),
                Safe,
                "Compiled graphics shaders. Games rebuild these on launch and may stutter briefly.",
                p,
            ));
        }
        if matches!(rel, r"\crashdumps" | r"\microsoft\windows\wer") {
            return Some(Item::new(
                "Caches",
                "Crash reports",
                Check,
                "Keep these reports if you are investigating an application crash.",
                p,
            ));
        }
        let package = match rel {
            r"\npm-cache" => Some(("npm", "node")),
            r"\pip\cache" => Some(("pip", "python|pythonw")),
            r"\uv\cache" => Some(("uv", "uv")),
            r"\yarn\cache" => Some(("Yarn", "node")),
            r"\nuget\v3-cache" => Some(("NuGet", "dotnet")),
            r"\go-build" => Some(("Go", "go")),
            r"\ms-playwright" => Some(("Playwright", "node")),
            _ => None,
        };
        if let Some((title, exe)) = package {
            return Some(Item::new("Developer",format!("{title} cache"),if title=="Playwright"{Check}else{Safe},"Downloaded packages or generated build files. The next build may need a network connection.",p).block(exe));
        }
        if matches!(
            &*name,
            "cache"
                | "cache2"
                | "code cache"
                | "gpucache"
                | "grshadercache"
                | "shadercache"
                | "dawncache"
                | "dawngraphitecache"
                | "dawnwebgpucache"
                | "component_crx_cache"
                | "htmlcache"
                | "cachestorage"
        ) {
            if let Some((title, exe)) = browser(k, g) {
                return Some(Item::new("Browsers",format!("{title} · {}",leaf(p)),if name=="cachestorage"{Check}else{Safe},"Cached browser resources. Close the browser first. Offline web apps may need to download data again.",p).block(exe));
            }
            if !k.contains(r"\node_modules\")
                && (p.join("Cache_Data").is_dir()
                    || p.join("js").is_dir()
                    || ["GPUCache", "Code Cache", "Local Storage", "Network"]
                        .iter()
                        .any(|n| !n.eq_ignore_ascii_case(&name) && parent.join(n).is_dir()))
            {
                let app = k
                    .strip_prefix(&g.local)
                    .or_else(|| k.strip_prefix(&g.roaming))
                    .unwrap_or("")
                    .trim_start_matches('\\')
                    .split('\\')
                    .next()
                    .unwrap_or("");
                let exe = match app {
                    "epicgameslauncher" => "epicgameslauncher",
                    "discord" => "discord|discordcanary|discordptb",
                    "spotify" => "spotify",
                    "code" => "code|code - insiders",
                    "cursor" => "cursor",
                    "obsidian" => "obsidian",
                    "notion" => "notion",
                    "postman" => "postman",
                    "telegram desktop" => "telegram",
                    "microsoft" => "teams|ms-teams",
                    "antigravity" => "antigravity",
                    "slack" => "slack",
                    "steam" => "steam",
                    _ => "",
                };
                return Some(Item::new("Caches",format!("{} · {}",leaf(parent),leaf(p)),Check,"Application web cache. Close the app and check this path before removing its cached files.",p).block(exe));
            }
        }
        if name.starts_with("app-") && parent.parent().is_some_and(|x| canonical_key(x) == g.local)
        {
            let ver = |s: &str| {
                s.to_lowercase()
                    .strip_prefix("app-")?
                    .split('.')
                    .map(|v| v.parse::<u32>().ok())
                    .collect::<Option<Vec<_>>>()
            };
            if let Some(version) = ver(&name)
                && fs::read_dir(parent).ok()?.flatten().any(|d| {
                    d.metadata().is_ok_and(|m| regular(&m) && m.is_dir())
                        && ver(&leaf(&d.path())).is_some_and(|v| v > version)
                })
            {
                return Some(Item::new("Leftovers",format!("{} · {}",leaf(parent),leaf(p)),Check,"A newer version folder exists. Verify this version is unused before removing its files.",p).block(leaf(parent).to_lowercase()));
            }
        }
    }
    let rel = k.strip_prefix(&g.home).unwrap_or("");
    if matches!(rel, r"\.gradle\caches" | r"\.cache\puppeteer") {
        return Some(
            Item::new(
                "Developer",
                leaf(parent),
                Check,
                "Build dependencies or test browsers. Reinstall them before working offline.",
                p,
            )
            .block(if rel.contains("gradle") {
                "java"
            } else {
                "node"
            }),
        );
    }
    if rel == r"\.ollama\models"
        || (rel.starts_with(r"\.lmstudio\models\") && rel.matches('\\').count() == 4)
        || (rel.starts_with(r"\.cache\lm-studio\models\") && rel.matches('\\').count() == 5)
        || (name.starts_with("models--") && k.contains(r"\huggingface\hub\"))
    {
        return Some(Item::new("AI models",if rel.contains("ollama"){"Ollama · all models".into()}else{leaf(p)},Review,"Local model data. Removing these files requires downloading the model again. Check for custom weights first.",p).block("ollama|ollama app|lm studio|python|pythonw"));
    }
    if is_rebuildable_dev_dir(p, g) {
        return Some(Item::new("Developer",format!("{} · {}",leaf(parent),name),Review,"Local dependencies. Rebuild from the project manifest after removal. Custom changes inside this folder will be lost.",p).block("node|python|pythonw"));
    }
    None
}
fn recycle(p: &Path, len: u64) -> Item {
    Item::new("Recycle Bin",leaf(p),Manage,"Open the Recycle Bin to see the original location, restore the item or remove it permanently.",p).managed("shell:RecycleBinFolder",len)
}
pub fn special_file(p: &Path, m: &fs::Metadata, g: &Guard) -> Option<Item> {
    if m.len() < MB {
        return None;
    }
    let n = leaf(p).to_lowercase();
    if n.starts_with("$r") && key(p).contains(r"\$recycle.bin\") {
        return Some(recycle(p, m.len()));
    }
    if n == "installer.exe"
        && p.parent().is_some_and(|d| {
            leaf(d).to_lowercase().ends_with("-updater")
                && d.parent().is_some_and(|a| canonical_key(a) == g.local)
        })
    {
        return Some(
            Item::new(
                "Leftovers",
                "Cached updater installer",
                Check,
                "Keep this installer if an update is in progress.",
                p,
            )
            .with(vec![Stamp::from(p.to_owned(), m)]),
        );
    }
    None
}
pub fn system(root: &Path, rows: &mut Vec<Item>) {
    let drive = key(root);
    let system = key(&var("WINDIR")).starts_with(&drive);
    let mut seen = HashSet::new();
    for (hive, path) in [
        (
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        ),
        (
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
        ),
        (
            HKEY_CURRENT_USER,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        ),
    ] {
        let Ok(base) = RegKey::predef(hive).open_subkey(path) else {
            continue;
        };
        for id in base.enum_keys().flatten() {
            let Ok(k) = base.open_subkey(id) else {
                continue;
            };
            let Ok(name) = k.get_value::<String, _>("DisplayName") else {
                continue;
            };
            let location = k
                .get_value::<String, _>("InstallLocation")
                .unwrap_or_default();
            let loc_norm = key(Path::new(location.trim_matches('"')));
            if !(if location.is_empty() {
                system
            } else {
                loc_norm.starts_with(&drive)
            }) || k.get_value::<u32, _>("SystemComponent").ok() == Some(1)
                || k.get_value::<String, _>("UninstallString").is_err()
            {
                continue;
            }
            let bytes = k.get_value::<u32, _>("EstimatedSize").unwrap_or(0) as u64 * 1024;
            if bytes >= 300 * MB && seen.insert(name.clone()) {
                rows.push(Item::new("Programs",name,Manage,"Estimated installed size. Use Windows Installed apps to modify or uninstall this program.",if location.is_empty(){root}else{Path::new(location.trim_matches('"'))}).managed("ms-settings:appsfeatures",bytes))
            }
        }
    }
    if !system {
        return;
    }
    for (title, url, reason) in [
        (
            "Temporary files & updates",
            "ms-settings:storagesense",
            "Review Windows Update downloads, previous installations, system dumps and temporary files in Storage settings.",
        ),
        (
            "Windows Disk Cleanup",
            "cleanmgr.exe",
            "Choose system cleanup categories in Windows Disk Cleanup.",
        ),
    ] {
        rows.push(Item::new("Windows", title, Manage, reason, root).managed(url, 0))
    }
    for (title, exe, arg, reason) in [
        (
            "Component store cleanup",
            "dism.exe",
            "/Online /Cleanup-Image /StartComponentCleanup",
            "Windows removes superseded components. Allow servicing to finish before starting. Requires administrator approval.",
        ),
        (
            "Reduce hibernation file",
            "powercfg.exe",
            "/hibernate /type reduced",
            "Keeps Fast Startup but disables full hibernation. Requires administrator approval.",
        ),
        (
            "Disable hibernation",
            "powercfg.exe",
            "/hibernate off",
            "Turns off hibernation and Fast Startup. Requires administrator approval.",
        ),
    ] {
        let mut item = Item::new("Windows", title, Manage, reason, root);
        item.action = Action::System(exe, arg);
        rows.push(item)
    }
}
