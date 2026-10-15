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

#[test]
fn completions_name_the_binary_and_cover_the_commands() {
    let home = tempfile::tempdir().unwrap();
    let bash = csync(home.path(), home.path(), &["completions", "bash"]);
    for w in [
        "init",
        "add",
        "push",
        "sync",
        "status",
        "refresh",
        "workspace",
        "history",
        "completions",
        "--local",
        "--fetch-only",
        "--no-fetch",
        "--include-forks",
        "--clear",
    ] {
        assert!(bash.contains(w), "bash script lacks {w:?}");
    }
    assert!(bash.contains("complete -F _code__sync"), "{bash}");
    let zsh = csync(home.path(), home.path(), &["completions", "zsh"]);
    assert!(
        zsh.contains("#compdef code-sync")
            && zsh.contains("json toml")
            && zsh.contains("\n'*:names")
            && !zsh.contains("'*::"),
        "{zsh}"
    );
    let fish = csync(home.path(), home.path(), &["completions", "fish"]);
    assert!(
        fish.contains("complete -c code-sync")
            && fish.contains("https")
            && fish.contains("using_subcommand completions; and test (count (commandline -opc)) -eq 2\" -f -a \"bash"),
        "{fish}"
    );
    // the short binary gets its own name
    let out = Command::new(env!("CARGO_BIN_EXE_csync"))
        .args(["completions", "bash"])
        .output()
        .unwrap();
    let csync_bash = String::from_utf8_lossy(&out.stdout);
    assert!(
        csync_bash.contains("complete -F _csync") && !csync_bash.contains("_code__sync"),
        "{csync_bash}"
    );
}

#[test]
fn update_migrates_files_and_writes_completions() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    let ws = tmp.path().join("ws");
    std::fs::create_dir_all(&ws).unwrap();
    csync(&home, &ws, &["init"]);
    let out = csync(&home, &ws, &["update", "--shell", "fish"]);
    assert!(
        out.contains("settings: up to date") && out.contains("ws.toml: ok"),
        "{out}"
    );
    for bin in ["code-sync", "csync"] {
        let f = home.join(format!(".config/fish/completions/{bin}.fish"));
        let s = std::fs::read_to_string(&f).unwrap();
        assert!(
            s.contains(&format!("complete -c {bin} ")),
            "{}",
            f.display()
        );
    }
    // shell from $SHELL, zsh goes to ~/.zfunc
    let out = Command::new(env!("CARGO_BIN_EXE_code-sync"))
        .args(["update"])
        .current_dir(&ws)
        .env("HOME", &home)
        .env("SHELL", "/usr/bin/zsh")
        .env_remove("XDG_CONFIG_HOME")
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(home.join(".zfunc/_csync").is_file());
    assert!(String::from_utf8_lossy(&out.stdout).contains("compinit"));
    // an older file is rewritten with the current version
    let f = home.join(".config/code-sync/workspaces/ws.toml");
    let s = std::fs::read_to_string(&f)
        .unwrap()
        .replace("version = 1", "version = 0");
    std::fs::write(&f, s).unwrap();
    csync(&home, &ws, &["update", "--shell", "fish"]);
    assert!(std::fs::read_to_string(&f).unwrap().contains("version = 1"));
}

#[test]
fn dry_add_and_sync_change_nothing() {
    let (tmp, home, ws, _bare) = setup();
    csync(&home, &ws, &["init"]);
    let file = home.join(".config/code-sync/workspaces/ws.toml");
    let before = std::fs::read_to_string(&file).unwrap();
    let out = csync(&home, &ws, &["--dry", "add", "one", "two"]);
    assert!(
        out.contains("add    one") && out.contains("add    two"),
        "{out}"
    );
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        before,
        "dry add saved"
    );
    csync(&home, &ws, &["add", "one", "--yes"]);
    let out = csync(&home, &ws, &["--dry", "sync"]);
    assert!(out.starts_with("pull") || out.starts_with("fetch"), "{out}");
    let out = run(&home, &ws, &["sync", "-n"]);
    assert!(!out.status.success(), "-n is gone");
    drop(tmp);
}
