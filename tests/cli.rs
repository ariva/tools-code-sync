mod common;
use common::*;
use std::path::Path;
use std::process::{Command, Output};

fn run(home: &Path, cwd: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_code-sync"))
        .args(args)
        .current_dir(cwd)
        .env("HOME", home)
        .env_remove("XDG_CONFIG_HOME")
        .output()
        .unwrap()
}

fn csync(home: &Path, cwd: &Path, args: &[&str]) -> String {
    let out = run(home, cwd, args);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).to_string()
}

fn setup() -> (
    tempfile::TempDir,
    std::path::PathBuf,
    std::path::PathBuf,
    std::path::PathBuf,
) {
    let tmp = tempfile::tempdir().unwrap();
    let (bare, up) = remote(tmp.path());
    let ws = tmp.path().join("ws");
    for n in ["one", "two"] {
        git(
            tmp.path(),
            &[
                "clone",
                "-q",
                bare.to_str().unwrap(),
                ws.join(n).to_str().unwrap(),
            ],
        );
    }
    let home = tmp.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    (tmp, home, ws, up)
}

#[test]
fn init_global_then_add_from_anywhere_and_sync() {
    let (tmp, home, ws, up) = setup();
    let out = csync(&home, &ws, &["init"]);
    let settings = home.join(".config/code-sync/settings.toml");
    let file = home.join(".config/code-sync/workspaces/ws.toml");
    assert!(settings.is_file(), "{out}");
    assert!(file.is_file(), "{out}");
    assert!(out.contains("(default)"), "{out}");
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(
        text.contains(&format!(
            "root = \"{}\"",
            ws.canonicalize().unwrap().display()
        )),
        "{text}"
    );
    assert!(
        std::fs::read_to_string(&settings)
            .unwrap()
            .contains("default_workspace")
    );

    // outside the tree: the default workspace is used; a clone inside its root gets a relative path
    let out = csync(
        &home,
        tmp.path(),
        &["add", ws.join("one").to_str().unwrap(), "-y"],
    );
    assert!(out.contains("1 repos (1 new)"), "{out}");
    let out = csync(&home, &ws.join("two"), &["add", ".", "-y"]);
    assert!(out.contains("2 repos (1 new)"), "{out}");
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(
        text.contains("path = \"one\"") && text.contains("path = \"two\""),
        "{text}"
    );

    // git@ URL: stored with ssh auth; the clone attempt fails (bogus host) -> exit 1
    let out = run(
        &home,
        tmp.path(),
        &["add", "git@example.invalid:o/r.git", "-y"],
    );
    assert_eq!(out.status.code(), Some(1));
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(
        text.contains("auth = \"ssh\"") && text.contains("url = \"https://example.invalid/o/r\""),
        "{text}"
    );

    commit(&up, "b.txt", "two");
    git(&up, &["push", "-q"]);
    let out = run(&home, tmp.path(), &["sync", "one", "two"]);
    assert!(
        String::from_utf8_lossy(&out.stdout).contains("2 updated"),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert!(
        home.join(".config/code-sync/workspaces/ws.history.json")
            .is_file()
    );

    // same folder name elsewhere -> ws-2; an explicit clashing --name is refused
    let other = tmp.path().join("elsewhere/ws");
    std::fs::create_dir_all(&other).unwrap();
    let out = csync(&home, &other, &["init", "--no-default"]);
    assert!(out.contains("workspaces/ws-2.toml"), "{out}");
    let out = run(&home, &other, &["init", "--name", "ws"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("already covers"));
    let list = csync(&home, tmp.path(), &["workspace", "list"]);
    assert!(list.contains("* ws ") && list.contains("  ws-2 "), "{list}");
    // reruns are no-ops, in both folders
    csync(&home, &ws, &["init"]);
    assert!(csync(&home, &other, &["init"]).contains("ws-2.toml"));
    assert_eq!(
        csync(&home, tmp.path(), &["workspace", "list"])
            .lines()
            .count(),
        2
    );
}

#[test]
fn init_local_is_found_by_walking_up() {
    let (tmp, home, ws, _up) = setup();
    let out = csync(&home, &ws, &["init", "--local", "--format", "json"]);
    assert!(ws.join("code-sync.json").is_file(), "{out}");
    assert!(!out.contains("(default)"), "{out}");
    let out = csync(&home, &ws.join("one"), &["add", "..", "-y"]);
    assert!(out.contains("2 repos (2 new)"), "{out}");
    let out = csync(&home, &ws.join("one"), &["sync"]);
    assert!(out.contains("2 repos"), "{out}");
    assert!(ws.join("code-sync.history.json").is_file());
    // no default, nothing to walk up to -> clear error
    let out = run(&home, tmp.path(), &["add", "x"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("no workspace"));
}
