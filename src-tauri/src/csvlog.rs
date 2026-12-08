// Optional CSV log of every reading the interface asks for.
//
// Off by default. When the switch is on, each snapshot the page polls is also
// appended as one row to %LOCALAPPDATA%\AMDLiquidHUD\logs\readings-<time>.csv.
// A missing value is an empty cell, never a zero. Any write error turns the log
// off and is reported to the page; it never touches the readings themselves.
// A file stops growing at 200 MB.

use crate::hardware::HardwareStats;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const MAX_BYTES: u64 = 200 * 1024 * 1024;
/// Rows buffered before the file is written out. Every row used to be flushed
/// as it was written, which put a disk write on the thread that reads the
/// counters once a second for the whole session; at one row a second this is
/// half a minute of buffering, and the file is also flushed when the log is
/// switched off and when the process exits.
const FLUSH_ROWS: u64 = 30;
const HEADER: &str = "timestamp_utc,gpu_load_pct,vram_used_gb,vram_total_gb,cpu_load_pct,cpu_clock_mhz,ram_used_gb,ram_total_gb,gpu_temp_c,gpu_hotspot_c,gpu_power_w,gpu_fan_rpm,gpu_clock_mhz,vram_clock_mhz,cpu_temp_c,game_fps,frame_time_ms";

struct Log {
    writer: BufWriter<File>,
    path: PathBuf,
    bytes: u64,
    rows: u64,
}

/// When the settings window last asked. Both windows poll, so the strip's
/// requests are logged only if the settings window has gone quiet.
static MAIN_SEEN: Mutex<Option<Instant>> = Mutex::new(None);

static LOG: OnceLock<Mutex<Option<Log>>> = OnceLock::new();

fn slot() -> &'static Mutex<Option<Log>> {
    LOG.get_or_init(|| Mutex::new(None))
}

/// Year, month, day for a count of days since 1970-01-01 (proleptic Gregorian).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

fn timestamp(compact: bool) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let seconds = now.as_secs() as i64;
    let millis = now.subsec_millis();
    let (year, month, day) = civil_from_days(seconds.div_euclid(86_400));
    let in_day = seconds.rem_euclid(86_400);
    let (hour, minute, second) = (in_day / 3_600, (in_day % 3_600) / 60, in_day % 60);
    if compact {
        format!("{year:04}{month:02}{day:02}-{hour:02}{minute:02}{second:02}")
    } else {
        format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{millis:03}Z")
    }
}

fn cell(value: Option<f64>) -> String {
    match value {
        Some(number) if number.is_finite() => format!("{number}"),
        _ => String::new(),
    }
}

/// Switches the log on or off. Returns the file path while it is on.
pub fn set(enabled: bool) -> Result<Option<String>, String> {
    let mut guard = slot().lock().map_err(|_| "log state is unavailable".to_string())?;
    if !enabled {
        if let Some(mut log) = guard.take() {
            let _ = log.writer.flush();
        }
        return Ok(None);
    }
    if let Some(log) = guard.as_ref() {
        return Ok(Some(log.path.display().to_string()));
    }

    let base = std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA is not set")?;
    let mut path = PathBuf::from(base);
    path.push("AMDLiquidHUD");
    path.push("logs");
    std::fs::create_dir_all(&path).map_err(|error| format!("cannot create the log folder: {error}"))?;
    path.push(format!("readings-{}.csv", timestamp(true)));

    let file = File::create(&path).map_err(|error| format!("cannot create the log file: {error}"))?;
    let mut writer = BufWriter::new(file);
    writeln!(writer, "{HEADER}").map_err(|error| format!("cannot write the log file: {error}"))?;
    writer.flush().map_err(|error| error.to_string())?;

    let shown = path.display().to_string();
    *guard = Some(Log {
        writer,
        path,
        bytes: HEADER.len() as u64 + 1,
        rows: 0,
    });
    Ok(Some(shown))
}

/// Current log path, if the log is on.
pub fn path() -> Option<String> {
    let guard = slot().lock().ok()?;
    guard.as_ref().map(|log| log.path.display().to_string())
}

/// Appends one row when the log is on. Any failure turns the log off.
pub fn record(stats: &HardwareStats, from_main: bool) {
    if let Ok(mut seen) = MAIN_SEEN.lock() {
        if from_main {
            *seen = Some(Instant::now());
        } else if seen.map_or(false, |at| at.elapsed() < Duration::from_millis(2500)) {
            return;
        }
    }
    let Ok(mut guard) = slot().lock() else {
        return;
    };
    let Some(log) = guard.as_mut() else {
        return;
    };
    if log.bytes >= MAX_BYTES {
        let _ = log.writer.flush();
        *guard = None;
        return;
    }

    let row = format!(
        "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
        timestamp(false),
        cell(stats.gpu_usage),
        cell(stats.vram_used),
        cell(stats.vram_total),
        cell(stats.cpu_usage),
        cell(stats.cpu_clock),
        cell(stats.ram_used),
        cell(stats.ram_total),
        cell(stats.gpu_temperature),
        cell(stats.gpu_hotspot),
        cell(stats.gpu_power),
        cell(stats.gpu_fan_rpm),
        cell(stats.gpu_clock),
        cell(stats.vram_clock),
        cell(stats.cpu_temperature),
        cell(stats.game_fps),
        cell(stats.frame_time),
    );

    if writeln!(log.writer, "{row}").is_err() {
        *guard = None;
        return;
    }
    log.bytes += row.len() as u64 + 1;
    log.rows += 1;
    if log.rows >= FLUSH_ROWS {
        log.rows = 0;
        if log.writer.flush().is_err() {
            *guard = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::civil_from_days;

    #[test]
    fn dates_are_right() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(19_723), (2024, 1, 1));
        assert_eq!(civil_from_days(20_428), (2025, 12, 6));
    }
}
