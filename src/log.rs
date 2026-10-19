//! Per-workspace event log: one line per change (`add`, `move`, `remove`, `set`, `sync`, ...),
//! appended next to the workspace file (`<name>.log`) or wherever its `log` key points. Plain
//! text, UTC timestamp first, so `tail`, `grep` and the `log` command all read it. Logging
//! never fails a command: write errors are dropped.
//! ponytail: append-only, no rotation; lines are short, a year of use is a few hundred KB.

use std::io::Write;
use std::path::Path;

/// Append `kind` and `msg` with the current time. `None` (log disabled) is a no-op.
pub fn event(file: Option<&Path>, kind: &str, msg: &str) {
    let Some(file) = file else { return };
    if let Some(d) = file.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(file)
    {
        let _ = writeln!(f, "{} {kind:<9} {msg}", crate::now());
    }
}

/// The last `n` lines (every line when `n` is 0), oldest first.
pub fn tail(file: &Path, n: usize) -> Vec<String> {
    let text = std::fs::read_to_string(file).unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    let from = if n == 0 {
        0
    } else {
        lines.len().saturating_sub(n)
    };
    lines[from..].iter().map(|l| l.to_string()).collect()
}
