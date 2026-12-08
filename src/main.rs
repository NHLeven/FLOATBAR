#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::env;

fn print_help() {
    println!(
        "FloatDock v{}\n\
         Native macOS-style floating dock for Windows.\n\n\
         Usage:\n\
           floatdock.exe                     Start floating dock (auto-replaces older running copy)\n\
           floatdock.exe --install           Install to %LOCALAPPDATA%\\FloatDock, enable startup & launch\n\
           floatdock.exe --replace           Replace any currently running instance\n\
           floatdock.exe --install-startup   Enable start with Windows (HKCU Run)\n\
           floatdock.exe --uninstall-startup Disable start with Windows\n\
           floatdock.exe --restore-taskbar   Restore native Windows Taskbar if hidden\n\
           floatdock.exe --version           Print version\n\
           floatdock.exe --help              Print this help",
        env!("CARGO_PKG_VERSION")
    );
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        print_help();
        return;
    }
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("floatdock {}", env!("CARGO_PKG_VERSION"));
        return;
    }

    #[cfg(windows)]
    {
        if args.iter().any(|a| a == "--install") {
            if let Err(e) = floatdock::win32::startup::install_self_and_relaunch(|| {
                floatdock::win32::app::stop_existing_instance(false);
            }) {
                eprintln!("Failed installing FloatDock: {e}");
                std::process::exit(1);
            }
            return;
        }
        if args.iter().any(|a| a == "--install-startup") {
            if let Err(e) = floatdock::win32::startup::set_startup_enabled(true) {
                eprintln!("Failed enabling startup: {e}");
                std::process::exit(1);
            }
            return;
        }
        if args.iter().any(|a| a == "--uninstall-startup") {
            if let Err(e) = floatdock::win32::startup::set_startup_enabled(false) {
                eprintln!("Failed disabling startup: {e}");
                std::process::exit(1);
            }
            return;
        }
        if args.iter().any(|a| a == "--restore-taskbar") {
            floatdock::win32::taskbar::force_restore_taskbar();
            return;
        }
        let force_replace = args.iter().any(|a| a == "--replace");
        if let Err(e) = floatdock::win32::app::run_dock_app(force_replace) {
            eprintln!("FloatDock startup error: {e}");
            std::process::exit(1);
        }
    }

    #[cfg(not(windows))]
    {
        let _ = args;
        eprintln!(
            "FloatDock is a native Windows desktop application (cross-compile with `cargo build --release --target x86_64-pc-windows-gnu`).\n\
             On Linux, run `cargo test` for unit tests or `cargo run --example render_preview` to generate PNG visual previews."
        );
    }
}
