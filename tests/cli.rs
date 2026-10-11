mod common;
use common::*;
use std::process::Command;

fn csync(home: &std::path::Path, cwd: &std::path::Path, args: &[&str]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_code-sync"))
        .args(args)
        .current_dir(cwd)
        .env("HOME", home)
        .env_remove("XDG_CONFIG_HOME")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).to_string()
}

#[test]
fn init_dir_pointing_at_a_repo_imports_that_repo() {
    let tmp = tempfile::tempdir().unwrap();
    let (bare, up) = remote(tmp.path());
    let ws = tmp.path().join("ws");
    let clone = ws.join("one");
    git(
        tmp.path(),
        &[
            "clone",
            "-q",
            bare.to_str().unwrap(),
            clone.to_str().unwrap(),
        ],
    );
    let home = tmp.path().join("home");
    std::fs::create_dir_all(&home).unwrap();

    let out = csync(&home, &ws, &["init", "--dir", "one", "-y"]);
    assert!(out.contains("1 repos (1 new)"), "{out}");
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(ws.join("code-sync.json")).unwrap()).unwrap();
    assert_eq!(json["groups"][0]["url"], ws.to_str().unwrap());
    assert_eq!(json["groups"][0]["repos"][0]["path"], "one");

    commit(&up, "b.txt", "two");
    git(&up, &["push", "-q"]);
    let out = csync(&home, &ws, &["sync"]);
    assert!(out.contains("1 updated"), "{out}");
}

#[test]
fn add_path_and_urls_into_existing_workspace() {
    let tmp = tempfile::tempdir().unwrap();
    let (bare, _up) = remote(tmp.path());
    let ws = tmp.path().join("ws");
    git(
        tmp.path(),
        &[
            "clone",
            "-q",
            bare.to_str().unwrap(),
            ws.join("one").to_str().unwrap(),
        ],
    );
    git(
        tmp.path(),
        &[
            "clone",
            "-q",
            bare.to_str().unwrap(),
            ws.join("two").to_str().unwrap(),
        ],
    );
    let home = tmp.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    csync(&home, &ws, &["init", "one", "-y"]);

    // add a local clone, from a subfolder (workspace found by walking up)
    let out = csync(&home, &ws.join("one"), &["add", "../two", "-y"]);
    assert!(out.contains("2 repos (1 new)"), "{out}");
    // add a URL; the clone attempt fails (no such host) but the repo is stored
    let out = Command::new(env!("CARGO_BIN_EXE_code-sync"))
        .args(["add", "git@example.invalid:o/r.git", "-y"])
        .current_dir(&ws)
        .env("HOME", &home)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(ws.join("code-sync.json")).unwrap()).unwrap();
    let repos: Vec<&serde_json::Value> = json["groups"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|g| g["repos"].as_array().unwrap())
        .collect();
    assert_eq!(repos.len(), 3);
    let r = repos.iter().find(|r| r["name"] == "r").unwrap();
    assert_eq!(r["auth"], "ssh");
    assert_eq!(r["url"], "https://example.invalid/o/r");
    // no workspace anywhere: clear error
    let out = Command::new(env!("CARGO_BIN_EXE_code-sync"))
        .args(["add", "x"])
        .current_dir(tmp.path())
        .env("HOME", &home)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("no workspace"));
}
