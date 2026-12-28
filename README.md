# RustyCleaner

RustyCleaner is a portable Windows x64 disk scanner and selective cleanup utility. Version 2.0 replaces Disk Cleaner's PowerShell, WPF and C# implementation with Rust and Slint.

[Download RustyCleaner 2.1 for Windows x64](https://github.com/rainers2002/Rusty-Cleaner/releases/tag/2.1). Use the standalone executable or extract the ZIP first.

## First run

Launch **RustyCleaner.exe** and choose a drive or folder. **Start scan** reads the directory tree without removing files. The scan bar moves while discovering files. During duplicate comparison it shows progress through the known candidate bytes. **Space map** shows one level at a time. Select a folder to explore it, or use **Up**, **Root** and **Open folder**. Files stored directly in the current folder have their own row. Percentages use the current folder’s total. The values represent logical file sizes and can differ from the actual space reclaimed.

1. Add exclusions under **Protected**. RustyCleaner falls back to RustSift and then Disk Cleaner settings when no RustyCleaner settings exist.
2. Open **Cleanup** and click a row to inspect the reason and paths. **Select safe** adds the visible safe items to the current selection. Filters can hide selected rows. **Clear** clears all selections.
3. **Test run** rechecks the selection and writes a local per-file log. Review the log for large groups.
4. **Clean selected** opens a final confirmation. Removal is permanent and bypasses the Recycle Bin. Run another scan after cleanup.

## Scope and safeguards

- Finds GPU and browser caches, app caches, temporary files older than seven days, crash reports, package caches, some old app versions, developer dependencies and local AI model data.
- Offers Downloads of 10 MB or more (including subfolders) for review. Checks personal files for large files and full-content BLAKE3 duplicates using a fast parallel pre-hash stage. A surviving copy is checked again before removing a duplicate.
- Skips reparse points, offline files, protected folders and project files under Git (except rebuildable `node_modules` with `package.json` and `.venv`/`venv` with `pyvenv.cfg`, offered under **Your call**). The removal worker verifies the selected file against its scan snapshot and its final Windows handle path. Hard links, read-only files, changed files and locked files are skipped with distinct reasons in the log. RustyCleaner removes eligible files only and leaves empty folders behind.
- Windows, installed apps, Steam, Epic and Recycle Bin management use separate actions. System servicing and hibernation actions require administrator approval and are outside the file preview. Some third-party installers and game locations may be missing.
- RustyCleaner leaves browser credentials and personal browsing records in the browser's own controls. It omits the former direct Windows Installer cache deletion, update-service manipulation, app last-use tracking, automatic updater and in-app desktop shortcut creation.
- Settings and JSON Lines activity logs live under `%LOCALAPPDATA%\RustyCleaner`. Logs include file paths. Keep them private.

## Build on Windows

Install stable Rust with Cargo and a matching Windows linker. The tested host is x86_64-pc-windows-gnu with WinLibs POSIX MSVCRT. Make sure the WinLibs bin directory is on PATH so as.exe, dlltool.exe, gcc.exe and windres.exe resolve. Restart the terminal after installation.

```powershell
cargo fmt --check
cargo test --release --locked
cargo build --release --locked
.\target\release\RustyCleaner.exe --scan "$HOME\Downloads" | Out-String
```

The optional scan command returns JSON totals only. There is no CLI deletion command. The graphical executable is self-contained and does not require PowerShell or a Rust runtime on the destination computer.

## Project

See [LICENSE](LICENSE) for project licensing. RustyCleaner uses [Slint](https://slint.dev) with the [Slint royalty-free license](SLINT-LICENSE.md). The in-app About screen includes Slint attribution. Dependencies are pinned in Cargo.lock.

The Windows executable is unsigned. You can compare its SHA-256 hash with the checksum on the release page.
