use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let target = env::var("TARGET").unwrap_or_default();
    if !target.contains("windows") {
        return;
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    println!("cargo:rerun-if-changed=src/RustyCleaner.ico");
    fs::copy("src/RustyCleaner.ico", out.join("app.ico")).unwrap();
    let version = env!("CARGO_PKG_VERSION");
    let display = if env!("CARGO_PKG_VERSION_PATCH") == "0" {
        format!(
            "{}.{}",
            env!("CARGO_PKG_VERSION_MAJOR"),
            env!("CARGO_PKG_VERSION_MINOR")
        )
    } else {
        version.to_string()
    };
    let fields = version.replace('.', ",");
    let resources = format!(
        r#"1 ICON "app.ico"
1 VERSIONINFO
FILEVERSION {fields},0
PRODUCTVERSION {fields},0
FILEOS 0x40004
FILETYPE 0x1
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904B0"
        BEGIN
            VALUE "FileDescription", "RustyCleaner\0"
            VALUE "FileVersion", "{version}.0\0"
            VALUE "OriginalFilename", "RustyCleaner.exe\0"
            VALUE "ProductName", "RustyCleaner\0"
            VALUE "ProductVersion", "{display}\0"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x409, 1200
    END
END
"#
    );
    fs::write(out.join("app.rc"), resources).unwrap();
    if target.ends_with("windows-gnu") {
        let result = Command::new("windres")
            .args(["app.rc", "-O", "coff", "-o", "icon.o"])
            .current_dir(&out)
            .status();
        if result.is_ok_and(|s| s.success()) {
            println!("cargo:rustc-link-arg={}", out.join("icon.o").display());
        } else {
            println!(
                "cargo:warning=windres is unavailable. Building without the shell icon and version information."
            );
        }
    } else if target.ends_with("windows-msvc") {
        let result = Command::new("rc.exe")
            .args(["/nologo", "/fo", "icon.res", "app.rc"])
            .current_dir(&out)
            .status();
        if result.is_ok_and(|s| s.success()) {
            println!("cargo:rustc-link-arg={}", out.join("icon.res").display());
        } else {
            println!(
                "cargo:warning=rc.exe is unavailable. Building without the shell icon and version information."
            );
        }
    }
}
