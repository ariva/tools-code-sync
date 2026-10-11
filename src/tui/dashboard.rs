//! Dashboard table, repo detail popup, dirty-repo prompt.

use ratatui::Frame;
use ratatui::layout::{Constraint, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Cell, Paragraph, Row, Table, TableState, Wrap};

use super::{App, clear_block};
use crate::config::State;

pub fn state_color(s: State) -> Color {
    match s {
        State::UpToDate => Color::Green,
        State::NeedsUpdate | State::New => Color::Cyan,
        State::Dirty | State::Missing => Color::Yellow,
        State::Diverged | State::Error | State::Gone => Color::Red,
    }
}

pub fn draw(f: &mut Frame, app: &App, area: Rect) {
    let ws = app.ws.lock().unwrap();
    let title = format!(
        " code-sync  {}  {} repos  last sync {}{} ",
        ws.file.display(),
        ws.repo_count(),
        ws.data.last_synced.as_deref().unwrap_or("never"),
        if app.search.is_empty() {
            String::new()
        } else {
            format!("  filter: {}", app.search)
        }
    );
    let header = Row::new([
        "",
        "name",
        "state",
        "branch",
        "+/-",
        "changes",
        "updated",
        "hash",
        "dirty",
        "description",
    ])
    .style(Style::default().add_modifier(Modifier::BOLD));
    let rows: Vec<Row> = app
        .rows
        .iter()
        .filter_map(|p| ws.repos().find(|r| &r.path == p))
        .map(|r| {
            let st = app.git.get(&r.path).cloned().flatten();
            let (branch, ab, changes) = match &st {
                Some(s) => (
                    s.branch.clone(),
                    format!("{}/{}", s.ahead, s.behind),
                    s.dirty_label(),
                ),
                None if app.git.contains_key(&r.path) => {
                    ("-".into(), "-".into(), "not cloned".into())
                }
                None => ("…".into(), "".into(), "".into()),
            };
            Row::new(vec![
                Cell::from(if r.sync { "[x]" } else { "[ ]" }),
                Cell::from(r.name.clone()),
                Cell::from(Span::styled(
                    r.state.name(),
                    Style::default().fg(state_color(r.state)),
                )),
                Cell::from(branch),
                Cell::from(ab),
                Cell::from(changes),
                Cell::from(
                    r.updated_at
                        .as_deref()
                        .map(|d| d[..d.len().min(16)].replace('T', " "))
                        .unwrap_or("-".into()),
                ),
                Cell::from(r.hash8().to_string()),
                Cell::from(r.on_dirty.map(|o| o.name()).unwrap_or("?")),
                Cell::from(r.description.short.clone()),
            ])
        })
        .collect();
    drop(ws);
    let widths = [
        Constraint::Length(3),
        Constraint::Min(18),
        Constraint::Length(12),
        Constraint::Length(12),
        Constraint::Length(5),
        Constraint::Length(10),
        Constraint::Length(16),
        Constraint::Length(8),
        Constraint::Length(5),
        Constraint::Min(10),
    ];
    let table = Table::new(rows, widths)
        .header(header)
        .block(Block::bordered().title(title))
        .row_highlight_style(Style::default().add_modifier(Modifier::REVERSED))
        .highlight_symbol("> ");
    let mut state = TableState::default().with_selected(if app.rows.is_empty() {
        None
    } else {
        Some(app.cursor)
    });
    f.render_stateful_widget(table, area, &mut state);
}

pub fn draw_detail(f: &mut Frame, app: &App, area: Rect) {
    let Some(r) = app.current_repo() else { return };
    let inner = clear_block(f, area, &r.name);
    let dir = app.ws.lock().unwrap().repo_dir(&r);
    let st = app.git.get(&r.path).cloned().flatten();
    let kv = |k: &str, v: String| {
        Line::from(vec![
            Span::styled(format!("{k:<14}"), Style::default().fg(Color::DarkGray)),
            Span::raw(v),
        ])
    };
    let mut lines = vec![
        kv("url", r.url.clone()),
        kv("ssh_url", r.ssh_url.clone().unwrap_or("-".into())),
        kv("path", dir.display().to_string()),
        kv("sync", if r.sync { "on".into() } else { "off".into() }),
        kv(
            "auth",
            r.auth
                .map(|a| format!("{a:?}").to_lowercase())
                .unwrap_or("(default)".into()),
        ),
        kv(
            "on_dirty",
            r.on_dirty
                .map(|o| o.name().to_string())
                .unwrap_or("(not decided)".into()),
        ),
        kv("state", r.state.name().into()),
        kv("hash", r.update_hash.clone().unwrap_or("-".into())),
        kv("updated_at", r.updated_at.clone().unwrap_or("-".into())),
        kv("pushed_at", r.pushed_at.clone().unwrap_or("-".into())),
        kv(
            "default branch",
            r.default_branch.clone().unwrap_or("-".into()),
        ),
        kv(
            "flags",
            format!(
                "{}{}",
                if r.archived { "archived " } else { "" },
                if r.fork { "fork" } else { "" }
            ),
        ),
    ];
    if let Some(s) = st {
        lines.push(kv(
            "git",
            format!(
                "{}  ahead {} behind {}  {}",
                s.branch,
                s.ahead,
                s.behind,
                s.dirty_label()
            ),
        ));
    }
    if let Some(e) = &r.error {
        lines.push(kv("error", e.clone()));
    }
    lines.push(Line::raw(""));
    lines.push(Line::raw(r.description.short.clone()));
    if !r.description.long.is_empty() {
        lines.push(Line::raw(r.description.long.clone()));
    }
    f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
}

pub fn draw_dirty(f: &mut Frame, app: &App, area: Rect) {
    let Some((_, name, _)) = &app.pending_dirty else {
        return;
    };
    let inner = clear_block(f, area, "local changes");
    let text = vec![
        Line::raw(format!(
            "{name} has uncommitted changes. How should sync handle it?"
        )),
        Line::raw("The answer is stored for this repo (change it later in the detail view)."),
        Line::raw(""),
        Line::raw("  f   fetch only: download, leave the branch and your changes alone (default)"),
        Line::raw("  s   stash, pull --ff-only, stash pop"),
        Line::raw("  k   skip: run no git command for this repo"),
    ];
    f.render_widget(Paragraph::new(text).wrap(Wrap { trim: false }), inner);
}
