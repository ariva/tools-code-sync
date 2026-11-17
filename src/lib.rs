//! code-sync: keep a set of git repositories cloned and up to date.
//!
//! Library side of the `code-sync` / `csync` binaries so that integration
//! tests can drive every module without a terminal.

pub mod config;
pub mod faq;
pub mod git;
pub mod github;
pub mod history;
pub mod info;
pub mod log;
pub mod sync;
pub mod tui;

/// Current time as `YYYY-MM-DDTHH:MM:SSZ`.
pub fn now() -> String {
    jiff::Timestamp::now()
        .strftime("%Y-%m-%dT%H:%M:%SZ")
        .to_string()
}
