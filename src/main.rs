#![windows_subsystem = "windows"]
mod clean;
mod controller;
mod platform;
mod rules;
mod scan;
#[cfg(test)]
mod tests;
mod ui;
fn main() -> Result<(), slint::PlatformError> {
    if std::env::args_os().nth(1).is_some_and(|a| a == "--scan") {
        platform::attach_console();
        let result = std::env::args_os()
            .nth(2)
            .ok_or_else(|| std::io::Error::other("Expected a path"))
            .and_then(|path| {
                scan::scan(
                    std::path::Path::new(&path),
                    &platform::Settings::load()?,
                    &scan::Meter::default(),
                )
            });
        match result {
            Ok(r) => println!(
                "{}",
                serde_json::json!({"files":r.seen,"skipped":r.skipped,"bytes":r.total,"items":r.rows.len(),"selectable":r.rows.iter().filter(|x|x.can_select()).count()})
            ),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1)
            }
        }
        return Ok(());
    }
    controller::run()
}
