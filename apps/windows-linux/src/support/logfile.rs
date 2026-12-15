//! `usaige.log` in Usaige's folder (see `store::dir`): Usaige's info, warning and error messages, and panics. Windows
//! release builds have no console, so without it a crash leaves nothing to look at. Owner-only on Linux (messages
//! can name an account); started afresh when it grows past 256 KB.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::sync::Mutex;

use log::{Level, LevelFilter, Log, Metadata, Record};

use super::store;

const MAX_BYTES: u64 = 256 * 1024;

static FILE: Mutex<Option<File>> = Mutex::new(None);

/// Opens the log and routes `log` messages and panics to it. Call once, first thing.
pub fn init() {
    if let Some(file) = open() {
        *FILE.lock().unwrap_or_else(|e| e.into_inner()) = Some(file);
    }
    if log::set_logger(&Logger).is_ok() {
        log::set_max_level(LevelFilter::Info);
    }
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        // `info` names the message and the source line.
        write(&format!("PANIC {info}"));
        default(info);
    }));
    write(&format!(
        "INFO Usaige {} started",
        env!("CARGO_PKG_VERSION")
    ));
}

fn open() -> Option<File> {
    let path = store::dir().join("usaige.log");
    store::create_private_dir(path.parent()?).ok()?;
    let fresh = std::fs::metadata(&path).map_or(true, |m| m.len() > MAX_BYTES);
    let mut options = OpenOptions::new();
    options.create(true);
    if fresh {
        options.write(true).truncate(true);
    } else {
        options.append(true);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path).ok()
}

struct Logger;

impl Log for Logger {
    /// Usaige's own messages only, not those of the libraries under it.
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.level() <= Level::Info && metadata.target().starts_with("usaige")
    }

    fn log(&self, record: &Record) {
        if self.enabled(record.metadata()) {
            write(&format!("{} {}", record.level(), record.args()));
        }
    }

    fn flush(&self) {}
}

fn write(line: &str) {
    // A panic while the lock is held (it can't happen in here) must not stop the next message.
    let mut file = FILE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(file) = file.as_mut() {
        let _ = writeln!(file, "{} {line}", timestamp(crate::model::now_unix()));
    }
}

/// `2026-12-15 14:05:53Z` (UTC) from Unix seconds.
fn timestamp(unix: i64) -> String {
    let (days, secs) = (unix.div_euclid(86_400), unix.rem_euclid(86_400));
    // Days since 1970-01-01 → civil date (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}Z",
        secs / 3_600,
        secs % 3_600 / 60,
        secs % 60
    )
}

#[cfg(test)]
mod tests {
    use super::timestamp;

    #[test]
    fn timestamps() {
        assert_eq!(timestamp(0), "1970-01-01 00:00:00Z");
        assert_eq!(timestamp(951_782_400), "2000-02-29 00:00:00Z");
        assert_eq!(timestamp(1_797_343_553), "2026-12-15 14:05:53Z");
    }
}
