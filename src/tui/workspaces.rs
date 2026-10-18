//! Workspaces popup (registry, switch, set default) and history popup.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::widgets::{List, ListItem, ListState, Paragraph};

use super::{App, clear_block};
use crate::config::{self, Workspace};

pub fn draw(f: &mut Frame, app: &App, area: Rect) {
    let inner = clear_block(f, area, "workspaces");
    if app.global.workspaces.is_empty() {
        f.render_widget(
            Paragraph::new("no registered workspaces: run `code-sync init` in a folder"),
            inner,
        );
        return;
    }
    let current = app.ws.lock().unwrap().file.canonicalize().ok();
    let items: Vec<ListItem> = app
        .global
        .workspaces
        .iter()
        .zip(config::registry_ids(&app.global))
        .map(|(p, id)| {
            let ws = config::registry_file(p).and_then(|f| Workspace::load(&f).ok());
            let mark = format!(
                "{}{}",
                if app.global.default_workspace.as_ref() == Some(p) {
                    "*"
                } else {
                    " "
                },
                if current.as_ref() == Some(p) {
                    ">"
                } else {
                    " "
                }
            );
            let info = match ws {
                Some(w) => format!(
                    "{:>4} repos  last sync {}",
                    w.repo_count(),
                    w.data.last_synced.as_deref().unwrap_or("never")
                ),
                None => "(marker file missing)".into(),
            };
            ListItem::new(format!("{mark} {id:<4} {:<50} {info}", p.display()))
        })
        .collect();
    let list = List::new(items).highlight_style(Style::default().add_modifier(Modifier::REVERSED));
    let mut st = ListState::default().with_selected(Some(app.ws_cursor));
    f.render_stateful_widget(list, inner, &mut st);
}

pub fn draw_history(f: &mut Frame, app: &App, area: Rect) {
    let inner = clear_block(f, area, "sync history (newest first)");
    let mut items = vec![
        ListItem::new(format!(
            "{:<20} {:>8} {:>5} {:>7} {:>6} {:>7} {:>6}",
            "started", "ms", "total", "updated", "failed", "skipped", "cloned"
        ))
        .style(Style::default().add_modifier(Modifier::BOLD)),
    ];
    if app.history.is_empty() {
        items.push(ListItem::new("no runs yet"));
    }
    items.extend(app.history.iter().map(|r| {
        ListItem::new(format!(
            "{:<20} {:>8} {:>5} {:>7} {:>6} {:>7} {:>6}",
            r.started_at, r.duration_ms, r.total, r.updated, r.failed, r.skipped, r.cloned
        ))
    }));
    f.render_widget(List::new(items), inner);
}
