#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod alarm;
mod app;
mod glass;
mod panel;
mod platform;
mod theme;
mod tray;
mod widget;

use sumtimer::core::{Phase, format_countdown, time_and_name};
use sumtimer::store::{self, Command};
use std::fs::{OpenOptions, TryLockError};
use std::process::{ExitCode, Stdio};

const HELP: &str = "SumTimer: stopwatch and named timers

  sumtimer                        open the widget
  sumtimer start <time> [name]    start a timer (25, 90s, 1h30m, 5:00)
  sumtimer list                   show timers";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dir = store::data_dir();
    let command = match args.first().map(String::as_str) {
        None => Command::Show,
        Some("start") if matches!(args.get(1).map(String::as_str), Some("--help" | "-h")) => {
            println!("{HELP}");
            return ExitCode::SUCCESS;
        }
        Some("start") => match time_and_name(&args[1..]) {
            Some((ms, name)) => Command::Start { name, ms },
            None => {
                eprintln!("start needs a time such as 25, 90s, 1h30m or 5:00");
                return ExitCode::from(2);
            }
        },
        // How `start` opens the widget behind itself.
        Some("--background") => Command::Show,
        Some("list") => {
            let now = store::now_ms();
            let book = match store::try_peek(&dir) {
                Ok(book) => book,
                Err(e) => {
                    eprintln!("sumtimer: cannot read state: {e}");
                    return ExitCode::FAILURE;
                }
            };
            for t in book.timers {
                let state = match t.phase {
                    Phase::Ready => "ready",
                    Phase::Running { deadline } if deadline > now => "running",
                    Phase::Paused { .. } => "paused",
                    _ => "ringing",
                };
                let fallback = if t.name.trim().is_empty() { sumtimer::core::describe(t.duration) } else { t.name.clone() };
                let clean: String = fallback.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
                println!("{}\t{}\t{state}\t{clean}", t.id, format_countdown(t.remaining(now)));
            }
            return ExitCode::SUCCESS;
        }
        Some("--version" | "-V") => {
            println!("sumtimer {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        Some("--help" | "-h" | "help") => {
            println!("{HELP}");
            return ExitCode::SUCCESS;
        }
        Some(other) => {
            eprintln!("unknown command: {other}\n\n{HELP}");
            return ExitCode::from(2);
        }
    };

    // One window per user: later runs hand their request to the first.
    let mut create = std::fs::DirBuilder::new();
    create.recursive(true);
    #[cfg(unix)]
    if std::env::var_os("SUMTIMER_DIR").is_none_or(|v| v.is_empty()) {
        std::os::unix::fs::DirBuilderExt::mode(&mut create, 0o700);
    }
    let no_screen = cfg!(target_os = "linux")
        && ["DISPLAY", "WAYLAND_DISPLAY"].iter().all(|v| std::env::var_os(v).is_none_or(|d| d.is_empty()));
    let lock_path = dir.join("lock");
    if no_screen && matches!(command, Command::Start { .. }) && !lock_path.exists() {
        eprintln!("sumtimer: no screen to open the widget on, so no timer was started");
        return ExitCode::FAILURE;
    }
    let lock = create
        .create(&dir)
        .and_then(|()| OpenOptions::new().create(true).write(true).truncate(false).open(&lock_path));
    let lock = match lock {
        Ok(lock) => lock,
        Err(e) => {
            eprintln!("sumtimer: cannot use {}: {e}", dir.display());
            return ExitCode::FAILURE;
        }
    };
    store::keep_private(&dir);
    let first = match lock.try_lock() {
        Ok(()) => true,
        Err(TryLockError::WouldBlock) => false,
        Err(TryLockError::Error(e)) => {
            eprintln!("sumtimer: cannot lock {}: {e}", dir.display());
            return ExitCode::FAILURE;
        }
    };
    // With no screen to open on (over SSH, say) a new timer would sit unseen.
    if first && no_screen && matches!(command, Command::Start { .. }) {
        eprintln!("sumtimer: no screen to open the widget on, so no timer was started");
        return ExitCode::FAILURE;
    }
    let background = args.first().is_some_and(|a| a == "--background");
    let sent = if !background && !first || matches!(command, Command::Start { .. }) {
        match store::send(&dir, &command) {
            Ok(path) => Some(path),
            Err(e) => {
                eprintln!("sumtimer: {e}");
                return ExitCode::FAILURE;
            }
        }
    } else {
        None
    };
    if !first {
        return ExitCode::SUCCESS;
    }
    // `start` with no widget open leaves it running and gives the terminal back.
    if matches!(command, Command::Start { .. }) {
        drop(lock);
        if let Err(e) = open_in_background() {
            if let Some(path) = sent {
                let _ = std::fs::remove_file(path);
            }
            eprintln!("sumtimer: could not open the widget: {e}");
            return ExitCode::FAILURE;
        }
        return ExitCode::SUCCESS;
    }
    match app::run(dir) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("sumtimer: {e}");
            ExitCode::FAILURE
        }
    }
}

fn open_in_background() -> std::io::Result<()> {
    let mut widget = std::process::Command::new(std::env::current_exe()?);
    widget.arg("--background").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // Its own group, so Ctrl+C in this terminal does not reach it.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut widget, 0);
    widget.spawn().map(drop)
}
