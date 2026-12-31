//! Structured crash reports, live session logging, global `log` capture, Windows native
//! exception handling, and sanitized runtime diagnostics.
//!
//! Files written under `<data_dir>/logs/`:
//! - `session.log` (rotated to `session-prev.log` on launch): continuous live session timeline
//! - `debug.log`: full hardware, GPU/FPS profiling, settings, errors, and recent events report
//! - `last-crash.log` + `crash-<timestamp>.log` (last 10 kept): Rust panics & native fatal crashes
use std::backtrace::Backtrace;
use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const MAX_EVENTS: usize = 256;
const MAX_ERRORS: usize = 48;
const MAX_CRASH_FILES: usize = 10;
const MAX_SESSION_LOG_BYTES: usize = 512 * 1024;
const CRASH_HEADER: &str = "=== yub4-tify Crash Report ===";

struct State {
    started: Option<Instant>,
    events: VecDeque<String>,
    errors: VecDeque<String>,
    runtime_snapshot: String,
    session_file: Option<BufWriter<File>>,
    session_bytes: usize,
    pending_writes: u32,
}

impl Default for State {
    fn default() -> Self {
        Self {
            started: Some(Instant::now()),
            events: VecDeque::with_capacity(MAX_EVENTS),
            errors: VecDeque::with_capacity(MAX_ERRORS),
            runtime_snapshot: String::new(),
            session_file: None,
            session_bytes: 0,
            pending_writes: 0,
        }
    }
}

fn state() -> &'static Mutex<State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(State::default()))
}

fn uptime_tag(started: Option<Instant>) -> String {
    let secs = started.map_or(0.0, |s| s.elapsed().as_secs_f32());
    format!("+{secs:.1}s")
}

/// Redacts OS user home paths, Spotify user IDs, and OAuth/Spotify tokens so crash logs and
/// copied debug info stay safe to paste into public GitHub issues.
pub fn sanitize(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while !rest.is_empty() {
        let lower = rest.to_ascii_lowercase();
        if let Some((pos, kind)) = find_sensitive(&lower) {
            out.push_str(&rest[..pos]);
            let tail = &rest[pos..];
            match kind {
                SensitiveKind::Bearer => {
                    out.push_str("Bearer <redacted>");
                    let after = &tail[7..];
                    let skip = after
                        .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ',' | ')' | ']'))
                        .unwrap_or(after.len());
                    rest = &after[skip..];
                }
                SensitiveKind::SpotifyUser => {
                    out.push_str("spotify:user:<redacted>");
                    let after = &tail[13..];
                    let skip = after
                        .find(|c: char| {
                            c.is_whitespace() || matches!(c, '"' | '\'' | ',' | ')' | ']' | '/' | ':' | '?')
                        })
                        .unwrap_or(after.len());
                    rest = &after[skip..];
                }
                SensitiveKind::HomePath(prefix_len) => {
                    out.push_str("<home>/");
                    let after_prefix = &tail[prefix_len..];
                    let user_end = after_prefix
                        .find(|c: char| {
                            matches!(c, '\\' | '/' | ' ' | '\t' | '\n' | '\r' | '"' | '\'' | ',' | ')' | ':')
                        })
                        .unwrap_or(after_prefix.len());
                    let after_user = &after_prefix[user_end..];
                    rest = after_user
                        .strip_prefix('\\')
                        .or_else(|| after_user.strip_prefix('/'))
                        .unwrap_or(after_user);
                }
                SensitiveKind::Token => {
                    // Token-like `BQ...` prefix.
                    out.push_str("<redacted-token>");
                    let skip = tail
                        .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ',' | ')' | ']'))
                        .unwrap_or(tail.len());
                    rest = &tail[skip..];
                }
            }
        } else {
            out.push_str(rest);
            break;
        }
    }
    out
}

#[derive(Clone, Copy)]
enum SensitiveKind {
    Bearer,
    SpotifyUser,
    HomePath(usize),
    Token,
}

fn find_sensitive(lower: &str) -> Option<(usize, SensitiveKind)> {
    let candidates = [
        lower.find("bearer ").map(|p| (p, SensitiveKind::Bearer)),
        lower.find("spotify:user:").map(|p| (p, SensitiveKind::SpotifyUser)),
        find_windows_users_path(lower).map(|p| (p, SensitiveKind::HomePath(9))),
        lower.find("/users/").map(|p| (p, SensitiveKind::HomePath(7))),
        lower.find("/home/").map(|p| (p, SensitiveKind::HomePath(6))),
        find_spotify_token(lower).map(|p| (p, SensitiveKind::Token)),
    ];
    candidates.into_iter().flatten().min_by_key(|(pos, _)| *pos)
}

fn find_windows_users_path(lower: &str) -> Option<usize> {
    let bytes = lower.as_bytes();
    if bytes.len() < 9 {
        return None;
    }
    for i in 0..=bytes.len() - 9 {
        if bytes[i].is_ascii_alphabetic()
            && bytes[i + 1] == b':'
            && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric())
            && (&bytes[i + 2..i + 9] == b"\\users\\" || &bytes[i + 2..i + 9] == b"/users/")
        {
            return Some(i);
        }
    }
    None
}

fn find_spotify_token(lower: &str) -> Option<usize> {
    let bytes = lower.as_bytes();
    let mut i = 0;
    while i + 24 < bytes.len() {
        if bytes[i] == b'b'
            && bytes[i + 1] == b'q'
            && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric())
        {
            let run = bytes[i..]
                .iter()
                .take_while(|b| b.is_ascii_alphanumeric() || matches!(**b, b'-' | b'_'))
                .count();
            if run >= 28 {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

/// Directory holding `session.log`, `debug.log`, `last-crash.log`, and rotated crash reports.
pub fn logs_dir() -> PathBuf {
    mystify_core::user_data::data_dir().join("logs")
}

/// Returns true only when `text` is a genuine Mystify crash report (not a corrupted CSS template
/// written by older builds).
pub fn is_valid_crash_report(text: &str) -> bool {
    text.trim_start().starts_with(CRASH_HEADER)
}

fn write_session_line(s: &mut State, line: &str, flush_now: bool) {
    if s.session_bytes >= MAX_SESSION_LOG_BYTES {
        return;
    }
    if let Some(writer) = s.session_file.as_mut() {
        if writer.write_all(line.as_bytes()).is_ok() && writer.write_all(b"\n").is_ok() {
            s.session_bytes = s.session_bytes.saturating_add(line.len() + 1);
            s.pending_writes = s.pending_writes.saturating_add(1);
            if flush_now || s.pending_writes >= 6 {
                let _ = writer.flush();
                s.pending_writes = 0;
            }
        }
    }
}

/// Flushes the live `logs/session.log` buffer to disk.
pub fn flush_session_log() {
    if let Ok(mut s) = state().lock() {
        if let Some(writer) = s.session_file.as_mut() {
            let _ = writer.flush();
            s.pending_writes = 0;
        }
    }
}

/// Records a sanitized diagnostic breadcrumb for live session logs, debug reports, and crashes.
pub fn record(category: &'static str, detail: impl AsRef<str>) {
    record_owned(category, detail.as_ref());
}

fn record_owned(category: &str, detail: &str) {
    let clean = sanitize(detail.trim());
    if clean.is_empty() {
        return;
    }
    let truncated: String = clean.chars().take(300).collect();
    if let Ok(mut s) = state().lock() {
        let entry = format!("[{}] {}: {}", uptime_tag(s.started), category, truncated);
        if s.events.len() >= MAX_EVENTS {
            s.events.pop_front();
        }
        s.events.push_back(entry.clone());
        write_session_line(&mut s, &entry, false);
    }
}

/// Records a sanitized runtime error (playback, API, GPU, startup, etc.) for debug info and crash logs.
pub fn record_error(category: &'static str, detail: impl AsRef<str>) {
    record_error_owned(category, detail.as_ref());
}

fn record_error_owned(category: &str, detail: &str) {
    let clean = sanitize(detail.trim());
    if clean.is_empty() {
        return;
    }
    let truncated: String = clean.chars().take(320).collect();
    if let Ok(mut s) = state().lock() {
        let entry = format!("[{}] {}: {}", uptime_tag(s.started), category, truncated);
        if s.errors
            .back()
            .is_some_and(|last| last.ends_with(&format!("{category}: {truncated}")))
        {
            return;
        }
        if s.errors.len() >= MAX_ERRORS {
            s.errors.pop_front();
        }
        s.errors.push_back(entry.clone());
        let ev = format!("ERR {entry}");
        if s.events.len() >= MAX_EVENTS {
            s.events.pop_front();
        }
        s.events.push_back(ev.clone());
        write_session_line(&mut s, &ev, true);
    }
}

/// Stores the latest sanitized runtime snapshot for inclusion in crash reports.
pub fn set_runtime_snapshot(snapshot: impl AsRef<str>) {
    let clean = sanitize(snapshot.as_ref().trim());
    let truncated: String = clean.chars().take(3000).collect();
    if let Ok(mut s) = state().lock() {
        s.runtime_snapshot = truncated;
    }
}

/// Returns up to `limit` most recent sanitized diagnostic breadcrumbs.
pub fn recent_events(limit: usize) -> Vec<String> {
    let Ok(s) = state().lock() else { return Vec::new() };
    let skip = s.events.len().saturating_sub(limit);
    s.events.iter().skip(skip).cloned().collect()
}

/// Returns up to `limit` most recent sanitized runtime errors.
pub fn recent_errors(limit: usize) -> Vec<String> {
    let Ok(s) = state().lock() else { return Vec::new() };
    let skip = s.errors.len().saturating_sub(limit);
    s.errors.iter().skip(skip).cloned().collect()
}

fn utc_stamp() -> (String, String) {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let iso = crate::session::iso(secs * 1000);
    let file_tag = iso
        .replace([':', '-'], "")
        .replace('T', "-")
        .trim_end_matches('Z')
        .to_owned();
    (iso, file_tag)
}

fn format_report_with_kind(
    kind: &str,
    iso: &str,
    uptime: &str,
    thread_name: &str,
    location: &str,
    message: &str,
    runtime_snapshot: &str,
    events: &[String],
    errors: &[String],
    backtrace: &str,
) -> String {
    let mut out = String::new();
    out.push_str(CRASH_HEADER);
    out.push('\n');
    out.push_str(&format!("Timestamp (UTC): {iso}\n"));
    out.push_str(&format!("Build: {}\n", crate::debug_info::build()));
    out.push_str(&format!("OS: {} / {}\n", std::env::consts::OS, std::env::consts::ARCH));
    out.push_str(&format!("PID: {}\n", std::process::id()));
    out.push_str(&format!("Uptime: {uptime}\n"));
    out.push_str(&format!("Kind: {kind}\n"));
    out.push_str(&format!("Thread: {}\n", sanitize(thread_name)));
    out.push_str(&format!("Location: {}\n", sanitize(location)));
    out.push_str(&format!("Message: {}\n", sanitize(message)));
    if !runtime_snapshot.trim().is_empty() {
        out.push_str("\n--- Runtime Snapshot ---\n");
        out.push_str(&sanitize(runtime_snapshot.trim()));
        out.push('\n');
    }
    if !errors.is_empty() {
        out.push_str(&format!("\n--- Recent Errors ({}) ---\n", errors.len()));
        for e in errors {
            out.push_str(e);
            out.push('\n');
        }
    }
    if !events.is_empty() {
        out.push_str(&format!("\n--- Recent Events ({}) ---\n", events.len()));
        for e in events {
            out.push_str(e);
            out.push('\n');
        }
    }
    out.push_str("\n--- Backtrace ---\n");
    let bt = sanitize(backtrace.trim());
    if bt.is_empty() || bt == "disabled backtrace" {
        out.push_str("(backtrace unavailable)\n");
    } else {
        out.push_str(&bt);
        out.push('\n');
    }
    out
}

#[cfg(test)]
fn format_report(
    iso: &str,
    thread_name: &str,
    location: &str,
    message: &str,
    runtime_snapshot: &str,
    events: &[String],
    errors: &[String],
    backtrace: &str,
) -> String {
    format_report_with_kind(
        "Rust Panic",
        iso,
        "+0.0s",
        thread_name,
        location,
        message,
        runtime_snapshot,
        events,
        errors,
        backtrace,
    )
}

fn prune_old_crashes(dir: &std::path::Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("crash-") && n.ends_with(".log"))
        })
        .collect();
    files.sort();
    if files.len() > MAX_CRASH_FILES {
        for old in &files[..files.len() - MAX_CRASH_FILES] {
            let _ = std::fs::remove_file(old);
        }
    }
}

/// Extracts a concise, privacy-safe summary from `last-crash.log` for `Copy debug info`.
pub fn extract_summary(report: &str) -> Option<String> {
    if !is_valid_crash_report(report) {
        return None;
    }
    let mut timestamp = None;
    let mut kind = None;
    let mut location = None;
    let mut message = None;
    let mut frames = Vec::new();
    let mut in_bt = false;
    for raw in report.lines() {
        let line = raw.trim();
        if let Some(v) = line.strip_prefix("Timestamp (UTC):") {
            timestamp = Some(v.trim().to_owned());
        } else if let Some(v) = line.strip_prefix("Kind:") {
            kind = Some(v.trim().to_owned());
        } else if let Some(v) = line.strip_prefix("Location:") {
            location = Some(sanitize(v.trim()));
        } else if let Some(v) = line.strip_prefix("Message:") {
            message = Some(sanitize(v.trim()));
        } else if line == "--- Backtrace ---" {
            in_bt = true;
        } else if in_bt && frames.len() < 4 {
            if line.contains("yub4_tify") || line.contains("mystify") || line.contains("rust_glass") {
                frames.push(sanitize(line));
            }
        }
    }
    let msg = message?;
    let mut parts = Vec::new();
    if let Some(ts) = timestamp {
        parts.push(ts);
    }
    if let Some(k) = kind {
        parts.push(k);
    }
    if let Some(loc) = location {
        parts.push(loc);
    }
    parts.push(msg);
    let mut summary = parts.join(" | ");
    if !frames.is_empty() {
        summary.push_str(" | frames: ");
        summary.push_str(&frames.join(" -> "));
    }
    Some(summary)
}

/// Reads `<data_dir>/logs/last-crash.log` and returns a concise summary if a valid crash report exists.
pub fn last_crash_summary() -> Option<String> {
    let path = logs_dir().join("last-crash.log");
    let text = std::fs::read_to_string(&path).ok()?;
    if !is_valid_crash_report(&text) {
        return None;
    }
    extract_summary(&text)
}

/// Writes the latest sanitized diagnostic report to `<data_dir>/logs/debug.log`.
pub fn write_debug_log(report: &str) -> Option<PathBuf> {
    flush_session_log();
    let dir = logs_dir();
    std::fs::create_dir_all(&dir).ok()?;
    let (iso, _) = utc_stamp();
    let mut out = format!("=== yub4-tify Debug Log ===\nTimestamp (UTC): {iso}\n\n");
    out.push_str(&sanitize(report));
    if !out.ends_with('\n') {
        out.push('\n');
    }
    let path = dir.join("debug.log");
    std::fs::write(&path, out).ok()?;
    Some(path)
}

/// Opens the crash/debug logs folder directly in the OS file manager (never touching CSS templates).
pub fn open_logs_folder() {
    flush_session_log();
    let dir = logs_dir();
    let _ = std::fs::create_dir_all(&dir);
    let debug_log = dir.join("debug.log");
    let session_log = dir.join("session.log");
    let target = if debug_log.is_file() {
        debug_log
    } else if session_log.is_file() {
        session_log
    } else {
        dir.clone()
    };
    #[cfg(windows)]
    {
        let mut explorer = std::process::Command::new("explorer.exe");
        if target.is_file() {
            explorer.arg(format!("/select,{}", target.display()));
        } else {
            explorer.arg(&dir);
        }
        let _ = explorer.spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let mut open = std::process::Command::new("open");
        if target.is_file() {
            open.arg("-R").arg(&target);
        } else {
            open.arg(&dir);
        }
        let _ = open.spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(&dir).spawn();
    }
}

struct MystifyLogger;

static LOGGER: MystifyLogger = MystifyLogger;

fn is_own_log_target(target: &str) -> bool {
    target.starts_with("yub4_tify")
        || target.starts_with("mystify")
        || target.starts_with("rust_glass")
}

fn short_target(target: &str) -> &str {
    target.split("::").next().unwrap_or(target)
}

impl log::Log for MystifyLogger {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        match metadata.level() {
            log::Level::Error | log::Level::Warn => true,
            log::Level::Info => is_own_log_target(metadata.target()),
            log::Level::Debug | log::Level::Trace => false,
        }
    }

    fn log(&self, record: &log::Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let target = short_target(record.target());
        let msg = format!("{}", record.args());
        match record.level() {
            log::Level::Error => record_error_owned(&format!("log/{target}"), &msg),
            log::Level::Warn => record_owned(&format!("warn/{target}"), &msg),
            log::Level::Info => record_owned(&format!("info/{target}"), &msg),
            _ => {}
        }
    }

    fn flush(&self) {
        flush_session_log();
    }
}

fn init_session_log() {
    let dir = logs_dir();
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    // Remove corrupted `last-crash.log` left behind by older builds whose CSS template seeder ran on `.log`.
    let last_crash = dir.join("last-crash.log");
    if let Ok(existing) = std::fs::read_to_string(&last_crash) {
        if !is_valid_crash_report(&existing) {
            let _ = std::fs::remove_file(&last_crash);
        }
    }
    let session = dir.join("session.log");
    let prev = dir.join("session-prev.log");
    if session.is_file() {
        let _ = std::fs::remove_file(&prev);
        let _ = std::fs::rename(&session, &prev);
    }
    let Ok(file) = OpenOptions::new().create(true).write(true).truncate(true).open(&session) else {
        return;
    };
    let (iso, _) = utc_stamp();
    let mut writer = BufWriter::new(file);
    let header = format!(
        "=== yub4-tify Session Log ===\nStarted (UTC): {iso}\nBuild: {}\nOS: {} / {}\nPID: {}\n\n",
        crate::debug_info::build(),
        std::env::consts::OS,
        std::env::consts::ARCH,
        std::process::id(),
    );
    let _ = writer.write_all(header.as_bytes());
    let _ = writer.flush();
    if let Ok(mut s) = state().lock() {
        s.session_bytes = header.len();
        s.session_file = Some(writer);
    }
}

fn write_crash_files(
    kind: &str,
    thread_name: &str,
    location: &str,
    message: &str,
    bt: &str,
) -> (PathBuf, String) {
    let (uptime, snapshot, events, errors) = state()
        .lock()
        .map(|mut s| {
            if let Some(writer) = s.session_file.as_mut() {
                let _ = writer.flush();
            }
            (
                uptime_tag(s.started),
                s.runtime_snapshot.clone(),
                s.events.iter().cloned().collect::<Vec<_>>(),
                s.errors.iter().cloned().collect::<Vec<_>>(),
            )
        })
        .unwrap_or_else(|_| ("+0.0s".into(), String::new(), Vec::new(), Vec::new()));
    let (iso, tag) = utc_stamp();
    let report = format_report_with_kind(
        kind,
        &iso,
        &uptime,
        thread_name,
        location,
        message,
        &snapshot,
        &events,
        &errors,
        bt,
    );
    let dir = logs_dir();
    let last_path = dir.join("last-crash.log");
    if std::fs::create_dir_all(&dir).is_ok() {
        let _ = std::fs::write(&last_path, &report);
        let _ = std::fs::write(dir.join(format!("crash-{tag}.log")), &report);
        prune_old_crashes(&dir);
    }
    eprintln!("{report}");
    (last_path, report)
}

#[cfg(any(windows, test))]
fn decode_windows_exception(code: u32) -> &'static str {
    match code {
        0xC000_0005 => "EXCEPTION_ACCESS_VIOLATION",
        0xC000_001D => "EXCEPTION_ILLEGAL_INSTRUCTION",
        0xC000_008C => "EXCEPTION_ARRAY_BOUNDS_EXCEEDED",
        0xC000_008D => "EXCEPTION_FLT_DENORMAL_OPERAND",
        0xC000_008E => "EXCEPTION_FLT_DIVIDE_BY_ZERO",
        0xC000_0094 => "EXCEPTION_INT_DIVIDE_BY_ZERO",
        0xC000_0096 => "EXCEPTION_PRIV_INSTRUCTION",
        0xC000_00FD => "EXCEPTION_STACK_OVERFLOW",
        0xC000_0374 => "STATUS_HEAP_CORRUPTION",
        0xC000_0409 => "STATUS_STACK_BUFFER_OVERRUN",
        0x8000_0003 => "EXCEPTION_BREAKPOINT",
        _ => "UNKNOWN_NATIVE_EXCEPTION",
    }
}

#[cfg(all(windows, not(test)))]
mod win_seh {
    use super::*;
    use std::ffi::c_void;

    #[repr(C)]
    struct ExceptionRecord {
        exception_code: u32,
        exception_flags: u32,
        exception_record: *const ExceptionRecord,
        exception_address: *const c_void,
        number_parameters: u32,
        exception_information: [usize; 15],
    }

    #[repr(C)]
    struct ExceptionPointers {
        exception_record: *const ExceptionRecord,
        context_record: *const c_void,
    }

    type UnhandledExceptionFilter = unsafe extern "system" fn(*const ExceptionPointers) -> i32;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetUnhandledExceptionFilter(filter: Option<UnhandledExceptionFilter>) -> Option<UnhandledExceptionFilter>;
    }

    static IN_HANDLER: AtomicBool = AtomicBool::new(false);

    unsafe extern "system" fn filter(info: *const ExceptionPointers) -> i32 {
        const EXCEPTION_CONTINUE_SEARCH: i32 = 0;
        if IN_HANDLER.swap(true, Ordering::SeqCst) {
            return EXCEPTION_CONTINUE_SEARCH;
        }
        let (location, message) = if !info.is_null() {
            let rec = unsafe { (*info).exception_record };
            if !rec.is_null() {
                let rec = unsafe { &*rec };
                let name = decode_windows_exception(rec.exception_code);
                let addr = format!("0x{:016x}", rec.exception_address as usize);
                let detail = if rec.exception_code == 0xC000_0005 && rec.number_parameters >= 2 {
                    let op = match rec.exception_information[0] {
                        0 => "reading",
                        1 => "writing",
                        8 => "executing",
                        _ => "accessing",
                    };
                    format!(
                        "{name} (0x{:08X}) while {op} address 0x{:016x}",
                        rec.exception_code, rec.exception_information[1]
                    )
                } else {
                    format!("{name} (0x{:08X})", rec.exception_code)
                };
                (addr, detail)
            } else {
                ("unknown".into(), "native Windows exception (null record)".into())
            }
        } else {
            ("unknown".into(), "native Windows exception (null pointers)".into())
        };
        let thread = std::thread::current();
        let thread_name = thread.name().unwrap_or("unnamed");
        let bt = Backtrace::force_capture().to_string();
        let _ = write_crash_files("Windows Fatal Exception", thread_name, &location, &message, &bt);
        EXCEPTION_CONTINUE_SEARCH
    }

    pub fn install() {
        unsafe {
            SetUnhandledExceptionFilter(Some(filter));
        }
    }
}

/// Installs the live session logger, global `log` bridge, panic hook, and native Windows
/// unhandled exception handler.
pub fn install() {
    let _ = state();
    init_session_log();
    let _ = log::set_logger(&LOGGER).map(|()| log::set_max_level(log::LevelFilter::Info));

    #[cfg(all(windows, not(test)))]
    win_seh::install();

    static PANIC_IN_PROGRESS: AtomicBool = AtomicBool::new(false);
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if PANIC_IN_PROGRESS.swap(true, Ordering::SeqCst) {
            prev(info);
            return;
        }
        let message = if let Some(s) = info.payload().downcast_ref::<&str>() {
            (*s).to_owned()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "non-string panic payload".to_owned()
        };
        let location = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "unknown".into());
        let thread = std::thread::current();
        let thread_name = thread.name().unwrap_or("unnamed");
        let bt = Backtrace::force_capture().to_string();
        let (last_path, _) = write_crash_files("Rust Panic", thread_name, &location, &message, &bt);

        #[cfg(all(windows, not(test)))]
        {
            use windows::core::PCWSTR;
            use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
            let body_text = format!(
                "yub4-tify ran into an unexpected error and had to close.\n\nLocation: {}\nReason: {}\n\nA full crash report was saved to:\n{}\n\nYou can also use Settings → System → About → Copy debug info on next launch to share it in a bug report.",
                sanitize(&location),
                sanitize(&message),
                last_path.display()
            );
            let body: Vec<u16> = body_text.encode_utf16().chain(Some(0)).collect();
            let title: Vec<u16> = "yub4-tify Crash Report".encode_utf16().chain(Some(0)).collect();
            unsafe {
                MessageBoxW(None, PCWSTR(body.as_ptr()), PCWSTR(title.as_ptr()), MB_OK | MB_ICONERROR);
            }
        }
        let _ = last_path;

        prev(info);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_redacts_home_paths_and_tokens() {
        let raw = r#"panic at C:\Users\Alice\AppData\Local\mystify\file.rs and D:\Users\Carol\doc.txt with Bearer BQAbCdEfGhIjKlMnOpQrStUvWxYz123456 and spotify:user:alice123:playlist:xyz and /home/bob/Music/song.flac"#;
        let clean = sanitize(raw);
        assert!(!clean.contains("Alice"), "{clean}");
        assert!(!clean.contains("Carol"), "{clean}");
        assert!(!clean.contains("alice123"), "{clean}");
        assert!(!clean.contains("bob"), "{clean}");
        assert!(!clean.contains("BQAbCdEf"), "{clean}");
        assert!(clean.contains("<home>/AppData"), "{clean}");
        assert!(clean.contains("<home>/doc.txt"), "{clean}");
        assert!(clean.contains("Bearer <redacted>"), "{clean}");
        assert!(clean.contains("spotify:user:<redacted>:playlist:xyz"), "{clean}");
        assert!(clean.contains("<home>/Music/song.flac"), "{clean}");
    }

    #[test]
    fn crash_report_and_summary_capture_location_message_and_frames() {
        let report = format_report(
            "2026-12-28T09:00:00Z",
            "main",
            r"C:\Users\Dev\repo\crates\mystify\src\pages.rs:2723:41",
            "min > max",
            "GPU: TestGPU | route=Album | focused=true",
            &["[+3.2s] route: Album".into()],
            &["[+3.0s] playback: http status 429".into()],
            "   0: yub4_tify::pages::artwork_uv\n   1: rust_glass::app::run",
        );
        assert!(!report.contains("Dev"));
        assert!(report.contains("Kind: Rust Panic"), "{report}");
        assert!(report.contains("--- Runtime Snapshot ---"), "{report}");
        assert!(report.contains("GPU: TestGPU | route=Album | focused=true"), "{report}");
        let summary = extract_summary(&report).unwrap();
        assert!(summary.contains("2026-12-28T09:00:00Z"));
        assert!(summary.contains("pages.rs:2723:41"));
        assert!(summary.contains("min > max"));
        assert!(summary.contains("yub4_tify::pages::artwork_uv"));
    }

    #[test]
    fn corrupted_css_template_is_not_treated_as_crash_report() {
        let bogus = "/* yub4-tify Custom CSS — changes apply immediately (hot-reload)\n * :root { --bg-top: #181825; }\n */";
        assert!(!is_valid_crash_report(bogus));
        assert!(extract_summary(bogus).is_none());
    }

    #[test]
    fn decodes_common_windows_exception_codes() {
        assert_eq!(decode_windows_exception(0xC000_0005), "EXCEPTION_ACCESS_VIOLATION");
        assert_eq!(decode_windows_exception(0xC000_00FD), "EXCEPTION_STACK_OVERFLOW");
        assert_eq!(decode_windows_exception(0xC000_001D), "EXCEPTION_ILLEGAL_INSTRUCTION");
        assert_eq!(decode_windows_exception(0xDEAD_BEEF), "UNKNOWN_NATIVE_EXCEPTION");
    }

    #[test]
    fn recent_events_returns_sanitized_breadcrumbs_in_order() {
        record("test_ev", r"opened C:\Users\Eve\secret");
        record("test_ev", "second spotify:user:eve99");
        let got = recent_events(2);
        assert_eq!(got.len(), 2, "{got:?}");
        assert!(got[0].contains("test_ev: opened <home>/secret"), "{got:?}");
        assert!(got[1].contains("test_ev: second spotify:user:<redacted>"), "{got:?}");
        assert!(!got[0].contains("Eve") && !got[1].contains("eve99"), "{got:?}");
    }
}
