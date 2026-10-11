//! Reducer only: messages and keys in, state out. No terminal.
mod common;
use code_sync::config::*;
use code_sync::history::Run;
use code_sync::sync::SyncEvent;
use code_sync::tui::app::{Filter, SETTINGS, Screen};
use code_sync::tui::{App, Key, Msg};
use common::*;

fn app_with(n: usize) -> (tempfile::TempDir, App) {
    let tmp = tempfile::tempdir().unwrap();
    let mut ws = Workspace::create(tmp.path(), Format::Json);
    let g = ws.group_mut("https://github.com/o", Kind::GithubUser);
    for i in 0..n {
        let mut r = Repo::new(
            &format!("repo{i}"),
            &format!("https://github.com/o/repo{i}"),
            &format!("o/repo{i}"),
        );
        r.description.short = if i == 0 {
            "alpha tool".into()
        } else {
            "beta".into()
        };
        g.repos.push(r);
    }
    ws.save().unwrap();
    let app = App::new(ws, Global::default());
    (tmp, app)
}

#[test]
fn toggle_search_and_save() {
    let (_t, mut app) = app_with(3);
    assert_eq!(app.rows.len(), 3);
    app.key(Key::Down);
    app.key(Key::Char(' '));
    let on_disk = Workspace::load(&app.ws.lock().unwrap().file.clone()).unwrap();
    let flags: Vec<bool> = on_disk.repos().map(|r| r.sync).collect();
    assert_eq!(flags, vec![true, false, true], "toggle saved immediately");
    app.key(Key::Char('n'));
    assert!(app.ws.lock().unwrap().repos().all(|r| !r.sync));
    app.key(Key::Char('a'));
    assert!(app.ws.lock().unwrap().repos().all(|r| r.sync));
    // search filters by description too
    app.key(Key::Char('/'));
    for c in "alpha".chars() {
        app.key(Key::Char(c));
    }
    assert_eq!(app.rows, vec!["o/repo0"]);
    app.key(Key::Enter);
    assert!(!app.searching && app.rows.len() == 1);
    app.key(Key::Esc);
    assert_eq!(app.rows.len(), 3, "esc clears the filter");
    // detail popup and on_dirty cycling
    app.key(Key::Enter);
    assert_eq!(app.screen(), Screen::Detail);
    app.key(Key::Char('d'));
    app.key(Key::Char('d'));
    assert_eq!(app.current_repo().unwrap().on_dirty, Some(OnDirty::Stash));
    app.key(Key::Esc);
    assert_eq!(app.screen(), Screen::Dashboard);
    app.key(Key::Char('q'));
    assert!(app.quit);
}

#[test]
fn progress_reducer_filters_and_dirty_round_trip() {
    let (_t, mut app) = app_with(2);
    app.progress.running = true;
    app.progress.total = 2;
    app.screens.push(Screen::Progress);
    app.handle(Msg::Sync(SyncEvent::Started("repo0".into())));
    assert_eq!(app.progress.active, vec!["repo0"]);
    app.handle(Msg::Sync(SyncEvent::Done {
        name: "repo0".into(),
        state: State::UpToDate,
        old_hash: Some("a".into()),
        hash: Some("b".into()),
        msg: "updated".into(),
    }));
    app.handle(Msg::Sync(SyncEvent::Done {
        name: "repo1".into(),
        state: State::Error,
        old_hash: None,
        hash: None,
        msg: "boom".into(),
    }));
    assert!(app.progress.active.is_empty());
    assert_eq!(app.progress.lines.len(), 2);
    app.key(Key::Char('u'));
    assert_eq!(app.progress.filter, Filter::Updated);
    assert_eq!(
        app.progress
            .lines
            .iter()
            .filter(|l| l.passes(Filter::Updated))
            .count(),
        1
    );
    assert_eq!(
        app.progress
            .lines
            .iter()
            .filter(|l| l.passes(Filter::Failed))
            .count(),
        1
    );
    app.handle(Msg::Sync(SyncEvent::Finished(Run {
        total: 2,
        updated: 1,
        failed: 1,
        ..Run::default()
    })));
    assert!(!app.progress.running);
    assert_eq!(app.progress.summary.as_ref().unwrap().failed, 1);
    // dirty prompt: popup opens, answer reaches the worker, popup closes
    let (rtx, rrx) = std::sync::mpsc::channel();
    app.handle(Msg::Dirty {
        path: "o/repo0".into(),
        name: "repo0".into(),
        reply: rtx,
    });
    assert_eq!(app.screen(), Screen::DirtyPrompt);
    app.key(Key::Char('q'));
    assert!(!app.quit, "q does not quit while a worker waits");
    app.key(Key::Char('s'));
    assert_eq!(rrx.recv().unwrap(), OnDirty::Stash);
    assert_eq!(app.screen(), Screen::Progress);
    app.key(Key::Esc);
    assert_eq!(app.screen(), Screen::Dashboard);
}

#[test]
fn settings_cycle_and_format_switch() {
    let (_t, mut app) = app_with(1);
    app.key(Key::Char('e'));
    assert_eq!(app.screen(), Screen::Settings);
    assert_eq!(app.setting_value(0), "pull");
    app.key(Key::Enter);
    assert_eq!(app.setting_value(0), "fetch");
    assert_eq!(
        Workspace::load(&app.ws.lock().unwrap().file.clone())
            .unwrap()
            .data
            .opts
            .sync_mode,
        Some(SyncMode::Fetch)
    );
    let fi = SETTINGS.iter().position(|s| *s == "format").unwrap();
    for _ in 0..fi {
        app.key(Key::Down);
    }
    let old = app.ws.lock().unwrap().file.clone();
    app.key(Key::Enter);
    let new = app.ws.lock().unwrap().file.clone();
    assert_eq!(new.extension().unwrap(), "toml");
    assert!(
        new.is_file() && !old.exists(),
        "rewritten in the other format, old file removed"
    );
    assert_eq!(app.setting_value(fi), "toml");
}

#[test]
fn real_sync_through_app_updates_state() {
    let tmp = tempfile::tempdir().unwrap();
    let (bare, _up) = remote(tmp.path());
    let root = tmp.path().join("ws");
    std::fs::create_dir_all(&root).unwrap();
    let mut ws = Workspace::create(&root, Format::Json);
    ws.group_mut("local", Kind::Dir)
        .repos
        .push(Repo::new("repo", bare.to_str().unwrap(), "repo"));
    ws.save().unwrap();
    let mut app = App::new(ws, Global::default());
    app.key(Key::Char('s'));
    assert_eq!(app.screen(), Screen::Progress);
    assert!(app.progress.running);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while app.progress.running && std::time::Instant::now() < deadline {
        if let Ok(m) = app.rx.recv_timeout(std::time::Duration::from_millis(50)) {
            app.handle(m);
        }
    }
    assert!(!app.progress.running, "sync finished");
    assert_eq!(app.progress.summary.as_ref().unwrap().cloned, 1);
    assert_eq!(
        app.ws.lock().unwrap().repos().next().unwrap().state,
        State::UpToDate
    );
    assert_eq!(app.history.len(), 1);
}

#[test]
fn every_screen_renders_headless() {
    use ratatui::backend::TestBackend;
    let (_t, mut app) = app_with(3);
    app.handle(Msg::Status {
        path: "o/repo0".into(),
        status: Some(code_sync::git::Status {
            branch: "main".into(),
            upstream: None,
            ahead: 1,
            behind: 0,
            staged: 0,
            unstaged: 2,
            untracked: 0,
        }),
    });
    app.handle(Msg::Sync(SyncEvent::Done {
        name: "repo0".into(),
        state: State::UpToDate,
        old_hash: Some("a".into()),
        hash: Some("b".into()),
        msg: "updated".into(),
    }));
    app.handle(Msg::Sync(SyncEvent::Finished(Run {
        total: 1,
        updated: 1,
        ..Run::default()
    })));
    app.global.workspaces.push(_t.path().to_path_buf());
    let mut term = ratatui::Terminal::new(TestBackend::new(140, 40)).unwrap();
    let mut shot = |app: &App| {
        term.draw(|f| code_sync::tui::draw(f, app)).unwrap();
        let b = term.backend().buffer().clone();
        b.content.iter().map(|c| c.symbol()).collect::<String>()
    };
    let dash = shot(&app);
    assert!(
        dash.contains("repo0") && dash.contains("alpha tool") && dash.contains("~2"),
        "{dash}"
    );
    for (keys, needle) in [
        (vec![Key::Enter], "on_dirty"),
        (vec![Key::Esc, Key::Char('p')], "1 updated"),
        (vec![Key::Char('c')], "changelog"),
        (vec![Key::Esc, Key::Esc, Key::Char('h')], "started"),
        (vec![Key::Esc, Key::Char('w')], "repos  last sync"),
        (vec![Key::Esc, Key::Char('e')], "concurrency"),
    ] {
        for k in keys {
            app.key(k);
        }
        let s = shot(&app);
        assert!(
            s.contains(needle),
            "screen {:?} lacks {needle:?}:\n{s}",
            app.screen()
        );
    }
    let (rtx, _rrx) = std::sync::mpsc::channel();
    app.handle(Msg::Dirty {
        path: "o/repo0".into(),
        name: "repo0".into(),
        reply: rtx,
    });
    assert!(shot(&app).contains("uncommitted changes"));
}
