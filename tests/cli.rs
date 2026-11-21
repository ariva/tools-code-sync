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
    assert!(
        list.contains("*> w1   ws ") && list.contains("   w2   ws-2 "),
        "ids in registry order, default = current from outside every root: {list}"
    );
    assert!(
        std::fs::read_to_string(&settings)
            .unwrap()
            .contains("[ids]"),
        "ids are stored in the settings file"
    );
    assert!(
        csync(&home, tmp.path(), &["workspace", "renumber"]).contains("   w2   ws-2 "),
        "nothing to renumber yet"
    );
    // inside a registered root that is not the default, that workspace is the current one
    let list = csync(&home, &other, &["workspace", "list"]);
    assert!(
        list.contains("*  w1   ws ") && list.contains(" > w2   ws-2 "),
        "{list}"
    );
    assert!(
        csync(&home, &other, &["ls"]).starts_with("workspace ws-2\n"),
        "commands in the folder use it without -w"
    );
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
    // no default, nothing to walk up to, but one registered workspace: that one is used
    // (a terminal with several would get the picker; a pipe takes the default)
    let out = csync(&home, tmp.path(), &["list"]);
    assert!(out.contains(" one ") && out.contains(" two "), "{out}");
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
        "faq",
        "config",
        "log",
        "list",
        "ls",
        "--all-workspaces",
        "--all",
        "--local",
        "--fetch-only",
        "--no-fetch",
        "--include-forks",
        "--clear",
    ] {
        assert!(bash.contains(w), "bash script lacks {w:?}");
    }
    assert!(bash.contains("complete -F _code__sync"), "{bash}");
    // a command offers only what it can use: no workspace selectors on faq / completions /
    // update, no `--dry` after a command (it goes before), no internal `--names`
    let block = |name: &str| -> String {
        let label = format!("        code__sync__subcmd__{name})\n");
        let start = bash
            .find(&label)
            .unwrap_or_else(|| panic!("no block {name}"));
        bash[start..].lines().nth(1).unwrap().to_string()
    };
    for b in ["faq", "completions", "update"] {
        let opts = block(b);
        assert!(
            !opts.contains("--workspace") && !opts.contains(" -w ") && !opts.contains("--config"),
            "{b}: {opts}"
        );
    }
    assert!(block("faq").contains("--json") && block("faq").contains("--verbose"));
    assert!(!block("init").contains("--dry") && !block("sync").contains("--dry"));
    assert!(
        bash.contains(" --dry ") || bash.contains("--dry --"),
        "top level keeps --dry"
    );
    assert!(!block("workspace__subcmd__list").contains("--names"));
    assert!(
        block("completions").ends_with("bash zsh fish\""),
        "{}",
        block("completions")
    );
    // flag forms reach the command's block; repo names come from the binary for repo commands
    assert!(
        bash.contains("            code__sync,-l)\n                cmd=\"code__sync__subcmd__list\"")
            && bash.contains("            code__sync,--log)\n                cmd=\"code__sync__subcmd__log\"")
            && bash.contains("            code__sync__subcmd__workspace,-d)\n                cmd=\"code__sync__subcmd__workspace__subcmd__default\"")
            && bash.contains("            code__sync__subcmd__workspace,-a)\n"),
        "flag dispatch: {bash}"
    );
    assert!(
        bash.starts_with("_code__sync_repos() {")
            && bash.contains("code-sync \"${args[@]}\" list --names 2>/dev/null"),
        "{bash}"
    );
    for b in ["list", "sync", "status", "set", "rename"] {
        let label = format!("        code__sync__subcmd__{b})\n");
        let start = bash.find(&label).unwrap();
        let end = start + bash[start..].find("\n            ;;\n").unwrap();
        assert!(
            bash[start..end].contains("compgen -W \"${opts} $(_code__sync_repos)\" -- \"${cur}\"")
                && !bash[start..end]
                    .lines()
                    .any(|l| l.contains("opts=") && l.contains("--names")),
            "{b} offers repo names, not the helper flag"
        );
    }
    // dynamic parts: workspace names and ids from the binary, flag forms in the word lists
    let dynamic = "$(code-sync workspace list --names 2>/dev/null)";
    assert!(
        bash.matches(dynamic).count() > 20
            && bash.contains(&format!("{dynamic} -l -d -a -n -r"))
            && bash.contains("opts=\"-I -a -m -s -p -l -i -S -r -C -u -H -f -v -c -w -V -Q -h"),
        "{bash}"
    );
    let zsh = csync(home.path(), home.path(), &["completions", "zsh"]);
    let zsh_faq = zsh
        .split("\n(faq)\n")
        .nth(1)
        .and_then(|s| s.split("&& ret=0").next())
        .unwrap();
    assert!(
        !zsh_faq.contains("--workspace=")
            && !zsh_faq.contains("'-c+[")
            && zsh_faq.contains("'--json["),
        "{zsh_faq}"
    );
    assert!(
        !zsh.contains("'--names["),
        "hidden helper flag stays hidden"
    );
    assert!(
        zsh.contains("_code-sync_repos() {")
            && zsh.contains("$(code-sync $sel list --names 2>/dev/null)")
            && zsh.contains(":_code-sync_repos' \\")
            && !zsh.contains("'*:targets -- https/git@/ssh URLs, or paths (one clone, or a folder of clones):_code-sync_repos"),
        "zsh repo names on the repo positionals, not on add: {zsh}"
    );
    assert!(
        zsh.contains("#compdef code-sync")
            && zsh.contains("_code-sync_workspaces() {")
            && zsh.contains(":PATH|NAME|ID:_code-sync_workspaces'")
            && zsh.contains("'::target:_code-sync_workspaces'")
            && zsh.contains("':old -- Current name or path:_code-sync_workspaces'")
            && zsh.contains("json toml")
            && zsh.contains("\n'*:names")
            && !zsh.contains("'*::"),
        "{zsh}"
    );
    let fish = csync(home.path(), home.path(), &["completions", "fish"]);
    assert!(
        !fish.contains("using_subcommand faq\" -s w -l workspace")
            && !fish.contains("using_subcommand completions\" -s c -l config")
            && !fish.contains(" -l names")
            && fish.contains("using_subcommand faq\" -l json"),
        "{fish}"
    );
    assert!(
        fish.contains("function __fish_code_sync_repos")
            && fish.contains("using_subcommand sync\" -f -a \"(__fish_code_sync_repos)\"")
            && !fish.contains("using_subcommand add\" -f -a \"(__fish_code_sync_repos)\"")
            && !fish.contains(" -l names"),
        "{fish}"
    );
    assert!(
        fish.contains("complete -c code-sync")
            && fish.contains("-s w -l workspace -d ")
            && fish.matches(" -r -f -a \"(code-sync workspace list --names 2>/dev/null)\"").count() > 15
            && fish.contains("__fish_seen_subcommand_from default activate switch rename\" -f -a \"(code-sync workspace list --names 2>/dev/null)\"")
            && fish.contains("    or begin\n        set -e cmd[-1]\n        argparse -s (__fish_code_sync_global_optspecs)")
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
        csync_bash.contains("complete -F _csync")
            && !csync_bash.contains("_code__sync")
            && csync_bash.contains("$(csync workspace list --names 2>/dev/null)"),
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

#[test]
fn ls_lists_the_file_without_git() {
    let (_tmp, home, ws, _up) = setup();
    csync(&home, &ws, &["init"]);
    csync(&home, &ws, &["add", "one", "two", "-y"]);
    let out = csync(&home, &ws, &["ls"]);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines[0], "workspace ws", "{out}");
    assert!(
        lines[1].starts_with("config    ") && lines[1].ends_with("ws.toml"),
        "{out}"
    );
    assert!(lines[2].starts_with("root      "), "{out}");
    assert!(lines[4].starts_with("no.  sync group name"), "{out}");
    assert!(lines[5].starts_with("1    yes  "), "sync column: {out}");
    assert!(
        lines[5].starts_with("1    yes  -     ") && lines[5].contains(" up-to-date "),
        "{out}"
    );
    assert!(lines[6].contains(" two"), "{out}");
    assert_eq!(lines.len(), 7);
    let one = csync(&home, &ws, &["list", "one"]);
    assert_eq!(one.lines().count(), 6);
    // sorted by name by default, --asc says so, --desc reverses, --order file keeps the file order
    let names = |out: String| -> Vec<String> {
        out.lines()
            .skip(5)
            .map(|l| l.split_whitespace().nth(3).unwrap().to_string()) // no. sync group name
            .collect()
    };
    assert_eq!(names(csync(&home, &ws, &["list"])), ["one", "two"]);
    assert_eq!(names(csync(&home, &ws, &["list", "--asc"])), ["one", "two"]);
    assert!(
        !run(&home, &ws, &["list", "--asc", "--desc"])
            .status
            .success()
    );
    assert_eq!(
        names(csync(&home, &ws, &["list", "--desc"])),
        ["two", "one"]
    );
    assert_eq!(
        names(csync(&home, &ws, &["list", "--order", "path", "--desc"])),
        ["two", "one"]
    );
    assert_eq!(
        names(csync(&home, &ws, &["list", "--order", "file"]))[0],
        names(csync(&home, &ws, &["ls", "--order", "state"]))[0]
    );
    let json = csync(&home, &ws, &["--json", "ls"]);
    assert!(
        json.contains("\"workspace\": \"ws\"")
            && json.contains("\"no\": 1")
            && json.contains("\"path\": \"two\""),
        "{json}"
    );
    // a word is a part of the name (or nickname, group, path), not an exact name
    assert_eq!(names(csync(&home, &ws, &["ls", "tw"])), ["two"]);
    assert_eq!(
        names(csync(&home, &ws, &["ls", "ON", "two"])),
        ["one", "two"]
    );
    assert!(
        csync(&home, &ws, &["ls", "nope"]).ends_with("no repo matches \"nope\"\n"),
        "no match is not an error"
    );
    // every registered workspace: one table, workspace first, in registry order
    let other = ws.join("other");
    std::fs::create_dir_all(&other).unwrap();
    csync(&home, &other, &["init", "--no-default"]);
    // a clone inside `other`'s root, so its path stays relative (a random temp path could
    // contain any word tested below)
    git(
        &ws,
        &[
            "clone",
            "-q",
            _tmp.path().join("remote.git").to_str().unwrap(),
            other.join("three").to_str().unwrap(),
        ],
    );
    csync(&home, &other, &["add", "three", "-y"]);
    let out = csync(&home, &ws, &["list", "--all"]);
    let lines: Vec<&str> = out.lines().collect();
    assert!(lines[0].starts_with("no.  sync workspace "), "{out}");
    assert_eq!(lines.len(), 1 + 2 + 1, "{out}");
    assert!(
        lines[1].starts_with("1    yes  ws ") && lines[3].starts_with("3    yes  other "),
        "{out}"
    );
    assert_eq!(out, csync(&home, &ws, &["-l", "--all-workspaces"]));
    // words: part of the workspace name or id, or of the repo name (case-insensitive, all words)
    let rows = |args: &[&str]| -> Vec<String> {
        csync(&home, &ws, args)
            .lines()
            .skip(1)
            .map(|l| {
                // no. workspace group name (the sync column in between left out)
                let t: Vec<&str> = l.split_whitespace().collect();
                format!("{} {} {} {}", t[0], t[2], t[3], t[4])
            })
            .collect()
    };
    assert_eq!(
        rows(&["-l", "--all", "OTH"]),
        ["1 other - three"],
        "workspace part"
    );
    assert_eq!(
        rows(&["-l", "--all", "w1"]),
        ["1 ws - one", "2 ws - two"],
        "workspace id"
    );
    assert_eq!(
        rows(&["-l", "--all", "t"]),
        ["1 ws - two", "2 other - three"],
        "repo part"
    );
    assert_eq!(
        rows(&["-l", "--all", "on", "oth"]),
        ["1 ws - one", "2 other - three"],
        "any word"
    );
    assert_eq!(
        csync(&home, &ws, &["-l", "--all", "zzz"]).trim(),
        "no repo or workspace matches \"zzz\""
    );
    // `move` from inside `other`: `one` lives in `ws`, so that is the source and `other` the
    // destination; the plan says so, `-y` answers the question
    let dry = csync(&home, &other, &["--dry", "move", "one", "--into", "."]);
    assert!(
        dry.starts_with("[one] belongs to workspace [ws]; moving it to workspace [other]\n")
            && dry.contains("\nmove   one\nworkspace: ws:one -> other:one\n")
            && dry.contains(&format!(
                "\nfolder:    {} -> {}\n",
                ws.join("one").display(),
                other.join("one").display()
            ))
            && !dry.contains("stays, entry moves"),
        "{dry}"
    );
    assert!(ws.join("one/.git").is_dir(), "dry run moved nothing");
    // the last word is the folder when neither --into nor --to is given
    assert_eq!(
        dry,
        csync(&home, &other, &["--dry", "move", "one", "."]),
        "positional DIR"
    );
    let err = run(&home, &other, &["move", "one"]);
    assert!(
        !err.status.success()
            && String::from_utf8_lossy(&err.stderr).contains("where to? `move one DIR`"),
        "a lone name has no destination"
    );
    let out = csync(&home, &other, &["move", "one", "--into", ".", "-y"]);
    assert!(out.contains("1 repos moved"), "{out}");
    assert!(other.join("one/.git").is_dir() && !ws.join("one").exists());
    assert_eq!(names(csync(&home, &other, &["ls", "one"])), ["one"]);
    // the event log: next to each workspace file, both sides of the move wrote a line
    let log_ws = home.join(".config/code-sync/workspaces/ws.log");
    let log_other = home.join(".config/code-sync/workspaces/other.log");
    let text_ws = std::fs::read_to_string(&log_ws).unwrap();
    let text_other = std::fs::read_to_string(&log_other).unwrap();
    assert!(
        text_ws.contains(" init      workspace created, root ")
            && text_ws.contains(" add       2 new: one, two (one two)")
            && text_ws.contains(" move-out  one one -> workspace other (one)"),
        "{text_ws}"
    );
    assert!(
        text_other.contains(" move-in   one one <- workspace ws (one)"),
        "{text_other}"
    );
    assert!(
        text_ws
            .lines()
            .all(|l| l.len() > 21 && l.as_bytes()[19] == b'Z' && l.as_bytes()[20] == b' '),
        "timestamp first: {text_ws}"
    );
    let shown = csync(&home, &ws, &["log"]);
    assert!(
        shown.starts_with(&format!("log {}\n", log_ws.display()))
            && shown.trim_end().ends_with("-> workspace other (one)"),
        "{shown}"
    );
    assert_eq!(csync(&home, &ws, &["--log", "-n", "1"]).lines().count(), 2);
    assert_eq!(
        csync(&home, &ws, &["log", "--path"]).trim(),
        log_ws.display().to_string()
    );
    // --set: a relative path counts from the workspace file's folder; "" turns it off
    assert!(csync(&home, &ws, &["log", "--set", "logs/ws.txt"]).contains("logs/ws.txt"));
    csync(&home, &ws, &["set", "two", "--group", "lab"]);
    let custom = home.join(".config/code-sync/workspaces/logs/ws.txt");
    let text = std::fs::read_to_string(&custom).unwrap();
    assert!(
        text.contains(" workspace log file ")
            && text.contains(" set       two group \"\" -> \"lab\""),
        "{text}"
    );
    assert!(csync(&home, &ws, &["log", "--set", ""]).starts_with("log off"));
    assert!(csync(&home, &ws, &["log"]).starts_with("log off"));
    assert!(csync(&home, &ws, &["log", "--set", "default"]).contains("ws.log"));
    let (v, _) = {
        let out = run(&home, &ws, &["--json", "config"]);
        let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        (v, ())
    };
    assert!(
        v["data"]["log"].as_str().unwrap().ends_with("ws.log"),
        "{v}"
    );
    assert!(
        !run(&home, &other, &["move", "nowhere", "--into", "."])
            .status
            .success(),
        "a name in no workspace is still an error"
    );
    let json = csync(&home, &ws, &["--json", "list", "--all", "oth"]);
    let v: serde_json::Value = serde_json::from_str(&json).unwrap();
    let other_names: Vec<&str> = v["data"][1]["repos"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["name"].as_str().unwrap())
        .collect();
    assert!(
        v["data"][0]["repos"].as_array().unwrap().is_empty() && other_names == ["one", "three"],
        "{json}"
    );
    let json = csync(&home, &ws, &["--json", "list", "--all"]);
    let v: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert!(
        v["data"].is_array() && json.contains("\"workspace\": \"other\""),
        "{json}"
    );
}

/// Every `--json` run is one document: tool block, command path, options, workspace,
/// timing, then the command's `data`; errors land in the same envelope.
#[test]
fn json_envelope_on_every_command() {
    let (_tmp, home, ws, _up) = setup();
    let doc = |args: &[&str]| -> (serde_json::Value, bool) {
        let out = run(&home, &ws, args);
        let text = String::from_utf8_lossy(&out.stdout);
        let v: serde_json::Value =
            serde_json::from_str(&text).unwrap_or_else(|e| panic!("{args:?}: {e}\n{text}"));
        let keys: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
        let want = [
            "code-sync",
            "command",
            "options",
            "workspace",
            "started",
            "elapsed_ms",
        ];
        assert!(
            keys.starts_with(&want) && keys.last() == Some(&"data"),
            "{args:?}: key order {keys:?}"
        );
        assert_eq!(v["code-sync"]["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(v["code-sync"]["schema"], 1);
        (v, out.status.success())
    };
    let (v, ok) = doc(&["--json", "init"]);
    assert!(
        ok && v["command"] == "init" && v["data"]["default"] == true,
        "{v}"
    );
    assert!(v["workspace"].as_str().unwrap().ends_with("ws.toml"), "{v}");
    let (v, ok) = doc(&["--json", "add", "one", "two", "-y"]);
    assert!(ok && v["data"]["new"].as_array().unwrap().len() == 2, "{v}");
    assert!(
        v["data"]["summary"].is_null(),
        "imported clones: nothing to clone\n{v}"
    );
    assert_eq!(v["options"]["targets"], serde_json::json!(["one", "two"]));
    let (v, _) = doc(&["--json"]);
    assert!(
        v["command"] == "list" && v["data"]["repos"].as_array().unwrap().len() == 2,
        "{v}"
    );
    let (v, _) = doc(&["--json", "ls", "one"]);
    assert!(
        v["command"] == "list" && v["options"]["names"] == serde_json::json!(["one"]),
        "{v}"
    );
    let (v, _) = doc(&["--json", "--dry", "sync"]);
    assert!(
        v["options"]["dry"] == true && v["data"]["plan"][0]["action"] == "pull",
        "{v}"
    );
    let (v, _) = doc(&["--json", "sync"]);
    assert_eq!(v["data"]["summary"]["updated"], 0, "{v}");
    let (v, _) = doc(&["--json", "status"]);
    assert!(
        v["data"].as_array().unwrap().len() == 2 && v["data"][0]["git"]["branch"] == "main",
        "{v}"
    );
    // `status` classifies from the fresh git status; `list` keeps the stored snapshot
    std::fs::write(ws.join("one/scratch.txt"), "x").unwrap();
    let (v, _) = doc(&["--json", "status"]);
    assert!(
        v["data"][0]["state"] == "up-to-date"
            && v["data"][0]["dirty"] == true
            && v["data"][0]["stored_dirty"] == false,
        "{v}"
    );
    let (v, _) = doc(&["--json", "ls", "one"]);
    assert_eq!(v["data"]["repos"][0]["state"], "up-to-date", "{v}");
    let text = csync(&home, &ws, &["status", "one"]);
    assert!(
        text.lines().next().unwrap().starts_with("sync name")
            && text.lines().next().unwrap().contains(" commits +/- files ")
            && text.contains(" main             up-to-date   dirty       0/0   ?1 ")
            && text.trim_end().ends_with(
                "files: +staged ~unstaged ?untracked; commits +/-: ahead/behind upstream"
            ),
        "branch, state, tree, counts, legend: {text}"
    );
    assert!(
        !csync(&home, &ws, &["status", "two"]).contains("files:"),
        "no legend when every tree is clean"
    );
    assert!(
        !text.lines().next().unwrap().contains("description")
            && csync(&home, &ws, &["status", "--full"])
                .lines()
                .next()
                .unwrap()
                .ends_with(" description"),
        "description only with --full"
    );
    assert!(
        csync(&home, &ws, &["ls", "one"]).contains(" up-to-date   active  clean "),
        "stored tree in list"
    );
    std::fs::remove_file(ws.join("one/scratch.txt")).unwrap();
    commit(&ws.join("one"), "local.txt", "x");
    let (v, _) = doc(&["--json", "status"]);
    assert_eq!(v["data"][0]["state"], "ahead", "{v}");
    let (v, _) = doc(&["--json", "--dry", "move", "one", "--into", "sub"]);
    assert_eq!(v["data"]["plan"][0]["to"], "sub/one", "{v}");
    let (v, _) = doc(&["--json", "remove", "two", "-y"]);
    assert!(
        v["data"]["removed"] == 1 && v["data"]["plan"][0]["name"] == "two",
        "{v}"
    );
    let (v, _) = doc(&["--json", "workspace", "list"]);
    assert!(
        v["command"] == "workspace.list" && v["data"].is_array(),
        "{v}"
    );
    // flag forms: `-l` is `list`, `-S` is `status`; bare `-w` is `workspace list`
    let (v, _) = doc(&["--json", "-l"]);
    assert!(
        v["command"] == "list" && v["data"]["repos"].is_array(),
        "{v}"
    );
    let (v, _) = doc(&["--json", "-S"]);
    assert!(v["command"] == "status" && v["data"].is_array(), "{v}");
    let (v, _) = doc(&["--json", "-w"]);
    assert!(
        v["command"] == "workspace.list"
            && v["data"][0]["name"] == "ws"
            && v["data"][0]["id"] == "w1"
            && v["data"][0]["current"] == true
            && v["options"].as_object().unwrap().is_empty(),
        "{v}"
    );
    let (v, _) = doc(&["--json", "-w", "-l"]);
    assert!(
        v["command"] == "workspace.list" && v["data"].is_array(),
        "{v}"
    );
    // bare `-c` is `config`: where the files are; `-C bash` is `completions bash`
    let (v, _) = doc(&["--json", "-C", "bash"]);
    assert!(
        v["command"] == "completions" && v["data"]["shell"] == "bash",
        "{v}"
    );
    let (v, ok) = doc(&["--json", "-c", "bash"]);
    assert!(
        !ok && v["error"]
            .as_str()
            .unwrap()
            .contains("use `code-sync -C bash` (capital C)"),
        "{v}"
    );
    let (v, _) = doc(&["--json", "-c"]);
    assert!(
        v["command"] == "config"
            && v["data"]["settings"]
                .as_str()
                .unwrap()
                .ends_with("settings.toml")
            && v["data"]["workspace"]
                .as_str()
                .unwrap()
                .ends_with("ws.toml")
            && v["data"]["default"].as_str().unwrap().ends_with("ws.toml")
            && v["data"]["history"]
                .as_str()
                .unwrap()
                .ends_with("ws.history.json"),
        "{v}"
    );
    let text = csync(&home, &ws, &["config"]);
    assert!(
        text.starts_with("settings    ")
            && text.contains("\nworkspace   ")
            && text.contains("(current: ws)"),
        "{text}"
    );
    let (v, _) = doc(&["--json", "list", "--names"]);
    assert_eq!(v["data"], serde_json::json!(["one"]), "{v}");
    assert_eq!(csync(&home, &ws, &["list", "--names"]), "one\n");
    let (v, _) = doc(&["--json", "workspace", "list", "--names"]);
    assert_eq!(v["data"], serde_json::json!(["w1", "ws"]), "{v}");
    assert_eq!(
        csync(&home, &ws, &["workspace", "list", "--names"]),
        "w1\nws\n",
        "what completion offers after -w"
    );
    let (v, _) = doc(&["--json", "-w", "-d"]);
    assert!(
        v["command"] == "workspace.default"
            && v["data"]["default"].as_str().unwrap().ends_with("ws.toml"),
        "{v}"
    );
    let (v, _) = doc(&["--json", "-w", "-a", "w1"]);
    assert!(v["command"] == "workspace.default", "{v}");
    // the id works wherever a name does
    let (v, _) = doc(&["--json", "-w", "w1", "-l"]);
    assert!(
        v["command"] == "list" && v["workspace"].as_str().unwrap().ends_with("ws.toml"),
        "{v}"
    );
    let (v, _) = doc(&["--json", "workspace", "activate", "ws"]);
    assert!(
        v["command"] == "workspace.default"
            && v["data"]["default"].as_str().unwrap().ends_with("ws.toml"),
        "{v}"
    );
    let (v, _) = doc(&["--json", "history", "-n", "1"]);
    assert!(
        v["options"]["n"] == 1 && v["data"].as_array().unwrap().len() == 1,
        "{v}"
    );
    let (v, _) = doc(&["--json", "-f", "2.3"]);
    assert!(
        v["command"] == "faq"
            && v["options"]["words"] == serde_json::json!(["2.3"])
            && v["data"][0]["number"] == "2.3",
        "{v}"
    );
    let (v, _) = doc(&["--json", "completions", "bash"]);
    assert!(
        v["data"]["script"]
            .as_str()
            .unwrap()
            .contains("complete -F"),
        "{v}"
    );
    // push: per repo its plan line, commits and question (non-tty: the default, yes); `two`
    // left the workspace above, so `one` is the only candidate; -y never asks
    let (v, ok) = doc(&["--json", "push", "-y"]);
    assert!(
        ok && v["data"]["pushed_names"] == serde_json::json!(["one"])
            && v["data"]["summary"]["updated"] == 1,
        "{v}"
    );
    let (v, ok) = doc(&["--json", "push"]);
    assert!(
        ok && v["data"]["plan"][0]["skip"] == "nothing to push",
        "{v}"
    );
    let (v, ok) = doc(&["--json", "--dry", "sync", "nope"]);
    assert!(
        !ok && v["error"] == "unknown repo or group \"nope\"" && v["data"].is_null(),
        "{v}"
    );
    let (v, ok) = doc(&["--json", "list", "nope"]);
    assert!(
        ok && v["data"]["repos"].as_array().unwrap().is_empty(),
        "list filters, no error: {v}"
    );
}

/// Names in `list` order, read from `--json` so labels with spaces do not matter.
fn listed(home: &Path, ws: &Path, args: &[&str]) -> Vec<String> {
    let mut full = vec!["--json"];
    full.extend_from_slice(args);
    let v: serde_json::Value = serde_json::from_str(&csync(home, ws, &full)).unwrap();
    v["data"]["repos"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["name"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn set_nickname_description_and_rename() {
    let (_tmp, home, ws, _up) = setup();
    csync(&home, &ws, &["init"]);
    csync(&home, &ws, &["add", "one", "two", "-y"]);
    // quoted text with spaces goes through as one argument
    let out = csync(
        &home,
        &ws,
        &[
            "set",
            "one",
            "--nickname",
            "my first repo",
            "--description",
            "The first one",
        ],
    );
    assert!(
        out.contains("my first repo") && out.contains("The first one"),
        "{out}"
    );
    let list = csync(&home, &ws, &["list"]);
    assert!(
        list.contains("nickname") && list.contains(" my first repo "),
        "{list}"
    );
    assert!(
        !list.contains("The first one"),
        "description only with --full\n{list}"
    );
    let full = csync(&home, &ws, &["list", "--full"]);
    assert!(
        full.contains("description") && full.contains("The first one"),
        "{full}"
    );
    // the nickname selects: list, status, sync, move (dry), remove (dry)
    assert_eq!(
        csync(&home, &ws, &["list", "my first repo"])
            .lines()
            .count(),
        6
    );
    assert_eq!(
        csync(&home, &ws, &["status", "my first repo"])
            .lines()
            .count(),
        2
    );
    let s = csync(&home, &ws, &["--dry", "sync", "my first repo"]);
    assert!(s.lines().count() == 1 && s.contains("one"), "{s}");
    let m = csync(
        &home,
        &ws,
        &["--dry", "move", "my first repo", "--into", "sub"],
    );
    assert!(m.contains("one -> sub/one"), "{m}");
    let plan = csync(&home, &ws, &["--dry", "remove", "my first repo"]);
    assert!(
        plan.contains("one") && plan.contains(" my first repo ") && plan.contains("entry only"),
        "name, group, nickname, url, action: {plan}"
    );
    // sort by nickname puts the unnamed one last; name wins over nickname wins over path
    assert_eq!(
        listed(&home, &ws, &["list", "--order", "nickname", "--desc"]),
        ["one", "two"]
    );
    csync(&home, &ws, &["set", "two", "--nickname", "one"]);
    assert!(
        csync(&home, &ws, &["--dry", "sync", "one"]).contains(" one "),
        "name first"
    );
    csync(&home, &ws, &["set", "two", "--nickname", ""]);
    let v: serde_json::Value =
        serde_json::from_str(&csync(&home, &ws, &["--json", "list", "two"])).unwrap();
    assert!(
        v["data"]["repos"][0]["nickname"].is_null(),
        "nickname cleared: {v}"
    );
    // submodules: on by default and written to the file; `set --submodules false` turns it off
    assert_eq!(v["data"]["repos"][0]["submodules"], true);
    let v: serde_json::Value = serde_json::from_str(&csync(
        &home,
        &ws,
        &["--json", "set", "two", "--submodules", "false"],
    ))
    .unwrap();
    assert_eq!(v["data"]["repos"][0]["submodules"], false);
    let file = std::fs::read_to_string(home.join(".config/code-sync/workspaces/ws.toml")).unwrap();
    assert!(
        file.contains("submodules = false") && file.contains("submodules = true"),
        "{file}"
    );
    assert!(
        !run(&home, &ws, &["set", "two", "--submodules", "maybe"])
            .status
            .success()
    );
    // sync: the picker's checkbox from the CLI, so a repo added unchecked can be turned on
    let v: serde_json::Value = serde_json::from_str(&csync(
        &home,
        &ws,
        &["--json", "set", "two", "--sync", "false"],
    ))
    .unwrap();
    assert_eq!(v["data"]["repos"][0]["sync"], false);
    let v: serde_json::Value =
        serde_json::from_str(&csync(&home, &ws, &["--json", "list", "two"])).unwrap();
    assert_eq!(v["data"]["repos"][0]["sync"], false);
    csync(&home, &ws, &["set", "two", "--sync", "true"]);
    let v: serde_json::Value =
        serde_json::from_str(&csync(&home, &ws, &["--json", "list", "two"])).unwrap();
    assert_eq!(v["data"]["repos"][0]["sync"], true);
    // `--forks` selects like `remove --forks`: every repo flagged fork, no names needed
    let file = home.join(".config/code-sync/workspaces/ws.toml");
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(
        &file,
        text.replacen("name = \"two\"\n", "name = \"two\"\nfork = true\n", 1),
    )
    .unwrap();
    let out = csync(&home, &ws, &["set", "--forks", "--sync", "false"]);
    assert!(out.contains("two") && !out.contains("one"), "{out}");
    // by verdict (both clones were committed just now: active) and by stored state
    let out = csync(
        &home,
        &ws,
        &["--dry", "set", "--verdict", "active", "--sync", "false"],
    );
    assert!(out.contains("one") && out.contains("two"), "{out}");
    assert!(
        !csync(
            &home,
            &ws,
            &["--dry", "set", "--verdict", "stale", "--sync", "false"]
        )
        .contains("one")
    );
    let out = csync(
        &home,
        &ws,
        &["--dry", "set", "--state", "up-to-date", "--sync", "false"],
    );
    assert!(out.contains("one") && out.contains("two"), "{out}");
    assert!(
        !run(&home, &ws, &["set", "--state", "dirty", "--sync", "false"])
            .status
            .success(),
        "legacy state is not a value"
    );
    let v: serde_json::Value =
        serde_json::from_str(&csync(&home, &ws, &["--json", "list"])).unwrap();
    let sync_of = |n: &str| {
        v["data"]["repos"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["name"] == n)
            .unwrap()["sync"]
            .clone()
    };
    assert!(sync_of("two") == false && sync_of("one") == true, "{v}");
    assert!(
        !run(&home, &ws, &["set", "--sync", "false"])
            .status
            .success(),
        "no names, no selector: nothing selected"
    );
    // --dry: the rows, nothing saved
    csync(&home, &ws, &["--dry", "set", "two", "--sync", "true"]);
    let v: serde_json::Value =
        serde_json::from_str(&csync(&home, &ws, &["--json", "list", "two"])).unwrap();
    assert_eq!(v["data"]["repos"][0]["sync"], false, "dry run saved: {v}");
    csync(&home, &ws, &["set", "two", "--sync", "true"]);
    // rename, any repo; the old name still resolves through the path
    csync(&home, &ws, &["set", "one", "--name", "alt:alpha"]);
    assert!(csync(&home, &ws, &["list", "alt:alpha"]).contains("alt:alpha"));
    // `rename OLD NEW` is `set OLD --name NEW`; the envelope still says `rename`
    let v: serde_json::Value = serde_json::from_str(&csync(
        &home,
        &ws,
        &["--json", "rename", "alt:alpha", "alpha"],
    ))
    .unwrap();
    assert_eq!(v["command"], "rename");
    assert_eq!(v["options"]["repo"], "alt:alpha");
    assert_eq!(v["options"]["name"], "alpha");
    assert_eq!(v["data"]["repos"][0]["name"], "alpha");
    assert!(csync(&home, &ws, &["list", "alpha"]).contains("alpha"));
    assert!(
        !run(&home, &ws, &["rename", "alpha"]).status.success(),
        "rename needs the new name"
    );
    assert!(
        csync(&home, &ws, &["list", "one"]).contains("alpha"),
        "the old name still resolves through the path"
    );
    assert!(!run(&home, &ws, &["--dry", "sync", "nope"]).status.success());
    assert!(csync(&home, &ws, &["list", "my first repo"]).contains("alpha"));
    let v: serde_json::Value = serde_json::from_str(&csync(
        &home,
        &ws,
        &["--json", "set", "alpha", "--nickname", "a b"],
    ))
    .unwrap();
    assert_eq!(v["data"]["repos"][0]["nickname"], "a b");
    assert!(
        !run(&home, &ws, &["set", "alpha"]).status.success(),
        "nothing to set"
    );
}

#[test]
fn workspace_rename_moves_file_history_and_registry() {
    let (_tmp, home, ws, _up) = setup();
    csync(&home, &ws, &["init"]);
    csync(&home, &ws, &["add", "one", "-y"]);
    csync(&home, &ws, &["sync"]); // writes ws.history.json, logs the run
    assert!(
        std::fs::read_to_string(home.join(".config/code-sync/workspaces/ws.log"))
            .unwrap()
            .contains(" sync      1 repos: 0 updated, 0 cloned, 0 failed, 0 skipped ("),
        "sync summary in the event log"
    );
    let dir = home.join(".config/code-sync/workspaces");
    assert!(dir.join("ws.history.json").is_file());
    let out = csync(&home, &ws, &["workspace", "rename", "ws", "lab"]);
    assert!(out.starts_with("workspace ws -> lab"), "{out}");
    assert!(dir.join("lab.toml").is_file() && !dir.join("ws.toml").exists());
    assert!(dir.join("lab.history.json").is_file());
    let log = std::fs::read_to_string(dir.join("lab.log")).unwrap();
    assert!(
        !dir.join("ws.log").exists() && log.contains(" workspace renamed ws -> lab"),
        "the log follows the rename: {log}"
    );
    let list = csync(&home, &ws, &["workspace", "list"]);
    assert!(
        list.starts_with("*> w1   lab"),
        "default follows, the id sticks to the entry: {list}"
    );
    assert!(csync(&home, &ws, &["-w", "w1", "list"]).contains("workspace lab"));
    // renumber realigns the letter with the new name and says so
    let out = csync(&home, &ws, &["workspace", "renumber"]);
    assert!(
        out.starts_with("lab w1 -> l1\n") && out.contains("*> l1   lab"),
        "{out}"
    );
    assert!(csync(&home, &ws, &["-w", "l1", "list"]).contains("workspace lab"));
    assert!(
        std::fs::read_to_string(dir.join("lab.log"))
            .unwrap()
            .contains(" workspace id w1 -> l1"),
        "the renumber is logged"
    );
    assert!(csync(&home, &ws, &["-w", "lab", "list"]).contains("workspace lab"));
    assert!(
        !run(&home, &ws, &["workspace", "rename", "lab", "lab"])
            .status
            .success()
    );
    // a --local workspace is named by its folder
    let local = ws.join("local");
    std::fs::create_dir_all(&local).unwrap();
    csync(&home, &local, &["init", "--local"]);
    let out = run(&home, &local, &["workspace", "rename", "local", "x"]);
    assert!(String::from_utf8_lossy(&out.stderr).contains("named by its folder"));
}

#[test]
fn groups_label_sort_and_select() {
    let (_tmp, home, ws, _up) = setup();
    csync(&home, &ws, &["init"]);
    csync(&home, &ws, &["add", "one", "two", "-y"]);
    // several repos at once; a group selects on every command
    let out = csync(&home, &ws, &["set", "one", "two", "--group", "adobe tools"]);
    assert_eq!(out.lines().count(), 2, "{out}");
    let names = |args: &[&str]| listed(&home, &ws, args);
    let list = csync(&home, &ws, &["list"]);
    assert!(
        list.contains(" group ") && list.contains(" adobe tools "),
        "{list}"
    );
    csync(&home, &ws, &["set", "two", "--group", "zed"]);
    csync(&home, &ws, &["set", "one", "--group", ""]); // cleared: ungrouped sorts last
    assert_eq!(
        names(&["list"]),
        ["two", "one"],
        "group first, ungrouped last"
    );
    assert_eq!(names(&["list", "--order", "name"]), ["one", "two"]);
    assert!(csync(&home, &ws, &["--dry", "sync", "zed"]).contains("two"));
    assert!(csync(&home, &ws, &["status", "zed"]).lines().count() == 2);
    assert!(
        csync(&home, &ws, &["--dry", "move", "zed", "--into", "sub"]).contains("two -> sub/two")
    );
    assert!(
        !run(&home, &ws, &["set", "one", "two", "--name", "x"])
            .status
            .success()
    );
    assert!(!run(&home, &ws, &["--dry", "sync", "nope"]).status.success());
    let v: serde_json::Value =
        serde_json::from_str(&csync(&home, &ws, &["--json", "list", "zed"])).unwrap();
    assert_eq!(v["data"]["repos"][0]["group"], "zed");
}

#[test]
fn list_shows_the_last_commit_from_the_clone_or_the_file() {
    let (_tmp, home, ws, _up) = setup();
    csync(&home, &ws, &["init"]);
    csync(&home, &ws, &["add", "one", "-y"]);
    // the day as git prints it (local offset, so not always the UTC day)
    let date = git(&ws.join("one"), &["log", "-1", "--format=%cI"]);
    let today = &date[..10];
    let minute = date[..16].replace('T', " ");
    // cloned: HEAD's committer date from the clone, to the minute; the verdict judges it
    let out = csync(&home, &ws, &["list"]);
    assert!(
        out.contains("local commit") && out.contains("verdict"),
        "{out}"
    );
    let v: serde_json::Value =
        serde_json::from_str(&csync(&home, &ws, &["--json", "list"])).unwrap();
    assert!(
        v["data"]["repos"][0]["last_commit"]
            .as_str()
            .unwrap()
            .starts_with(today),
        "{v}"
    );
    assert_eq!(v["data"]["repos"][0]["verdict"], "active", "{v}");
    let row = out
        .lines()
        .find(|l| l.contains(" one "))
        .unwrap()
        .to_string();
    assert!(row.contains(&minute), "{row}");
    // `add` from a folder recorded it in the file too: the value shown when the clone is gone
    assert!(
        std::fs::read_to_string(home.join(".config/code-sync/workspaces/ws.toml"))
            .unwrap()
            .contains("committed_at = "),
    );
    std::fs::rename(ws.join("one"), ws.join("one.away")).unwrap();
    let out = csync(&home, &ws, &["list"]);
    let row = out.lines().find(|l| l.contains(" one ")).unwrap();
    assert!(row.contains(&minute), "{row}");
    std::fs::rename(ws.join("one.away"), ws.join("one")).unwrap();
    // sync keeps it current; `--order commit` sorts by it
    csync(&home, &ws, &["sync", "-y"]);
    csync(&home, &ws, &["list", "--order", "commit", "--desc"]);
}

#[test]
fn info_by_name_number_group_and_url() {
    let (_tmp, home, ws, _up) = setup();
    csync(&home, &ws, &["init"]);
    csync(&home, &ws, &["add", "one", "two", "-y"]);
    csync(&home, &ws, &["set", "one", "--group", "lab"]);
    // by name, no network (`--local`): entry, live state, clone facts, verdict
    let out = csync(&home, &ws, &["info", "one", "--local"]);
    assert!(
        out.starts_with("one  #1  workspace ws  group lab\n"),
        "{out}"
    );
    // numbered sections and rows, the same numbers for every repo
    let mut at = 0;
    for key in [
        "----- 1. repo -",
        "  1.1  no.             1",
        "  1.2  name            one",
        "  1.3  description ",
        "  1.4  nickname ",
        "  1.5  url ",
        "  1.7  path ",
        "----- 2. activity -",
        "  2.1  verdict ",
        "  2.2  thresholds      active <= 90 days, quiet <= 365 days",
        "----- 3. state -",
        "  3.1  state ",
        "  3.2  branch ",
        "  3.3  last sync ",
        "----- 4. commits -",
        "  4.1  local commit ",
        "  4.2  remote commit ",
        "  4.3  first commit ",
        "  4.4  commits ",
        "----- 5. structure -",
        "  5.1  branches ",
        "  5.2  default branch ",
        "  5.3  submodules ",
        "  5.4  flags           normal repo",
        "----- 6. settings -",
        "  6.1  sync ",
        "  6.2  auth ",
        "  6.3  on_dirty ",
        "----- 7. github -",
    ] {
        let found = out[at..].find(&format!("\n{key}"));
        assert!(found.is_some(), "{key} missing or out of order:\n{out}");
        at += found.unwrap() + 1;
    }
    assert!(out.contains("1 total, 1 in 90 days, 1 authors"), "{out}");
    assert!(
        out.contains("active (1 commits in 90 days, last push today)"),
        "{out}"
    );
    assert!(
        out.contains("not fetched") && !out.contains("stars"),
        "--local skips GitHub: {out}"
    );
    // by number (row in default `list` order), group (both), URL that is in the file
    let by_no = csync(&home, &ws, &["info", "1", "--local"]);
    assert_eq!(by_no, out);
    let both = csync(&home, &ws, &["-i", "lab", "two", "--local"]);
    assert!(
        both.contains("one  #1") && both.contains("\n\ntwo  #2"),
        "{both}"
    );
    let v: serde_json::Value =
        serde_json::from_str(&csync(&home, &ws, &["--json", "list"])).unwrap();
    let url = v["data"]["repos"][1]["url"].as_str().unwrap().to_string();
    // both clones share the one bare remote, so the URL means the first entry that has it
    let by_url = csync(&home, &ws, &["info", &url, "--local"]);
    assert!(by_url.starts_with("one  #1"), "{by_url}");
    // JSON: one object per repo with the clone facts and the verdict
    let v: serde_json::Value =
        serde_json::from_str(&csync(&home, &ws, &["--json", "info", "two", "--local"])).unwrap();
    let r = &v["data"]["repos"][0];
    assert_eq!(r["name"], "two");
    assert_eq!(r["no"], 2);
    assert_eq!(r["cloned"], true);
    assert_eq!(r["local"]["commits"], 1);
    assert_eq!(r["activity"], "active");
    assert_eq!(r["activity_days"]["active_days"], 90);
    assert!(r["github"].is_null());
    // thresholds: per repo via `set`, else the settings
    csync(
        &home,
        &ws,
        &["set", "two", "--active-days", "0", "--quiet-days", "1"],
    );
    let out = csync(&home, &ws, &["info", "two", "--local"]);
    assert!(
        out.contains("thresholds      active <= 0 days, quiet <= 1 days"),
        "{out}"
    );
    let file = std::fs::read_to_string(home.join(".config/code-sync/workspaces/ws.toml")).unwrap();
    assert!(
        file.contains("active_days = 0") && file.contains("quiet_days = 1"),
        "{file}"
    );
    let settings = home.join(".config/code-sync/settings.toml");
    let mut text = std::fs::read_to_string(&settings).unwrap();
    text.push_str("\n[defaults.activity]\nactive_days = 7\nquiet_days = 30\n");
    std::fs::write(&settings, text).unwrap();
    let out = csync(&home, &ws, &["info", "one", "--local"]);
    assert!(
        out.contains("thresholds      active <= 7 days, quiet <= 30 days"),
        "{out}"
    );
    // bad targets
    for bad in [
        ["info", "9"],
        ["info", "nope"],
        ["info", "https://github.com/o"],
    ] {
        let o = run(&home, &ws, &bad);
        assert!(!o.status.success(), "{bad:?}");
    }
    let o = run(&home, &ws, &["info", "https://gitlab.com/o/r", "--local"]);
    assert!(
        String::from_utf8_lossy(&o.stderr).contains("only GitHub"),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    // a URL from outside every tree: the workspace that has it is the context, no picker
    let gh = "https://github.com/example-corp/one";
    let file = home.join(".config/code-sync/workspaces/ws.toml");
    std::fs::write(
        &file,
        std::fs::read_to_string(&file).unwrap().replace(&url, gh),
    )
    .unwrap();
    let out = csync(&home, _tmp.path(), &["info", gh, "--local"]);
    assert!(out.starts_with("one  #1  workspace ws"), "{out}");
    // none has it: no workspace at all, the settings' thresholds (offline stops before GitHub)
    let o = run(
        &home,
        _tmp.path(),
        &["info", "https://github.com/example-corp"],
    );
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(
        err.contains("offline") && !err.contains("workspace"),
        "{err}"
    );
}

#[test]
fn add_no_submodules_marks_only_the_repos_added_now() {
    let (_tmp, home, ws, _up) = setup();
    csync(&home, &ws, &["init"]);
    csync(&home, &ws, &["add", "one", "--no-submodules", "-y"]);
    csync(&home, &ws, &["add", "two", "-y"]);
    let v: serde_json::Value =
        serde_json::from_str(&csync(&home, &ws, &["--json", "list"])).unwrap();
    let flags: Vec<(String, bool)> = v["data"]["repos"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                r["name"].as_str().unwrap().to_string(),
                r["submodules"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        flags,
        [("one".to_string(), false), ("two".to_string(), true)]
    );
}
