//! State file and the command inbox that lets `sumtimer start 30m` reach a
//! running window. Plain files, so it works the same on every OS.

use crate::core::Book;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Serialize, Deserialize, Debug, PartialEq)]
pub enum Command {
    Start { name: String, ms: u64 },
    Show,
}

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// A per-user base folder: the XDG variable when it names an absolute path,
/// else `fallback` inside the home folder.
pub fn xdg(variable: &str, fallback: &str) -> Option<PathBuf> {
    let absolute = |name: &str| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
    absolute(variable).or_else(|| Some(absolute("HOME")?.join(fallback)))
}

fn user_data() -> Option<PathBuf> {
    if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else {
        xdg("XDG_DATA_HOME", ".local/share")
    }
}

/// `SUMTIMER_DIR` overrides the per-user data folder (used by tests).
pub fn data_dir() -> PathBuf {
    std::env::var_os("SUMTIMER_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| user_data().unwrap_or_else(|| PathBuf::from(".")).join("sumtimer"))
}

/// Timer names are private: keep the app's own folder to its owner.
pub fn keep_private(dir: &Path) {
    #[cfg(unix)]
    if std::env::var_os("SUMTIMER_DIR").is_none_or(|v| v.is_empty()) {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
    }
    #[cfg(not(unix))]
    let _ = dir;
}

/// Reads the state without modifying it, distinguishing missing from corrupt.
pub fn try_peek(dir: &Path) -> Result<Book, String> {
    let path = dir.join("state.json");
    match fs::read(&path) {
        Ok(bytes) => {
            let mut book: Book = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
            sanitize(&mut book);
            Ok(book)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Book::default()),
        Err(e) => Err(e.to_string()),
    }
}

/// Reads the state and changes nothing, for callers that want a best-effort view.
pub fn peek(dir: &Path) -> Book {
    try_peek(dir).unwrap_or_default()
}

fn sanitize(book: &mut Book) {
    book.settings.clamp();
    let mut seen = std::collections::HashSet::new();
    let mut next = book.next_id.max(1);
    let mut all_ids = std::collections::HashSet::new();
    for t in &book.timers {
        all_ids.insert(t.id);
        next = next.max(t.id.saturating_add(1));
    }
    for t in &mut book.timers {
        t.duration = t.duration.clamp(1, crate::core::MAX_MS);
        t.span = t.span.min(crate::core::MAX_MS);
        if let crate::core::Phase::Paused { remaining } = &mut t.phase {
            *remaining = (*remaining).min(crate::core::MAX_MS);
        }
        t.name = t.name.chars().filter(|c| !c.is_control()).take(crate::core::MAX_NAME).collect();
        if !seen.insert(t.id) {
            while seen.contains(&next) || all_ids.contains(&next) {
                next = if next == u64::MAX { 1 } else { next + 1 };
            }
            t.id = next;
            seen.insert(t.id);
            all_ids.insert(t.id);
            next = if next == u64::MAX { 1 } else { next + 1 };
        }
    }
    while seen.contains(&next) {
        next = if next == u64::MAX { 1 } else { next + 1 };
    }
    book.next_id = next;
}

/// A missing file is a fresh start. An unreadable one is kept aside, not overwritten.
pub fn load(dir: &Path) -> Book {
    let path = dir.join("state.json");
    let aside = |why: String| {
        let mut fresh = Book::default();
        let mut backup = dir.join("state.json.bad");
        if backup.symlink_metadata().is_ok() {
            let ts = now_ms();
            backup = dir.join(format!("state.json.{ts}.bad"));
            let mut n = 1u32;
            while backup.symlink_metadata().is_ok() {
                backup = dir.join(format!("state.json.{ts}.{n}.bad"));
                n += 1;
            }
        }
        match fs::rename(&path, &backup) {
            Ok(()) => eprintln!(
                "sumtimer: unreadable state ({why}); saved as {}",
                backup.file_name().unwrap_or_default().to_string_lossy()
            ),
            Err(e) => {
                eprintln!("sumtimer: unreadable state ({why}); could not move aside: {e}");
                fresh.keep_old = true;
            }
        }
        fresh
    };
    match fs::read(&path) {
        Ok(bytes) => {
            let mut book: Book = serde_json::from_slice(&bytes).unwrap_or_else(|e| aside(e.to_string()));
            sanitize(&mut book);
            book
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Book::default(),
        Err(e) => aside(e.to_string()),
    }
}

pub fn save(dir: &Path, book: &Book) -> io::Result<()> {
    if book.keep_old {
        return Err(io::Error::other("the old state file could not be moved aside, so it is left as it is"));
    }
    write_atomic(&dir.join("state.json"), &serde_json::to_vec_pretty(book)?)
}

fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("tmp");
    let res = (|| -> io::Result<()> {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(bytes)?;
        // On the disk before it takes the old file's place, so a power cut cannot
        // leave an empty one.
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)
    })();
    if res.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    res?;
    #[cfg(unix)]
    if let Some(parent) = path.parent()
        && let Ok(dir) = fs::File::open(parent)
    {
        let _ = dir.sync_all();
    }
    Ok(())
}

pub fn send(dir: &Path, command: &Command) -> io::Result<PathBuf> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let unique = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let name = format!("{unique:020}-{}-{seq:06}.cmd", std::process::id());
    let path = dir.join("inbox").join(name);
    write_atomic(&path, &serde_json::to_vec(command)?)?;
    Ok(path)
}

pub fn receive(dir: &Path) -> Vec<Command> {
    let Ok(entries) = fs::read_dir(dir.join("inbox")) else {
        return Vec::new();
    };
    let mut paths: Vec<_> = entries
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "cmd"))
        .collect();
    paths.sort();
    paths
        .iter()
        .filter_map(|p| {
            let bytes = fs::read(p).ok()?;
            // A request that cannot be cleared would repeat for ever: skip it.
            fs::remove_file(p).ok()?;
            serde_json::from_slice(&bytes).ok()
        })
        .collect()
}
