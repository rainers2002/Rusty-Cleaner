<p align="center">
  <img src="src/mark.png" width="104" alt="">
</p>

<h1 align="center">RustyCleaner</h1>

<p align="center">
  <strong>See what’s filling your drive. Choose what goes.</strong><br>
  A portable disk scanner and cleanup tool for Windows x64, built with Rust and Slint.
</p>

<p align="center">
  <a href="https://github.com/rainers2002/Rusty-Cleaner/releases/latest/download/RustyCleaner.exe"><img alt="Download EXE for Windows x64" src="https://img.shields.io/badge/Windows_x64-Download_EXE-ff905c?style=for-the-badge&amp;labelColor=202632"></a>
  <a href="https://github.com/rainers2002/Rusty-Cleaner/releases/latest/download/RustyCleaner.zip"><img alt="Download portable ZIP" src="https://img.shields.io/badge/Portable_ZIP-303846?style=for-the-badge"></a>
</p>

<p align="center">
  <a href="https://github.com/rainers2002/Rusty-Cleaner/releases/latest">Release notes</a> ·
  <a href="https://github.com/rainers2002/Rusty-Cleaner/releases/latest/download/SHA256SUMS.txt">SHA-256 checksums</a> ·
  <a href="#quick-start">Quick start</a> ·
  <a href="#build-from-source">Build from source</a>
</p>

<table>
<tr>
<td width="33%" valign="top"><strong>Explore your drive</strong><br>Follow the largest folders in Space map. Each level shows only its immediate contents, so nested folders count once.</td>
<td width="33%" valign="top"><strong>Find duplicate files</strong><br>RustyCleaner compares file contents with BLAKE3, then checks the copy you’re keeping again before deletion.</td>
<td width="33%" valign="top"><strong>Preview cleanup</strong><br>Protect folders, inspect individual paths and run a test to see what would be removed.</td>
</tr>
</table>

![RustyCleaner in dark mode with drive usage, folder selection and the Start scan button](assets/rustycleaner-2.1.png)

## Quick start

Run [RustyCleaner.exe](https://github.com/rainers2002/Rusty-Cleaner/releases/latest/download/RustyCleaner.exe) directly or extract the ZIP first. No installation is required. The executable is unsigned. You can verify it against the [published checksums](https://github.com/rainers2002/Rusty-Cleaner/releases/latest/download/SHA256SUMS.txt).

1. **Set exclusions.** Open **Protected** and add folders you want to skip.
2. **Scan a drive or folder.** Choose **Start scan**. Scanning is read-only and you can cancel at any time.
3. **Review the results.** Explore **Space map** or open a **Cleanup** row to see the file paths and why they were flagged.
4. **Preview your selection.** Choose **Test run**, then review the per-file results in **Activity logs**.

> [!WARNING]
> **Clean selected** permanently deletes files after confirmation, bypassing the Recycle Bin. Filters can hide selected items. Use **Clear** to reset the entire selection if you’re unsure.

## What can I find?

| Category | What to look for |
| --- | --- |
| Caches and temporary files | Browser, GPU and app caches, crash reports and temporary files older than seven days |
| Downloads | Files of 10 MB or more, including files inside subfolders |
| Personal files | Large files and duplicates, even when their names differ |
| Development tools | Package caches, local AI models and rebuildable dependencies such as `node_modules` and Python virtual environments |

<details>
<summary><strong>How does RustyCleaner protect my files?</strong></summary>

RustyCleaner skips protected folders, offline files and reparse points. It skips files inside Git projects except for dependency folders marked **Your call**. These include `node_modules` with a corresponding `package.json` and `.venv` or `venv` with `pyvenv.cfg`.

Before deletion, RustyCleaner checks the file against its scan record and verifies the path through the open Windows file handle. It skips changed, locked, read-only and hard-linked files. Empty folders stay in place.

Windows servicing and hibernation controls are separate administrator actions outside the file preview. Browser history and saved passwords stay under the browser’s own controls.

</details>

<details>
<summary><strong>Why might the space I recover differ from the scan total?</strong></summary>

Space map shows logical file sizes. The space files occupy on disk can differ, and cleanup skips files that fail the final checks. Scan again after cleanup to see the updated totals.

</details>

<details>
<summary><strong>Where are settings and logs stored?</strong></summary>

RustyCleaner stores settings and activity logs in `%LOCALAPPDATA%\RustyCleaner`. The logs contain file paths. Remove personal details before sharing them.

</details>

## Build from source

On Windows, install stable [Rust](https://rustup.rs/) and Cargo. The tested toolchain is `x86_64-pc-windows-gnu` with WinLibs POSIX MSVCRT. Add the WinLibs `bin` directory to `PATH` so Cargo can find `as.exe`, `dlltool.exe`, `gcc.exe` and `windres.exe`.

```sh
cargo fmt --check
cargo test --release --locked
cargo build --release --locked
```

The build produces `target\release\RustyCleaner.exe`. To get a read-only JSON summary from a terminal, pass a folder to `--scan` while piping the output to a reader.

```bat
target\release\RustyCleaner.exe --scan "C:\Users\Public" | more
```

## License

RustyCleaner is [MIT licensed](LICENSE). The interface uses [Slint](https://slint.dev) under its [royalty-free license](SLINT-LICENSE.md).
