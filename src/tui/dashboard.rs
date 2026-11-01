//! Dashboard table, repo detail popup, edit popup, dirty-repo prompt.

use ratatui::Frame;
use ratatui::layout::{Constraint, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Cell, Paragraph, Row, Table, TableState, Wrap};

use super::app::EDIT_FIELDS;
use super::{App, clear_block};
use crate::config::{self, State};

pub fn state_color(s: State) -> Color {
    match s {
        State::UpToDate => Color::Green,
        State::Ahead => Color::Magenta,
        State::Behind | State::New => Color::Cyan,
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
    let cols: Vec<&str> = app.visible_columns().collect();
    let header = Row::new(std::iter::once("").chain(cols.iter().map(|c| config::column_label(c))))
        .style(Style::default().add_modifier(Modifier::BOLD));
    // group / nickname columns are as wide as their longest value
    let (wg, wk) = ws.repos().fold((5, 8), |(g, k), r| {
        (
            g.max(r.group.as_deref().map_or(0, str::len)),
            k.max(r.nickname.as_deref().map_or(0, str::len)),
        )
    });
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
            let cell = |c: &str| -> Cell {
                match c {
                    "state" => Cell::from(Span::styled(
                        r.state.name(),
                        Style::default().fg(state_color(r.state)),
                    )),
                    "branch" => Cell::from(branch.clone()),
                    "+/-" => Cell::from(ab.clone()),
                    "changes" => Cell::from(changes.clone()),
                    "dirty" => Cell::from(r.on_dirty.map(|o| o.name()).unwrap_or("?")),
                    // `2026-10-10 14:05`: the file's ISO stamp cut to the minute
                    "synced" => Cell::from(
                        r.updated_at
                            .as_deref()
                            .map(|d| d[..d.len().min(16)].replace('T', " "))
                            .unwrap_or("-".into()),
                    ),
                    _ => Cell::from(config::cell(r, c)),
                }
            };
            Row::new(
                std::iter::once(Cell::from(if r.sync { "[x]" } else { "[ ]" }))
                    .chain(cols.iter().map(|c| cell(c))),
            )
        })
        .collect();
    drop(ws);
    let widths: Vec<Constraint> = std::iter::once(Constraint::Length(3))
        .chain(cols.iter().map(|c| match *c {
            "name" => Constraint::Min(18),
            "description" | "path" | "url" => Constraint::Min(10),
            "group" => Constraint::Length(wg as u16),
            "nickname" => Constraint::Length(wk as u16),
            "state" | "branch" => Constraint::Length(12),
            "+/-" | "dirty" | "tree" => Constraint::Length(5),
            "changes" => Constraint::Length(10),
            "synced" => Constraint::Length(16),
            _ => Constraint::Length(8),
        }))
        .collect();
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
        kv("submodules", if r.submodules { "on" } else { "off" }.into()),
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

/// `e`: one line per field; the line under the cursor shows the typed text while editing.
pub fn draw_edit(f: &mut Frame, app: &App, area: Rect) {
    let Some(r) = app.current_repo() else { return };
    let inner = clear_block(f, area, &format!("edit {}", r.name));
    let mut lines: Vec<Line> = EDIT_FIELDS
        .iter()
        .enumerate()
        .map(|(i, k)| {
            let bold = Style::default().add_modifier(Modifier::BOLD);
            let rev = Style::default().add_modifier(Modifier::REVERSED);
            // typing: the char under the cursor is reversed (a space past the end)
            let value: Vec<Span> = match (i == app.edit_cursor, &app.edit_buf) {
                (true, Some(b)) => {
                    let at = b
                        .char_indices()
                        .nth(app.edit_pos)
                        .map(|(x, _)| x)
                        .unwrap_or(b.len());
                    let (head, rest) = b.split_at(at);
                    let mut it = rest.chars();
                    let cur = it.next().map(String::from).unwrap_or(" ".into());
                    vec![
                        Span::styled(head.to_string(), bold),
                        Span::styled(cur, bold.add_modifier(Modifier::REVERSED)),
                        Span::styled(it.as_str().to_string(), bold),
                    ]
                }
                (true, None) => vec![Span::styled(App::edit_value(&r, k), rev)],
                _ => vec![Span::raw(App::edit_value(&r, k))],
            };
            // the field name lights up with the row, so an empty value is still visibly picked
            let label = if i == app.edit_cursor {
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::DarkGray)
            };
            let mut spans = vec![Span::styled(
                format!("{} {k:<12}", if i == app.edit_cursor { ">" } else { " " }),
                label,
            )];
            spans.extend(value);
            Line::from(spans)
        })
        .collect();
    lines.push(Line::raw(""));
    lines.push(Line::styled(
        "empty clears group, nickname, branch, description. path renames the folder on disk.",
        Style::default().fg(Color::DarkGray),
    ));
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
