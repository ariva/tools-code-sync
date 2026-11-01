use code_sync::config::*;
use std::path::Path;

fn ws_json() -> &'static str {
    r#"{
  "version": 1,
  "root": ".",
  "sync_mode": "fetch",
  "groups": [
    { "url": "https://github.com/ariva", "kind": "github-user", "repos": [
      { "name": "a", "url": "https://github.com/ariva/a", "sync": true, "path": "ariva/a", "state": "needs-update",
        "update_hash": "0123456789abcdef", "description": { "short": "A", "long": "" } }
    ] }
  ]
}"#
}

#[test]
fn round_trip_json_and_toml() {
    let dir = tempfile::tempdir().unwrap();
    let j = dir.path().join("code-sync.json");
    std::fs::write(&j, ws_json()).unwrap();
    let ws = Workspace::load(&j).unwrap();
    assert_eq!(ws.data.opts.sync_mode, Some(SyncMode::Fetch));
    assert_eq!(ws.repos().next().unwrap().state, State::Behind);
    assert_eq!(ws.repos().next().unwrap().hash8(), "01234567");
    // same data as TOML
    let t = dir.path().join("other").join("code-sync.toml");
    save(&t, &ws.data).unwrap();
    let text = std::fs::read_to_string(&t).unwrap();
    assert!(text.contains("[[groups.repos]]"), "{text}");
    assert!(
        !text.contains("error")
            && !text.contains("nickname")
            && !text.contains("description_custom"),
        "optional None / false must be omitted: {text}"
    );
    let back: WorkspaceFile = load(&t).unwrap();
    assert_eq!(
        serde_json::to_value(&back).unwrap(),
        serde_json::to_value(&ws.data).unwrap()
    );
    // atomic save leaves no tmp
    ws.save().unwrap();
    assert!(!j.with_extension("tmp").exists());
}

#[test]
fn precedence_flags_workspace_global_builtin() {
    let global = Global {
        defaults: Opts {
            concurrency: Some(8),
            auth: Some(Auth::Ssh),
            ..Opts::default()
        },
        ..Global::default()
    };
    let mut ws = Workspace::create(Path::new("/tmp/x"), Format::Json);
    ws.data.opts.concurrency = Some(2);
    let o = ws.opts(&global);
    assert_eq!(o.concurrency(), 2, "workspace over global");
    assert_eq!(o.auth(), Auth::Ssh, "global over builtin");
    assert_eq!(o.sync_mode(), SyncMode::Pull, "builtin");
    assert_eq!(o.structure(), "{owner}/{kind}/{repo}");
    assert_eq!(
        Opts {
            concurrency: Some(99),
            ..Opts::default()
        }
        .over(&o)
        .concurrency(),
        32,
        "clamped"
    );
}

#[test]
fn walk_up_and_prefer_toml() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir_all(root.join("a/b/c")).unwrap();
    assert!(find_workspace(&root.join("a/b/c")).is_none());
    std::fs::write(root.join("code-sync.toml"), "version = 1\n").unwrap();
    assert_eq!(
        find_workspace(&root.join("a/b/c")).unwrap(),
        root.join("code-sync.toml")
    );
    std::fs::write(root.join("a/code-sync.json"), "{}").unwrap();
    assert_eq!(
        find_workspace(&root.join("a/b/c")).unwrap(),
        root.join("a/code-sync.json"),
        "nearest wins"
    );
    std::fs::write(root.join("a/code-sync.toml"), "version = 1\n").unwrap();
    assert_eq!(
        find_workspace(&root.join("a")).unwrap(),
        root.join("a/code-sync.toml"),
        "toml wins when both"
    );
}

#[test]
fn ids_are_stable_until_renumbered() {
    let dir = tempfile::tempdir().unwrap();
    let f = |n: &str| dir.path().join(format!("{n}.toml"));
    let mut g = Global {
        workspaces: vec![f("sun"), f("sea"), f("sky"), f("rain")],
        ..Global::default()
    };
    assert!(g.assign_ids());
    assert_eq!(registry_ids(&g), ["s1", "s2", "s3", "r1"]);
    assert!(!g.assign_ids(), "nothing new, nothing changes");
    // the middle one goes: the others keep their ids, the gap stays
    g.workspaces.remove(1);
    assert!(g.assign_ids());
    assert_eq!(registry_ids(&g), ["s1", "s3", "r1"]);
    // a new s-workspace gets the next number, never a recycled one
    g.workspaces.push(f("snow"));
    g.assign_ids();
    assert_eq!(registry_ids(&g), ["s1", "s3", "r1", "s4"]);
    // renumber closes the gaps, in registry order
    g.renumber_ids();
    assert_eq!(registry_ids(&g), ["s1", "s2", "r1", "s3"]);
    // a Global built without ids (older file) is numbered the same way on the fly
    let fresh = Global {
        workspaces: g.workspaces.clone(),
        ..Global::default()
    };
    assert_eq!(registry_ids(&fresh), ["s1", "s2", "r1", "s3"]);
}

#[test]
fn resolve_order() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let reg = root.join("reg");
    let def = root.join("def");
    for d in [&reg, &def] {
        std::fs::create_dir_all(d).unwrap();
        std::fs::write(d.join("code-sync.json"), "{}").unwrap();
    }
    // `reg` registered the old way (a directory), `def` as a file path
    let global = Global {
        workspaces: vec![reg.clone()],
        default_workspace: Some(def.join("code-sync.json")),
        ..Global::default()
    };
    let elsewhere = root.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    let explicit = root.join("x.toml");
    assert_eq!(
        resolve(&global, Some(&explicit), Some("reg"), &elsewhere).unwrap(),
        explicit,
        "--config first"
    );
    assert_eq!(
        resolve(&global, None, Some("reg"), &elsewhere).unwrap(),
        reg.join("code-sync.json"),
        "-w by folder name"
    );
    assert_eq!(
        resolve(&global, None, Some(reg.to_str().unwrap()), &elsewhere).unwrap(),
        reg.join("code-sync.json"),
        "-w by path"
    );
    assert!(resolve(&global, None, Some("nope"), &elsewhere).is_err());
    assert_eq!(
        resolve(&global, None, Some("r1"), &elsewhere).unwrap(),
        reg.join("code-sync.json"),
        "-w by id"
    );
    assert!(resolve(&global, None, Some("r2"), &elsewhere).is_err());
    assert_eq!(
        resolve(&global, None, None, &reg.join("sub")).unwrap_or(reg.join("code-sync.json")),
        reg.join("code-sync.json")
    );
    assert_eq!(
        resolve(&global, None, None, &elsewhere).unwrap(),
        def.join("code-sync.json"),
        "default last"
    );
    // a global workspace (file in the config dir, root elsewhere) is found from inside its root,
    // the deepest root winning, and beats the default
    let cfg = root.join("cfg");
    std::fs::create_dir_all(&cfg).unwrap();
    let (outer, inner) = (root.join("g"), root.join("g/deep"));
    std::fs::create_dir_all(inner.join("sub")).unwrap();
    let g_outer = Workspace::create_at(&cfg.join("outer.toml"), &outer);
    g_outer.save().unwrap();
    let g_inner = Workspace::create_at(&cfg.join("inner.toml"), &inner);
    g_inner.save().unwrap();
    let global = Global {
        workspaces: vec![reg.clone(), cfg.join("outer.toml"), cfg.join("inner.toml")],
        ..global
    };
    assert_eq!(
        resolve(&global, None, None, &outer).unwrap(),
        cfg.join("outer.toml"),
        "cwd is a registered root"
    );
    assert_eq!(
        resolve(&global, None, None, &inner.join("sub")).unwrap(),
        cfg.join("inner.toml"),
        "deepest root wins"
    );
    assert_eq!(
        resolve(&global, None, None, &elsewhere).unwrap(),
        def.join("code-sync.json"),
        "outside every root: the default"
    );
}

#[test]
fn opts_flatten_in_toml_workspace() {
    let dir = tempfile::tempdir().unwrap();
    let t = dir.path().join("code-sync.toml");
    std::fs::write(&t, "version = 1\nroot = \".\"\nconcurrency = 3\non_dirty = \"stash\"\n\n[[groups]]\nurl = \"https://github.com/x/y\"\nkind = \"single\"\n\n[[groups.repos]]\nname = \"y\"\nurl = \"https://github.com/x/y\"\nsync = false\npath = \"y\"\n").unwrap();
    let ws = Workspace::load(&t).unwrap();
    assert_eq!(ws.data.opts.concurrency, Some(3));
    assert_eq!(ws.data.opts.on_dirty, Some(OnDirty::Stash));
    assert_eq!(ws.data.groups[0].kind, Kind::Single);
    assert!(!ws.data.groups[0].repos[0].sync);
    assert_eq!(ws.data.groups[0].repos[0].state, State::New);
    // a file from before the key: submodules default to on and the key is written on save
    assert!(ws.data.groups[0].repos[0].submodules);
    ws.save().unwrap();
    assert!(
        std::fs::read_to_string(&t)
            .unwrap()
            .contains("submodules = true"),
        "key added on save"
    );
}

#[test]
fn absorb_single_into_owner_group() {
    let mut ws = Workspace::create(Path::new("/tmp/x"), Format::Json);
    let g = ws.group_mut("https://github.com/o/a", Kind::Single);
    let mut r = Repo::new("a", "https://github.com/o/a", "o/a");
    r.sync = false;
    r.update_hash = Some("abc".into());
    r.on_dirty = Some(OnDirty::Stash);
    g.repos.push(r);
    let g = ws.group_mut("https://github.com/o", Kind::GithubUser);
    let mut listed = Repo::new("a", "https://github.com/o/a", "o/a");
    listed.description.short = "from api".into();
    g.repos.push(listed);
    g.repos
        .push(Repo::new("b", "https://github.com/o/b", "o/b"));
    ws.absorb_duplicates("https://github.com/o");
    assert_eq!(ws.data.groups.len(), 1, "empty single group dropped");
    let a = ws.repos().find(|r| r.name == "a").unwrap();
    assert!(
        !a.sync && a.update_hash.as_deref() == Some("abc") && a.on_dirty == Some(OnDirty::Stash),
        "old state kept"
    );
    assert_eq!(a.description.short, "from api", "listing metadata kept");
    assert_eq!(ws.repo_count(), 2);
}

#[test]
fn find_repo_prefers_name_then_nickname_then_path() {
    let dir = tempfile::tempdir().unwrap();
    let mut ws = Workspace::create(dir.path(), Format::Toml);
    let g = ws.group_mut("local", Kind::Dir);
    g.repos.push(Repo::new("a", "u", "x/b"));
    let mut b = Repo::new("b", "u", "a");
    b.nickname = Some("x/b".into());
    g.repos.push(b);
    ws.save().unwrap();
    let ws = Workspace::load(&ws.file).unwrap();
    assert_eq!(ws.find_repo("a").unwrap().path, "x/b", "name before path");
    assert_eq!(ws.find_repo("b").unwrap().path, "a");
    assert_eq!(
        ws.find_repo("x/b").unwrap().path,
        "a",
        "nickname before path"
    );
    assert!(ws.find_repo("nope").is_none());
    assert!(ws.resolve_repos(&["a".into(), "nope".into()]).is_err());
    // a group label comes after the three and expands to every repo in it
    let mut ws = ws;
    for r in ws.repos_mut() {
        r.group = Some("g".into());
    }
    assert_eq!(ws.resolve_repos(&["g".into()]).unwrap(), ["x/b", "a"]);
    ws.repos_mut().next().unwrap().nickname = Some("g".into());
    assert_eq!(
        ws.resolve_repos(&["g".into()]).unwrap(),
        ["x/b"],
        "nickname before group"
    );
}
