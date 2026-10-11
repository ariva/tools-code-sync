//! `code-sync.history.json`: the last 50 sync runs, newest first.

use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const KEEP: usize = 50;

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct Run {
    pub started_at: String,
    pub duration_ms: u64,
    pub total: usize,
    pub updated: usize,
    pub failed: usize,
    pub skipped: usize,
    pub cloned: usize,
}

pub fn read(file: &Path) -> Vec<Run> {
    std::fs::read_to_string(file)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

pub fn append(file: &Path, run: Run) -> Result<()> {
    let mut all = read(file);
    all.insert(0, run);
    all.truncate(KEEP);
    crate::config::save(file, &all)
}
