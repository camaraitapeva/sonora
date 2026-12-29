#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> eframe::Result<()> {
    sonora::core::security::harden_process_environment();
    let paths = sonora::core::dependencies::AppPaths::discover();
    sonora::core::security::log_security_event(
        &paths.root_dir,
        "process_hardening",
        sonora::core::security::SecuritySeverity::Info,
        "DLL search hardening applied (startup).",
    );
    sonora::ui::app::run()
}
