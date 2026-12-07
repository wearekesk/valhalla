//! Port of `valhalla/midgard/logging.h` and `src/midgard/logging.cc`.
//!
//! The logger factory (`std_out`, `std_err`, `file`, the null logger `""`) and its
//! output format are kept so log files look like the C++ ones. The extra `tracing`
//! logger type forwards messages to the `tracing` crate instead.
//!
//! C++ chooses the visible levels at compile time (`LOGGING_LEVEL_*`, default INFO);
//! here the `logging_level_*` cargo features pick the default and [`set_level`] can
//! change it at runtime.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::error::MidgardError;
use crate::util::to_int;

/// Severity of a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum LogLevel {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
}

/// Which levels the `log_*!` macros emit (`LOGGING_LEVEL_*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum LoggingLevel {
    None = 0,
    Error = 1,
    Warn = 2,
    Info = 3,
    Debug = 4,
    Trace = 5,
    All = 6,
}

const fn default_logging_level() -> LoggingLevel {
    if cfg!(feature = "logging_level_none") {
        LoggingLevel::None
    } else if cfg!(feature = "logging_level_all") {
        LoggingLevel::All
    } else if cfg!(feature = "logging_level_trace") {
        LoggingLevel::Trace
    } else if cfg!(feature = "logging_level_debug") {
        LoggingLevel::Debug
    } else if cfg!(feature = "logging_level_warn") {
        LoggingLevel::Warn
    } else if cfg!(feature = "logging_level_error") {
        LoggingLevel::Error
    } else {
        LoggingLevel::Info
    }
}

static LEVEL: AtomicU8 = AtomicU8::new(default_logging_level() as u8);

pub fn set_level(level: LoggingLevel) {
    LEVEL.store(level as u8, Ordering::Relaxed);
}

pub fn level() -> LoggingLevel {
    match LEVEL.load(Ordering::Relaxed) {
        0 => LoggingLevel::None,
        1 => LoggingLevel::Error,
        2 => LoggingLevel::Warn,
        3 => LoggingLevel::Info,
        4 => LoggingLevel::Debug,
        5 => LoggingLevel::Trace,
        _ => LoggingLevel::All,
    }
}

/// Whether the macros for `level` currently produce output.
pub fn enabled(level: LogLevel) -> bool {
    let threshold = match level {
        LogLevel::Error => LoggingLevel::Error,
        LogLevel::Warn => LoggingLevel::Warn,
        LogLevel::Info => LoggingLevel::Info,
        LogLevel::Debug => LoggingLevel::Debug,
        LogLevel::Trace => LoggingLevel::Trace,
    };
    LEVEL.load(Ordering::Relaxed) >= threshold as u8
}

pub type LoggingConfig = HashMap<String, String>;

/// A log sink. The default methods make it a null logger.
pub trait Logger: Send + Sync {
    fn log(&self, _message: &str, _level: LogLevel) {}
    fn log_custom(&self, _message: &str, _custom_directive: &str) {}
}

pub type LoggerCreator = fn(&LoggingConfig) -> Result<Box<dyn Logger>, MidgardError>;

struct NullLogger;
impl Logger for NullLogger {}

fn uncolored(level: LogLevel) -> &'static str {
    match level {
        LogLevel::Error => " [ERROR] ",
        LogLevel::Warn => " [WARN] ",
        LogLevel::Info => " [INFO] ",
        LogLevel::Debug => " [DEBUG] ",
        LogLevel::Trace => " [TRACE] ",
    }
}

fn colored(level: LogLevel) -> &'static str {
    match level {
        LogLevel::Error => " \x1b[31;1m[ERROR]\x1b[0m ",
        LogLevel::Warn => " \x1b[33;1m[WARN]\x1b[0m ",
        LogLevel::Info => " \x1b[32;1m[INFO]\x1b[0m ",
        LogLevel::Debug => " \x1b[34;1m[DEBUG]\x1b[0m ",
        LogLevel::Trace => " \x1b[37;1m[TRACE]\x1b[0m ",
    }
}

/// Days since 1970-01-01 to a proleptic Gregorian (year, month, day).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// `std::format("{0:%F} {0:%T}", system_clock::now())`: UTC with nanoseconds.
fn append_timestamp(buffer: &mut String) {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO);
    let secs = now.as_secs() as i64;
    let (y, mo, d) = civil_from_days(secs.div_euclid(86_400));
    let sod = secs.rem_euclid(86_400);
    let _ = write!(
        buffer,
        "{y:04}-{mo:02}-{d:02} {:02}:{:02}:{:02}.{:09}",
        sod / 3600,
        (sod % 3600) / 60,
        sod % 60,
        now.subsec_nanos()
    );
}

fn format_line(message: &str, custom_directive: &str) -> String {
    let mut output = String::with_capacity(message.len() + 64);
    append_timestamp(&mut output);
    output.push_str(custom_directive);
    output.push_str(message);
    output.push('\n');
    output
}

struct StdOutLogger {
    colored: bool,
}

impl Logger for StdOutLogger {
    fn log(&self, message: &str, level: LogLevel) {
        self.log_custom(
            message,
            if self.colored {
                colored(level)
            } else {
                uncolored(level)
            },
        );
    }
    fn log_custom(&self, message: &str, custom_directive: &str) {
        // a single write per line so threads do not interleave within a line
        let output = format_line(message, custom_directive);
        let mut out = std::io::stdout().lock();
        let _ = out.write_all(output.as_bytes());
        let _ = out.flush();
    }
}

struct StdErrLogger {
    colored: bool,
}

impl Logger for StdErrLogger {
    fn log(&self, message: &str, level: LogLevel) {
        self.log_custom(
            message,
            if self.colored {
                colored(level)
            } else {
                uncolored(level)
            },
        );
    }
    fn log_custom(&self, message: &str, custom_directive: &str) {
        let output = format_line(message, custom_directive);
        let mut out = std::io::stderr().lock();
        let _ = out.write_all(output.as_bytes());
        let _ = out.flush();
    }
}

/// Forwards to `tracing` events (target `valhalla`).
struct TracingLogger;

impl Logger for TracingLogger {
    fn log(&self, message: &str, level: LogLevel) {
        match level {
            LogLevel::Error => tracing::error!(target: "valhalla", "{message}"),
            LogLevel::Warn => tracing::warn!(target: "valhalla", "{message}"),
            LogLevel::Info => tracing::info!(target: "valhalla", "{message}"),
            LogLevel::Debug => tracing::debug!(target: "valhalla", "{message}"),
            LogLevel::Trace => tracing::trace!(target: "valhalla", "{message}"),
        }
    }
    fn log_custom(&self, message: &str, custom_directive: &str) {
        tracing::info!(target: "valhalla", "{}{message}", custom_directive.trim());
    }
}

struct FileState {
    file: Option<File>,
    last_reopen: SystemTime,
}

/// File logger with periodic reopen (for external log rotation) and optional rolling.
struct FileLogger {
    file_name: String,
    reopen_interval: Duration,
    log_rolling_enabled: bool,
    max_file_size: i64,
    max_archived_files: i32,
    state: Mutex<FileState>,
}

/// `std::stoul`: leading whitespace, optional sign, at least one digit.
fn stoul(s: &str) -> Option<u64> {
    let t = s.trim_start();
    let (neg, digits) = match t.as_bytes().first() {
        Some(b'-') => (true, &t[1..]),
        Some(b'+') => (false, &t[1..]),
        _ => (false, t),
    };
    let n = digits.bytes().take_while(u8::is_ascii_digit).count();
    if n == 0 {
        return None;
    }
    let v: u64 = digits[..n].parse().ok()?;
    Some(if neg { v.wrapping_neg() } else { v })
}

/// `std::stol`: leading whitespace, optional sign, at least one digit.
fn stol(s: &str) -> Option<i64> {
    let t = s.trim_start();
    let (sign_len, rest) = match t.as_bytes().first() {
        Some(b'-' | b'+') => (1, &t[1..]),
        _ => (0, t),
    };
    let n = rest.bytes().take_while(u8::is_ascii_digit).count();
    if n == 0 {
        return None;
    }
    t[..sign_len + n].parse().ok()
}

impl FileLogger {
    fn new(config: &LoggingConfig) -> Result<Self, MidgardError> {
        let file_name = config
            .get("file_name")
            .ok_or_else(|| MidgardError::Runtime("No output file provided to file logger".into()))?
            .clone();

        let mut reopen_interval = Duration::from_secs(300);
        if let Some(interval) = config.get("reopen_interval") {
            let secs = stoul(interval).ok_or_else(|| {
                MidgardError::Runtime(format!("{interval} is not a valid reopen interval"))
            })?;
            reopen_interval = Duration::from_secs(secs);
        }

        let mut max_file_size = 0i64;
        let mut max_archived_files = 0i32;
        if let Some(size) = config.get("max_file_size").filter(|s| !s.is_empty()) {
            max_file_size = stol(size).filter(|v| *v >= 0).ok_or_else(|| {
                MidgardError::Runtime(format!("{size} is not a valid max_file_size"))
            })?;
        }
        if let Some(archives) = config.get("max_archived_files").filter(|s| !s.is_empty()) {
            max_archived_files = to_int::<i32>(archives)
                .ok()
                .filter(|v| *v >= 0)
                .ok_or_else(|| {
                    MidgardError::Runtime(format!("{archives} is not a valid max_archived_files"))
                })?;
        }

        let logger = Self {
            file_name,
            reopen_interval,
            log_rolling_enabled: max_file_size > 0 && max_archived_files > 0,
            max_file_size,
            max_archived_files,
            state: Mutex::new(FileState {
                file: None,
                last_reopen: UNIX_EPOCH,
            }),
        };
        logger.reopen()?;
        Ok(logger)
    }

    fn ensure_directory_exists(&self) -> Result<(), MidgardError> {
        if let Some(parent) = Path::new(&self.file_name).parent()
            && !parent.as_os_str().is_empty()
            && !parent.is_dir()
        {
            std::fs::create_dir_all(parent).map_err(|_| {
                MidgardError::Runtime(format!(
                    "Cannot create directory for log file: {}",
                    parent.display()
                ))
            })?;
        }
        Ok(())
    }

    fn open(&self) -> Result<File, MidgardError> {
        self.ensure_directory_exists()?;
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.file_name)
            .map_err(|_| {
                MidgardError::Runtime(format!("Cannot create log file: {}", self.file_name))
            })
    }

    fn reopen(&self) -> Result<(), MidgardError> {
        let now = SystemTime::now();
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if now
            .duration_since(state.last_reopen)
            .unwrap_or(Duration::ZERO)
            > self.reopen_interval
        {
            state.last_reopen = now;
            state.file = None;
            state.file = Some(self.open()?);
            state.last_reopen = SystemTime::now();
        }
        Ok(())
    }

    fn check_roll_log(&self) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let size = state
            .file
            .as_ref()
            .and_then(|f| f.metadata().ok())
            .map(|m| m.len());
        if let Some(current_size) = size
            && current_size as i64 > self.max_file_size
        {
            let _ = self.roll_log(&mut state);
        }
    }

    fn roll_log(&self, state: &mut FileState) -> Result<(), MidgardError> {
        state.file = None;

        let mut highest = 0;
        for i in 1..self.max_archived_files {
            if Path::new(&format!("{}.{i}", self.file_name)).exists() {
                highest = i;
            } else {
                break;
            }
        }

        for i in (1..=highest).rev() {
            let old_file = format!("{}.{i}", self.file_name);
            let new_file = format!("{}.{}", self.file_name, i + 1);
            if Path::new(&new_file).exists() {
                let _ = std::fs::remove_file(&new_file);
            }
            let _ = std::fs::rename(&old_file, &new_file);
        }

        if Path::new(&self.file_name).exists() {
            let _ = std::fs::rename(&self.file_name, format!("{}.1", self.file_name));
        }

        state.file = Some(self.open()?);
        state.last_reopen = SystemTime::now();
        Ok(())
    }
}

impl Logger for FileLogger {
    fn log(&self, message: &str, level: LogLevel) {
        self.log_custom(message, uncolored(level));
    }

    fn log_custom(&self, message: &str, custom_directive: &str) {
        if self.log_rolling_enabled {
            self.check_roll_log();
        }
        let output = format_line(message, custom_directive);
        {
            let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(file) = state.file.as_mut() {
                let _ = file.write_all(output.as_bytes());
                let _ = file.flush();
            }
        }
        let _ = self.reopen();
    }
}

fn factory() -> &'static Mutex<HashMap<String, LoggerCreator>> {
    static FACTORY: OnceLock<Mutex<HashMap<String, LoggerCreator>>> = OnceLock::new();
    FACTORY.get_or_init(|| {
        let mut m: HashMap<String, LoggerCreator> = HashMap::new();
        m.insert(String::new(), |_| Ok(Box::new(NullLogger)));
        m.insert("std_out".into(), |c| {
            Ok(Box::new(StdOutLogger {
                colored: c.get("color").is_some_and(|v| v == "true"),
            }))
        });
        m.insert("std_err".into(), |c| {
            Ok(Box::new(StdErrLogger {
                colored: c.get("color").is_some_and(|v| v == "true"),
            }))
        });
        m.insert("file".into(), |c| Ok(Box::new(FileLogger::new(c)?)));
        m.insert("tracing".into(), |_| Ok(Box::new(TracingLogger)));
        Mutex::new(m)
    })
}

/// Register a custom logger type; false if the name is taken.
pub fn register_logger(name: &str, creator: LoggerCreator) -> bool {
    let mut f = factory().lock().unwrap_or_else(PoisonError::into_inner);
    if f.contains_key(name) {
        return false;
    }
    f.insert(name.to_string(), creator);
    true
}

/// `LoggerFactory::Produce`
pub fn produce(config: &LoggingConfig) -> Result<Box<dyn Logger>, MidgardError> {
    let ty = config.get("type").ok_or_else(|| {
        MidgardError::Runtime("Logging factory configuration requires a type of logger".into())
    })?;
    let creator = factory()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(ty)
        .copied();
    match creator {
        Some(c) => c(config),
        None => Err(MidgardError::Runtime(format!(
            "Couldn't produce logger for type: {ty}"
        ))),
    }
}

fn singleton() -> &'static Mutex<Option<Arc<dyn Logger>>> {
    static SINGLETON: OnceLock<Mutex<Option<Arc<dyn Logger>>>> = OnceLock::new();
    SINGLETON.get_or_init(|| Mutex::new(None))
}

fn default_config() -> LoggingConfig {
    HashMap::from([
        ("type".to_string(), "std_out".to_string()),
        ("color".to_string(), "true".to_string()),
    ])
}

/// The process wide logger. Like the C++ function-local static, the first successful
/// call decides the logger and later configs are ignored.
pub fn get_logger_with(config: &LoggingConfig) -> Result<Arc<dyn Logger>, MidgardError> {
    let mut s = singleton().lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(l) = s.as_ref() {
        return Ok(Arc::clone(l));
    }
    let l: Arc<dyn Logger> = Arc::from(produce(config)?);
    *s = Some(Arc::clone(&l));
    Ok(l)
}

/// The process wide logger, created as a colored `std_out` logger if not configured.
pub fn get_logger() -> Arc<dyn Logger> {
    get_logger_with(&default_config()).unwrap_or_else(|_| Arc::new(NullLogger))
}

pub fn log(message: &str, level: LogLevel) {
    get_logger().log(message, level);
}

/// `Log(message, custom_directive)`; C++ defaults the directive to `" [TRACE] "`.
pub fn log_custom(message: &str, custom_directive: &str) {
    get_logger().log_custom(message, custom_directive);
}

pub fn configure(config: &LoggingConfig) -> Result<(), MidgardError> {
    get_logger_with(config).map(|_| ())
}

/// Configure from the top level `logging` object of a JSON config
/// (`ConfigureFromPtree`); without one the default logger is kept.
pub fn configure_from_json(config: &serde_json::Value) -> Result<(), MidgardError> {
    if let Some(serde_json::Value::Object(section)) = config.get("logging") {
        let map: LoggingConfig = section
            .iter()
            .map(|(k, v)| {
                let data = match v {
                    serde_json::Value::String(s) => s.clone(),
                    serde_json::Value::Number(n) => n.to_string(),
                    serde_json::Value::Bool(b) => b.to_string(),
                    serde_json::Value::Null
                    | serde_json::Value::Array(_)
                    | serde_json::Value::Object(_) => String::new(),
                };
                (k.clone(), data)
            })
            .collect();
        return configure(&map);
    }
    crate::log_warn!("No top-level 'logging' section in config, using default logger.");
    Ok(())
}

#[doc(hidden)]
pub mod detail {
    use super::{LogLevel, enabled, log};

    #[inline]
    pub fn emit(level: LogLevel, message: impl FnOnce() -> String) {
        if enabled(level) {
            log(&message(), level);
        }
    }
}

/// `LOG_ERROR`: one argument is passed through verbatim, more are `format!`ed.
#[macro_export]
macro_rules! log_error {
    ($msg:expr $(,)?) => {
        $crate::logging::detail::emit($crate::logging::LogLevel::Error, || ::std::string::ToString::to_string(&$msg))
    };
    ($fmt:literal, $($arg:tt)+) => {
        $crate::logging::detail::emit($crate::logging::LogLevel::Error, || format!($fmt, $($arg)+))
    };
}

/// `LOG_WARN`
#[macro_export]
macro_rules! log_warn {
    ($msg:expr $(,)?) => {
        $crate::logging::detail::emit($crate::logging::LogLevel::Warn, || ::std::string::ToString::to_string(&$msg))
    };
    ($fmt:literal, $($arg:tt)+) => {
        $crate::logging::detail::emit($crate::logging::LogLevel::Warn, || format!($fmt, $($arg)+))
    };
}

/// `LOG_INFO`
#[macro_export]
macro_rules! log_info {
    ($msg:expr $(,)?) => {
        $crate::logging::detail::emit($crate::logging::LogLevel::Info, || ::std::string::ToString::to_string(&$msg))
    };
    ($fmt:literal, $($arg:tt)+) => {
        $crate::logging::detail::emit($crate::logging::LogLevel::Info, || format!($fmt, $($arg)+))
    };
}

/// `LOG_DEBUG`
#[macro_export]
macro_rules! log_debug {
    ($msg:expr $(,)?) => {
        $crate::logging::detail::emit($crate::logging::LogLevel::Debug, || ::std::string::ToString::to_string(&$msg))
    };
    ($fmt:literal, $($arg:tt)+) => {
        $crate::logging::detail::emit($crate::logging::LogLevel::Debug, || format!($fmt, $($arg)+))
    };
}

/// `LOG_TRACE`: prefixed with `file:line: `.
#[macro_export]
macro_rules! log_trace {
    ($msg:expr $(,)?) => {
        $crate::logging::detail::emit($crate::logging::LogLevel::Trace, || {
            format!("{}:{}: {}", file!(), line!(), ::std::string::ToString::to_string(&$msg))
        })
    };
    ($fmt:literal, $($arg:tt)+) => {
        $crate::logging::detail::emit($crate::logging::LogLevel::Trace, || {
            format!("{}:{}: {}", file!(), line!(), format!($fmt, $($arg)+))
        })
    };
}

/// `LOGLN_ERROR`: prefixed with `file:line: `.
#[macro_export]
macro_rules! logln_error {
    ($($arg:tt)+) => {
        $crate::logging::detail::emit($crate::logging::LogLevel::Error, || {
            format!("{}:{}: {}", file!(), line!(), $crate::__log_message!($($arg)+))
        })
    };
}

/// `LOGLN_WARN`
#[macro_export]
macro_rules! logln_warn {
    ($($arg:tt)+) => {
        $crate::logging::detail::emit($crate::logging::LogLevel::Warn, || {
            format!("{}:{}: {}", file!(), line!(), $crate::__log_message!($($arg)+))
        })
    };
}

/// `LOGLN_INFO`
#[macro_export]
macro_rules! logln_info {
    ($($arg:tt)+) => {
        $crate::logging::detail::emit($crate::logging::LogLevel::Info, || {
            format!("{}:{}: {}", file!(), line!(), $crate::__log_message!($($arg)+))
        })
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __log_message {
    ($msg:expr $(,)?) => {
        ::std::string::ToString::to_string(&$msg)
    };
    ($fmt:literal, $($arg:tt)+) => {
        format!($fmt, $($arg)+)
    };
}
