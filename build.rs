//! Stamps the binary with the short commit hash and the build date, for the
//! `--json` envelope. Both fall back to "unknown" outside a git checkout or
//! without the tools, so the build never fails because of them.

use std::process::Command;

/// Trimmed stdout of a successful command; `None` otherwise.
fn run(cmd: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(cmd).args(args).output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn main() {
    // A build without .git (the Docker images) can be told the hash.
    println!("cargo:rerun-if-env-changed=CODE_SYNC_GIT_HASH");
    let given = std::env::var("CODE_SYNC_GIT_HASH")
        .ok()
        .filter(|h| !h.is_empty() && h != "unknown");
    let hash = match given
        .or_else(|| run("git", &["rev-parse", "--short", "HEAD"]).filter(|h| !h.is_empty()))
    {
        // told from outside, or no git here to ask about local changes
        Some(h) if run("git", &["rev-parse", "--git-dir"]).is_none() => h,
        Some(h) if run("git", &["status", "--porcelain"]).is_some_and(|s| !s.is_empty()) => {
            format!("{h}-dirty")
        }
        Some(h) => h,
        None => "unknown".into(),
    };
    let date = run("date", &["-u", "+%Y-%m-%d"])
        .filter(|d| !d.is_empty())
        .unwrap_or_else(|| "unknown".into());
    println!("cargo:rustc-env=CODE_SYNC_GIT_HASH={hash}");
    println!("cargo:rustc-env=CODE_SYNC_BUILD_DATE={date}");
    if let Some(git_dir) = run("git", &["rev-parse", "--absolute-git-dir"]) {
        println!("cargo:rerun-if-changed={git_dir}/HEAD");
        println!("cargo:rerun-if-changed={git_dir}/index");
    }
}
