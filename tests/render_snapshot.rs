// Prints the dashboard as text when run with --nocapture; for eyeballing the layout.
mod common;
use code_sync::config::*;
use code_sync::tui::{App, Key, Msg};
use ratatui::backend::TestBackend;

#[test]
fn print_dashboard() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ws = Workspace::create(tmp.path(), Format::Json);
    let g = ws.group_mut("https://github.com/ariva", Kind::GithubUser);
    let mut r = Repo::new(
        "tools-procs",
        "https://github.com/ariva/tools-procs",
        "ariva/tools-procs",
    );
    r.description.short = "Process snapshots and diffs".into();
    r.update_hash = Some("1fa8ee6c0000".into());
    r.updated_at = Some("2026-10-10T14:05:12Z".into());
    r.state = State::UpToDate;
    r.on_dirty = Some(OnDirty::Fetch);
    r.group = Some("tools".into());
    r.nickname = Some("procs".into());
    g.repos.push(r);
    let mut r2 = Repo::new(
        "tools-code-sync",
        "https://github.com/ariva/tools-code-sync",
        "ariva/tools-code-sync",
    );
    r2.state = State::Behind;
    r2.sync = false;
    g.repos.push(r2);
    ws.save().unwrap();
    let mut app = App::new(ws, Global::default());
    app.handle(Msg::Status {
        path: "ariva/tools-procs".into(),
        status: Some(code_sync::git::Status {
            branch: "main".into(),
            upstream: Some("origin/main".into()),
            ahead: 0,
            behind: 3,
            staged: 1,
            unstaged: 0,
            untracked: 2,
            committed_at: None,
        }),
    });
    app.handle(Msg::Status {
        path: "ariva/tools-code-sync".into(),
        status: None,
    });
    let mut term = ratatui::Terminal::new(TestBackend::new(150, 12)).unwrap();
    for screen in [
        vec![],
        vec![Key::Char('o')],
        vec![Key::Esc, Key::Enter],
        vec![Key::Esc, Key::Char('C')],
    ] {
        for k in screen {
            app.key(k);
        }
        term.draw(|f| code_sync::tui::draw(f, &app)).unwrap();
        let b = term.backend().buffer();
        for y in 0..b.area.height {
            let line: String = (0..b.area.width).map(|x| b[(x, y)].symbol()).collect();
            println!("{}", line.trim_end());
        }
        println!("{}", "-".repeat(150));
    }
}
