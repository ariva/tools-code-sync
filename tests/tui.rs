//! Reducer only: messages and keys in, state out. No terminal.
mod common;
use code_sync::config::*;
use code_sync::history::Run;
use code_sync::sync::SyncEvent;
use code_sync::tui::app::{COLUMNS, EDIT_FIELDS, Filter, SETTINGS, Screen};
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
    app.offline = true; // no GitHub request from a test
    app.key(Key::Char('i'));
    assert_eq!(app.screen(), Screen::Detail, "i opens the detail popup too");
    assert!(app.facts.is_none(), "not cloned: no facts");
    assert!(!app.github_loading, "offline: nothing fetched");
    let path = app.current_path().unwrap().clone();
    app.handle(Msg::Github {
        path: "o/other".into(),
        result: Box::new(Err("late".into())),
    });
    assert!(app.github.is_none(), "another repo's answer is dropped");
    app.handle(Msg::Github {
        path: path.clone(),
        result: Box::new(Ok(code_sync::github::RepoInfo {
            name: "repo0".into(),
            stargazers_count: 7,
            ..Default::default()
        })),
    });
    assert!(!app.github_loading);
    assert_eq!(
        app.github
            .as_ref()
            .unwrap()
            .1
            .as_ref()
            .unwrap()
            .stargazers_count,
        7
    );
    // `I`: the owner popup; offline, so the GitHub facts are a message until they land
    app.key(Key::Esc);
    app.key(Key::Char('I'));
    assert_eq!(app.screen(), Screen::Owner);
    assert_eq!(app.owner_url, "https://github.com/o");
    assert!(!app.owner_loading && app.owner.is_none());
    app.handle(Msg::Owner {
        url: "https://github.com/x".into(),
        result: Box::new(Err("late".into())),
    });
    assert!(app.owner.is_none(), "another owner's answer is dropped");
    app.handle(Msg::Owner {
        url: "https://github.com/o".into(),
        result: Box::new(Ok(code_sync::github::OwnerInfo {
            login: "o".into(),
            ..Default::default()
        })),
    });
    assert!(matches!(&app.owner, Some(Ok(o)) if o.login == "o"));
    app.key(Key::Esc);
    app.key(Key::Char('i')); // back in the detail popup for the toggles below
    app.key(Key::Char('m'));
    assert!(
        !app.current_repo().unwrap().submodules,
        "m toggles submodules"
    );
    app.key(Key::Esc);
    assert_eq!(app.screen(), Screen::Dashboard);
    // help: ? or h open it, scroll, esc or ? close it
    app.key(Key::Char('h'));
    assert_eq!(app.screen(), Screen::Help);
    app.key(Key::Down);
    app.key(Key::Down);
    app.key(Key::Up);
    assert_eq!(app.help_scroll, 1);
    app.key(Key::Char('?'));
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
    assert_eq!(
        (app.progress.lines[0].no, app.progress.lines[1].no),
        (1, 2),
        "the `no.` column's number"
    );
    // rows come out by number, whatever order the workers finished in
    app.handle(Msg::Sync(SyncEvent::Done {
        name: "repo1".into(),
        state: State::UpToDate,
        old_hash: None,
        hash: None,
        msg: "again".into(),
    }));
    app.progress.lines.swap(0, 2);
    let order: Vec<usize> = app
        .progress
        .rows()
        .iter()
        .map(|r| match r {
            code_sync::tui::app::ProgressRow::Line(l) => l.no,
            _ => 0,
        })
        .collect();
    assert_eq!(order, vec![1, 2, 2]);
    app.progress.lines.swap(0, 2);
    app.progress.lines.pop();
    app.key(Key::Char('u'));
    assert_eq!(app.progress.filter, Filter::Updated);
    // esc hides the popup; `s` while running comes back to it instead of starting another sync
    app.key(Key::Esc);
    assert_eq!(app.screen(), Screen::Dashboard);
    app.key(Key::Char('s'));
    assert_eq!(app.screen(), Screen::Progress);
    assert!(app.status_msg.contains("already running"));
    // left/right walk the tabs; the rows follow the filter
    app.key(Key::Right);
    assert_eq!(app.progress.filter, Filter::Failed);
    assert_eq!(app.progress.rows().len(), 1);
    app.key(Key::Left);
    app.key(Key::Left);
    assert_eq!(
        (app.progress.filter, app.progress.rows().len()),
        (Filter::All, 2)
    );
    // scrolling: 2 rows in a 1-row body; up pins the first row, end follows the tail again
    app.progress.shown.set(1);
    app.key(Key::Up);
    assert!(app.progress.pinned && app.progress.scroll == 0);
    app.key(Key::End);
    assert!(!app.progress.pinned);
    app.key(Key::Home);
    assert!(app.progress.pinned && app.progress.scroll == 0);
    app.key(Key::PageDown);
    assert!(!app.progress.pinned, "past the last row: follow the tail");
    app.key(Key::Char('u'));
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
    app.key(Key::Char('o'));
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
            committed_at: None,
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
        dash.contains("nickname") && dash.contains("repo0") && dash.contains("~2"),
        "{dash}"
    );
    assert!(
        dash.find("dirty") < dash.find("state") && dash.find("state") < dash.find("last synced"),
        "header follows config::COLUMNS: {dash}"
    );
    assert!(
        !dash.contains("alpha tool"),
        "description is off by default"
    );
    for (keys, needle) in [
        (vec![Key::Enter], "on_dirty"),
        (vec![Key::Esc, Key::Char('p')], "1 updated"),
        (vec![Key::Char('c')], "changelog"),
        (vec![Key::Esc, Key::Esc, Key::Char('H')], "started"),
        (vec![Key::Esc, Key::Char('?')], "this help"),
        (vec![Key::Esc, Key::Char('w')], "repos  last sync"),
        (vec![Key::Esc, Key::Char('o')], "concurrency"),
        (vec![Key::Esc, Key::Char('C')], "[ ]    description"),
        (vec![Key::Esc, Key::Char('e')], "edit repo0"),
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

#[test]
fn columns_missing_from_the_file_sit_at_their_shared_list_place() {
    let (_t, mut app) = app_with(1);
    {
        let mut ws = app.ws.lock().unwrap();
        // a file written before `commit` existed, with `synced` moved to the front
        ws.data.tui.columns = ["state", "synced", "name", "path"]
            .map(String::from)
            .to_vec();
        ws.save().unwrap();
    }
    app.reload();
    let names: Vec<&str> = app.columns.iter().map(|(c, _)| *c).collect();
    let pos = |c: &str| names.iter().position(|x| *x == c).unwrap();
    assert_eq!(pos("commit"), pos("synced") + 1, "{names:?}");
    assert!(!app.columns[pos("commit")].1, "hidden until toggled on");
    assert_eq!(
        pos("group"),
        0,
        "nothing listed before it in the shared list"
    );
}

#[test]
fn page_and_home_end_keys_move_every_cursor() {
    let (_t, mut app) = app_with(25);
    app.key(Key::PageDown);
    assert_eq!(app.cursor, 10);
    app.key(Key::End);
    assert_eq!(app.cursor, 24);
    app.key(Key::PageDown);
    assert_eq!(app.cursor, 24, "stays on the last row");
    app.key(Key::PageUp);
    assert_eq!(app.cursor, 14);
    app.key(Key::Home);
    assert_eq!(app.cursor, 0);
    app.key(Key::PageUp);
    assert_eq!(app.cursor, 0);
    // columns popup: row 0 is the order, the last row the last column
    app.key(Key::Char('C'));
    app.key(Key::End);
    assert_eq!(app.col_cursor, COLUMNS.len());
    app.key(Key::Home);
    assert_eq!(app.col_cursor, 0);
    app.key(Key::Esc);
    // an empty dashboard does not panic
    let (_t2, mut empty) = app_with(0);
    empty.key(Key::End);
    empty.key(Key::PageDown);
    assert_eq!(empty.cursor, 0);
}

#[test]
fn colon_jumps_to_a_row_number() {
    let (_t, mut app) = app_with(25);
    app.key(Key::Char(':'));
    app.key(Key::Char('1'));
    assert_eq!(app.cursor, 0, "row 1");
    app.key(Key::Char('2'));
    assert_eq!(app.cursor, 11, "row 12 as the second digit lands");
    app.key(Key::Char('x'));
    assert_eq!(app.jump.as_ref().unwrap().0, "12", "only digits count");
    app.key(Key::Enter);
    assert!(
        app.jump.is_none() && app.cursor == 11,
        "enter keeps the row"
    );
    // backspace edits; a number no row has leaves the cursor where the last match put it
    app.key(Key::Char(':'));
    app.key(Key::Char('2'));
    app.key(Key::Char('5'));
    assert_eq!(app.cursor, 24, "row 25");
    app.key(Key::Backspace);
    assert_eq!(app.cursor, 1, "row 2");
    app.key(Key::Char('9'));
    assert_eq!(app.cursor, 1, "no row 29");
    app.key(Key::Esc);
    assert!(app.jump.is_none());
    assert_eq!(app.cursor, 11, "esc goes back to the row before `:`");
    // numbers are the `no.` column, not the position in a filtered list
    app.key(Key::Char('/'));
    for c in "repo2".chars() {
        app.key(Key::Char(c));
    }
    app.key(Key::Enter);
    assert_eq!(app.rows.len(), 6, "repo2, repo20..repo24");
    // names sort as text: repo0, repo1, repo10..repo19, repo2, repo20 is row 14
    app.key(Key::Char(':'));
    for c in "14".chars() {
        app.key(Key::Char(c));
    }
    assert_eq!(app.rows[app.cursor], "o/repo20", "row 14 of the full list");
}

#[test]
fn verdict_column_follows_the_dates_and_thresholds() {
    use ratatui::backend::TestBackend;
    let (_t, mut app) = app_with(2);
    {
        let mut ws = app.ws.lock().unwrap();
        ws.find_repo_mut("o/repo0").unwrap().pushed_at = Some("2020-01-01T00:00:00Z".into());
        let r1 = ws.find_repo_mut("o/repo1").unwrap();
        r1.committed_at = Some(jiff::Timestamp::now().to_string());
        r1.archived = true;
        ws.save().unwrap();
    }
    app.reload();
    let mut term = ratatui::Terminal::new(TestBackend::new(160, 8)).unwrap();
    term.draw(|f| code_sync::tui::draw(f, &app)).unwrap();
    let b = term.backend().buffer();
    let text: String = (0..b.area.height)
        .map(|y| {
            (0..b.area.width)
                .map(|x| b[(x, y)].symbol())
                .collect::<String>()
                + "\n"
        })
        .collect();
    assert!(text.contains("verdict"), "{text}");
    let row = |name: &str| text.lines().find(|l| l.contains(name)).unwrap().to_string();
    assert!(row("repo0").contains("stale"), "{text}");
    assert!(row("repo1").contains("archived"), "{text}");
}

#[test]
fn dashboard_order_and_columns() {
    let (_t, mut app) = app_with(3);
    {
        let mut ws = app.ws.lock().unwrap();
        ws.find_repo_mut("o/repo2").unwrap().group = Some("lab".into());
        ws.find_repo_mut("o/repo1").unwrap().nickname = Some("one".into());
        ws.save().unwrap();
    }
    app.reload();
    assert_eq!(
        app.rows,
        vec!["o/repo2", "o/repo0", "o/repo1"],
        "grouped first, then by name, like `list`"
    );
    let shown = |app: &App| app.visible_columns().collect::<Vec<_>>();
    assert!(shown(&app).contains(&"nickname") && !shown(&app).contains(&"description"));

    app.key(Key::Char('C'));
    assert_eq!(app.screen(), Screen::Columns);
    app.key(Key::Right); // row 0: order group -> name
    assert_eq!(app.order, Order::Name);
    assert_eq!(app.rows, vec!["o/repo0", "o/repo1", "o/repo2"]);
    for _ in 0..COLUMNS.len() {
        app.key(Key::Down); // last row: description
    }
    app.key(Key::Char(' '));
    assert!(shown(&app).contains(&"description"));
    for _ in 0..3 {
        app.key(Key::Char('u')); // past the hidden url and path rows, above dirty
    }
    let cols = shown(&app);
    assert_eq!(cols[cols.len() - 2], "description", "moved above dirty");
    while app.columns[app.col_cursor - 1].0 != "name" {
        app.key(Key::Up);
    }
    app.key(Key::Char(' '));
    assert!(shown(&app).contains(&"name"), "name cannot be hidden");
    app.key(Key::Esc);
    assert_eq!(app.screen(), Screen::Dashboard);

    // saved in the workspace file and read back
    let on_disk = Workspace::load(&app.ws.lock().unwrap().file.clone()).unwrap();
    assert_eq!(on_disk.data.tui.order, Some(Order::Name));
    assert_eq!(
        on_disk.data.tui.columns.len(),
        COLUMNS.len() - 2,
        "path, url hidden"
    );
    let app2 = App::new(on_disk, Global::default());
    assert_eq!((app2.order, shown(&app2)), (Order::Name, cols));

    // r: back to the defaults
    app.key(Key::Char('C'));
    app.key(Key::Char('r'));
    assert_eq!(app.order, Order::Group);
    assert_eq!(app.rows, vec!["o/repo2", "o/repo0", "o/repo1"]);
    assert!(!shown(&app).contains(&"description"));
    let on_disk = Workspace::load(&app.ws.lock().unwrap().file.clone()).unwrap();
    assert!(on_disk.data.tui.is_empty(), "defaults are not written");
}

#[test]
fn edit_popup_fields_save_like_set() {
    let (t, mut app) = app_with(2);
    let file = app.ws.lock().unwrap().file.clone();
    let on_disk = |path: &str| {
        Workspace::load(&file)
            .unwrap()
            .repos()
            .find(|r| r.path == path)
            .cloned()
            .unwrap()
    };
    let type_in = |app: &mut App, s: &str| {
        app.key(Key::Enter);
        assert!(app.edit_buf.is_some());
        for _ in
            0..App::edit_value(&app.current_repo().unwrap(), EDIT_FIELDS[app.edit_cursor]).len()
        {
            app.key(Key::Backspace);
        }
        for c in s.chars() {
            app.key(Key::Char(c));
        }
        app.key(Key::Enter);
        assert!(app.edit_buf.is_none());
    };
    app.key(Key::Char('e'));
    assert_eq!(app.screen(), Screen::Edit);
    // group, then name; q while typing is a letter, not quit
    type_in(&mut app, "lab");
    app.key(Key::Down);
    type_in(&mut app, "quiet");
    assert!(!app.quit);
    let r = on_disk("o/repo0");
    assert_eq!(
        (r.group.as_deref(), r.name.as_str()),
        (Some("lab"), "quiet")
    );
    assert_eq!(app.cursor, 0, "cursor follows the renamed repo");
    // cursor keys: home, word jumps, left/right, delete
    app.key(Key::Enter); // "quiet"
    app.key(Key::Home);
    app.key(Key::Char('x'));
    app.key(Key::End);
    app.key(Key::Left);
    app.key(Key::Delete);
    app.key(Key::WordLeft);
    app.key(Key::Char('-'));
    app.key(Key::WordRight);
    app.key(Key::Right);
    app.key(Key::Char('!'));
    assert_eq!(app.edit_buf.as_deref(), Some("-xquie!"));
    app.key(Key::Esc);
    // empty name refused, esc cancels typing
    app.key(Key::Enter);
    for _ in 0..5 {
        app.key(Key::Backspace);
    }
    app.key(Key::Enter);
    assert_eq!(app.status_msg, "name cannot be empty");
    assert_eq!(on_disk("o/repo0").name, "quiet");
    app.key(Key::Enter);
    app.key(Key::Char('x'));
    app.key(Key::Esc);
    assert_eq!(app.screen(), Screen::Edit);
    assert_eq!(on_disk("o/repo0").name, "quiet");
    // nickname, branch, description
    app.key(Key::Down);
    type_in(&mut app, "q");
    app.key(Key::Down);
    type_in(&mut app, "dev");
    for _ in 0..3 {
        app.key(Key::Down);
    }
    type_in(&mut app, "mine");
    let r = on_disk("o/repo0");
    assert_eq!(r.nickname.as_deref(), Some("q"));
    assert_eq!(r.default_branch.as_deref(), Some("dev"));
    assert!(r.description_custom && r.description.short == "mine");
    // url must parse; ssh_url follows
    app.key(Key::Up);
    type_in(&mut app, "nonsense");
    assert!(app.status_msg.contains("not a repo url"));
    type_in(&mut app, "git@github.com:o/renamed.git");
    let r = on_disk("o/repo0");
    assert_eq!(r.url, "https://github.com/o/renamed");
    assert_eq!(r.ssh_url.as_deref(), Some("git@github.com:o/renamed.git"));
    // path: folder renamed on disk, entry follows, cursor stays on it
    std::fs::create_dir_all(t.path().join("o/repo0")).unwrap();
    app.key(Key::Up);
    type_in(&mut app, "moved/repo0");
    assert!(t.path().join("moved/repo0").is_dir() && !t.path().join("o/repo0").exists());
    assert_eq!(app.current_path().map(String::as_str), Some("moved/repo0"));
    assert_eq!(on_disk("moved/repo0").name, "quiet");
    type_in(&mut app, "o/repo1");
    assert!(
        app.status_msg.starts_with("target exists"),
        "{}",
        app.status_msg
    );
    app.key(Key::Esc);
    assert_eq!(app.screen(), Screen::Dashboard);
}
