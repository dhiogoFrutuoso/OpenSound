#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if let Some(exit_code) = opensound_lib::audio::apo_installer::maybe_run_elevated_cli() {
        std::process::exit(exit_code);
    }
    opensound_lib::run();
}
