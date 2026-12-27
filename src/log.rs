use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use windows::Win32::System::SystemInformation::GetLocalTime;

static LOG_FILE: OnceLock<Mutex<Log>> = OnceLock::new();

/// Past this the log starts over; the one before is kept as `app.log.old`.
const MAX_LOG_BYTES: u64 = 1024 * 1024;

struct Log {
    path: PathBuf,
    file: File,
}

impl Log {
    fn open(path: PathBuf) -> io::Result<Self> {
        let file = open(&path)?;
        Ok(Self { path, file })
    }

    fn append(&mut self, line: &str, max: u64) -> io::Result<()> {
        if self.file.metadata()?.len() > max {
            // Works on an open file: Rust opens them with FILE_SHARE_DELETE.
            // If it doesn't, keep writing to the one we have.
            if std::fs::rename(&self.path, self.path.with_extension("log.old")).is_ok() {
                self.file = open(&self.path)?;
            }
        }
        writeln!(self.file, "{line}")
    }
}

fn open(path: &Path) -> io::Result<File> {
    OpenOptions::new().create(true).append(true).open(path)
}

pub fn init() {
    let Some(path) = log_path() else { return };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0) > MAX_LOG_BYTES {
        let _ = std::fs::write(&path, b"");
    }
    if let Ok(log) = Log::open(path) {
        let _ = LOG_FILE.set(Mutex::new(log));
    }
    info("--- launch ---");
}

pub fn log_path() -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")?;
    Some(
        PathBuf::from(local)
            .join("GoXLR Volume Wheel")
            .join("app.log"),
    )
}

pub fn error(msg: &str) {
    write("ERROR", msg);
}

pub fn info(msg: &str) {
    write("INFO", msg);
}

fn write(level: &str, msg: &str) {
    let Some(log) = LOG_FILE.get() else { return };
    let Ok(mut log) = log.lock() else { return };
    let _ = log.append(
        &format!("{} [{}] {}", timestamp(), level, msg),
        MAX_LOG_BYTES,
    );
}

fn timestamp() -> String {
    let st = unsafe { GetLocalTime() };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_over_when_full() {
        let dir = std::env::temp_dir().join(format!("goxlr-wheel-log-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("app.log");
        let mut log = Log::open(path.clone()).unwrap();
        for i in 0..100 {
            log.append(&format!("line {i:02}"), 200).unwrap();
        }
        let size = |p: &Path| std::fs::metadata(p).unwrap().len();
        let old = dir.join("app.log.old");
        let last = std::fs::read_to_string(&path).unwrap();
        let sizes = (size(&path), size(&old));
        drop(log);
        std::fs::remove_dir_all(&dir).unwrap();

        assert!(sizes.0 <= 210 && sizes.1 <= 210, "{sizes:?}");
        assert!(last.ends_with("line 99\n"));
    }
}
