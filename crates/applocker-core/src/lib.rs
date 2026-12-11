pub mod auth;
pub mod names;
pub mod paths;
pub mod proto;
pub mod store;
pub mod ui;
pub mod util;

/// True in debug builds or in release builds compiled with `--features diag`.
/// When false the compiler removes every dlog! call and its strings.
pub const DIAG: bool = cfg!(any(debug_assertions, feature = "diag"));

/// Debug only log line (paths, command lines, PIDs...). Compiled out in release.
#[macro_export]
macro_rules! dlog {
    ($($arg:tt)*) => {
        if $crate::DIAG {
            $crate::util::log(&format!($($arg)*));
        }
    };
}

/// Returns details only for debug build
pub fn detail(s: &str) -> String {
    if DIAG {
        s.to_string()
    } else {
        String::new()
    }
}
