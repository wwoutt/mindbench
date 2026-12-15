// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.

// Keeps a console window from opening next to the app on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // Run by Lumo Code as a hook (guard.rs): answer and quit, no window.
    if std::env::args().nth(1).as_deref() == Some(mindbench_lib::guard::FLAG) {
        std::process::exit(mindbench_lib::guard::hook_main());
    }
    mindbench_lib::run()
}
