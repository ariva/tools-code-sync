//! Dashboard table, repo detail popup, edit popup, dirty-repo prompt.

use ratatui::Frame;
use ratatui::layout::{Constraint, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Cell, Paragraph, Row, Table, TableState, Wrap};

use super::app::EDIT_FIELDS;
use super::{App, clear_block};
use crate::config::{self, State};
use crate::info;

pub fn state_color(s: State) -> Color {
    match s {
        State::UpToDate => Color::Green,
        State::Ahead => Color::Magenta,
        State::Behind | State::New => Color::Cyan,
        State::Dirty | State::Missing => Color::Yellow,
        State::Diverged | State::Error | State::Gone => Color::Red,
    }
}

pub fn verdict_color(v: &str) -> Color {
    match v {
        "active" => Color::Green,
        "quiet" => Color::Yellow,
        "stale" => Color::Red,
        _ => Color::Gray,
    }
}

pub fn draw(f: &mut Frame, app: &App, area: Rect) {
    let ws = app.ws.lock().unwrap();
    let title = format!(
        " code-sync  {}  {} repos  last sync {}{} ",
        ws.file.display(),
        ws.repo_count(),
        ws.data.last_synced.as_deref().unwrap_or("never"),
        if !app.search.is_empty() {
            format!("  filter: {}", app.search)
        } else if let Some((n, _)) = &app.jump {
            format!("  go to: {n}")
        } else {
            String::new()
        }
    );
    let cols: Vec<&str> = app.visible_columns().collect();
    let act = ws.opts(&app.global).activity();
    let header = Row::new(
        ["no.", ""]
            .into_iter()
            .chain(cols.iter().map(|c| config::column_label(c))),
    )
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
                    // as `info` judges it: the last GitHub push, else the local HEAD date
                    "verdict" => {
                        let head = st
                            .as_ref()
                            .and_then(|s| s.committed_at.as_deref())
                            .or(r.committed_at.as_deref());
                        let v = info::repo_verdict(r, head, act);
                        Cell::from(Span::styled(v, Style::default().fg(verdict_color(v))))
                    }
                    "branch" => Cell::from(branch.clone()),
                    "+/-" => Cell::from(ab.clone()),
                    "changes" => Cell::from(changes.clone()),
                    "dirty" => Cell::from(r.on_dirty.map(|o| o.name()).unwrap_or("?")),
                    "synced" => Cell::from(
                        r.updated_at
                            .as_deref()
                            .map(config::minute)
                            .unwrap_or("-".into()),
                    ),
                    // the clone's HEAD when there is one, else the file's value
                    "commit" => Cell::from(
                        st.as_ref()
                            .and_then(|s| s.committed_at.as_deref().map(config::minute))
                            .unwrap_or_else(|| config::cell(r, c)),
                    ),
                    _ => Cell::from(config::cell(r, c)),
                }
            };
            Row::new(
                [
                    Cell::from(ws.list_no(&r.path).to_string()),
                    Cell::from(if r.sync { "[x]" } else { "[ ]" }),
                ]
                .into_iter()
                .chain(cols.iter().map(|c| cell(c))),
            )
        })
        .collect();
    drop(ws);
    let widths: Vec<Constraint> = [Constraint::Length(4), Constraint::Length(3)]
        .into_iter()
        .chain(cols.iter().map(|c| match *c {
            "name" => Constraint::Min(18),
            "description" | "path" | "url" => Constraint::Min(10),
            "group" => Constraint::Length(wg as u16),
            "nickname" => Constraint::Length(wk as u16),
            "state" | "branch" => Constraint::Length(12),
            "+/-" | "dirty" | "tree" => Constraint::Length(5),
            "changes" => Constraint::Length(10),
            "synced" | "commit" => Constraint::Length(16),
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
    // the same header and rows as `info`: name, row in the default `list` order, workspace, group
    let (dir, no, ws_name, act) = {
        let ws = app.ws.lock().unwrap();
        (
            ws.repo_dir(&r),
            ws.list_no(&r.path),
            config::registry_name(&ws.file),
            r.activity.unwrap_or(ws.opts(&app.global).activity()),
        )
    };
    let st = app.git.get(&r.path).cloned().flatten();
    let github = app
        .github
        .as_ref()
        .filter(|(p, _)| *p == r.path)
        .map(|(_, g)| g);
    let e = info::Entry {
        r: &r,
        no,
        workspace: &ws_name,
        dir: &dir,
        cloned: crate::git::is_repo(&dir),
        status: st.as_ref(),
        facts: app.facts.as_ref(),
        github,
        github_loading: app.github_loading,
        act,
    };
    let inner = clear_block(f, area, &e.header());
    let mut lines = numbered_lines(e.rows());
    if !r.description.long.is_empty() {
        lines.push(Line::raw(""));
        lines.push(Line::raw(r.description.long.clone()));
    }
    f.render_widget(
        Paragraph::new(lines)
            .wrap(Wrap { trim: false })
            .scroll((app.detail_scroll, 0)),
        inner,
    );
}

/// `info`'s lines, numbers and all: dividers bold, labels gray.
fn numbered_lines(rows: Vec<info::Row>) -> Vec<Line<'static>> {
    info::numbered(rows)
        .into_iter()
        .flat_map(|(no, row)| match row {
            info::Row::Section(name) => vec![
                Line::raw(""),
                Line::styled(
                    info::divider(&no, name),
                    Style::default().add_modifier(Modifier::BOLD),
                ),
            ],
            info::Row::Item(k, v) => vec![Line::from(vec![
                Span::styled(
                    format!("{no:<4} {k:<15} "),
                    Style::default().fg(Color::Gray),
                ),
                Span::raw(v),
            ])],
            info::Row::Note(t) => vec![Line::raw(format!("     {t}"))],
        })
        .skip(1) // no blank line above the first divider
        .collect()
}

/// `I`: the current repo's owner, the same rows as `info <owner URL>`.
pub fn draw_owner(f: &mut Frame, app: &App, area: Rect) {
    let ws = app.ws.lock().unwrap();
    let group = ws
        .data
        .groups
        .iter()
        .find(|g| g.url.eq_ignore_ascii_case(&app.owner_url));
    let ws_name = config::registry_name(&ws.file);
    let title = format!(
        "{}  {}",
        app.owner_url,
        if group.is_some() {
            format!("workspace {ws_name}")
        } else {
            format!("not in workspace {ws_name}")
        }
    );
    let lines = numbered_lines(info::owner_rows(
        &app.owner_url,
        app.owner.as_ref(),
        app.owner_loading,
        group,
        ws.opts(&app.global).activity(),
        &ws_name,
    ));
    drop(ws);
    let inner = clear_block(f, area, &title);
    f.render_widget(
        Paragraph::new(lines)
            .wrap(Wrap { trim: false })
            .scroll((app.detail_scroll, 0)),
        inner,
    );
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
                Style::default().fg(Color::Gray)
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
        Style::default().fg(Color::Gray),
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
