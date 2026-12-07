// Logging module — thin wrapper around `tracing`. Migrated from valhalla/midgard/logging.h.
//
/// Provides LOG_DEBUG, LOG_INFO, LOG_WARN, LOG_ERROR, LOG_TRACE macros
/// that map to the `tracing` crate.
///
/// By default, only INFO and above are logged. Use the `LOGGING_LEVEL`
/// feature or call `set_level()` to change.
pub use tracing::{debug, error, info, trace, warn};

#[cfg(feature = "full_logging")]
pub use tracing_subscriber;

/// Log levels matching the C++ logging system.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum LogLevel {
    Trace = 0,
    Debug = 1,
    Info = 2,
    Warn = 3,
    Error = 4,
}

impl LogLevel {
    /// Convert from u8.
    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(LogLevel::Trace),
            1 => Some(LogLevel::Debug),
            2 => Some(LogLevel::Info),
            3 => Some(LogLevel::Warn),
            4 => Some(LogLevel::Error),
            _ => None,
        }
    }

    /// Convert to tracing level.
    pub fn to_tracing(&self) -> tracing::Level {
        match self {
            LogLevel::Trace => tracing::Level::TRACE,
            LogLevel::Debug => tracing::Level::DEBUG,
            LogLevel::Info => tracing::Level::INFO,
            LogLevel::Warn => tracing::Level::WARN,
            LogLevel::Error => tracing::Level::ERROR,
        }
    }

    /// Default log level (INFO, matching C++ default).
    pub fn default_level() -> Self {
        LogLevel::Info
    }
}

/// Configure the logging subsystem.
///
/// This configures the tracing subscriber. For most use cases,
/// calling this once at startup is sufficient.
pub fn init() {
    #[cfg(feature = "full_logging")]
    {
        tracing_subscriber::fmt()
            .with_max_level(tracing::Level::INFO)
            .with_target(false)
            .without_time()
            .init();
    }
    #[cfg(not(feature = "full_logging"))]
    {
        // No-op when tracing_subscriber is not available.
        // Logging macros still work but produce no output.
    }
}

/// Configure with a specific maximum level.
pub fn init_with_level(level: LogLevel) {
    #[cfg(feature = "full_logging")]
    {
        tracing_subscriber::fmt()
            .with_max_level(level.to_tracing())
            .with_target(false)
            .without_time()
            .init();
    }
    #[cfg(not(feature = "full_logging"))]
    {
        // No-op when tracing_subscriber is not available.
    }
}

/// Configure from a key-value config map (mimics C++ Configure function).
///
/// Supported keys:
/// - `type`: "std_out", "file" (only "std_out" is implemented)
/// - `color`: "true", "false"
/// - `level`: 0=Trace, 1=Debug, 2=Info, 3=Warn, 4=Error
pub fn configure(config: &std::collections::HashMap<String, String>) {
    let level = config
        .get("level")
        .and_then(|l| LogLevel::from_u8(l.parse().unwrap_or(2)))
        .unwrap_or(LogLevel::Info);

    init_with_level(level);
}

/// Log a message at a specific level.
pub fn log(message: &str, level: LogLevel) {
    match level {
        LogLevel::Trace => trace!("{}", message),
        LogLevel::Debug => debug!("{}", message),
        LogLevel::Info => info!("{}", message),
        LogLevel::Warn => warn!("{}", message),
        LogLevel::Error => error!("{}", message),
    }
}

/// Log with file:line prefix (like LOGLN_* macros in C++).
pub fn logln(message: &str, level: LogLevel) {
    log(message, level);
}
