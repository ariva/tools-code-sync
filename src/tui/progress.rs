//! Sync progress popup: running counters, one line per finished repo, filters,
//! changelog of new commits.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{List, ListItem, Paragraph};

use super::app::Filter;
use super::dashboard::state_color;
use super::{App, clear_block};

pub fn draw(f: &mut Frame, app: &App, area: Rect) {
    let p = &app.progress;
    let title = if p.running {
        "sync: running"
    } else if p.summary.is_some() {
        "sync: finished"
    } else {
        "sync"
    };
    let inner = clear_block(f, area, title);
    let [head, body] = Layout::vertical([Constraint::Length(3), Constraint::Min(1)]).areas(inner);

    let done = p.lines.len();
    let mut head_lines = vec![Line::raw(format!(
        "{done}/{} done   active: {}",
        p.total,
        if p.active.is_empty() {
            "-".to_string()
        } else {
            p.active.join(", ")
        }
    ))];
    if let Some(s) = &p.summary {
        head_lines.push(Line::raw(format!(
            "{} updated, {} cloned, {} skipped, {} failed, {} ms",
            s.updated, s.cloned, s.skipped, s.failed, s.duration_ms
        )));
    }
    let tab = |name: &str, fl: Filter| {
        let on = p.filter == fl;
        Span::styled(
            format!(" {name} "),
            if on {
                Style::default().add_modifier(Modifier::REVERSED)
            } else {
                Style::default().fg(Color::DarkGray)
            },
        )
    };
    head_lines.push(Line::from(vec![
        tab("all", Filter::All),
        tab("updated", Filter::Updated),
        tab("failed", Filter::Failed),
        tab("skipped", Filter::Skipped),
        Span::raw(if p.changelog { "   changelog" } else { "" }),
    ]));
    f.render_widget(Paragraph::new(head_lines), head);

    let mut items: Vec<ListItem> = vec![];
    for l in p.lines.iter().filter(|l| l.passes(p.filter)) {
        let hash = l
            .hash
            .as_deref()
            .map(|h| &h[..h.len().min(8)])
            .unwrap_or("-");
        items.push(ListItem::new(Line::from(vec![
            Span::raw(format!("{:<36} ", l.name)),
            Span::styled(
                format!("{:<12} ", l.state.name()),
                Style::default().fg(state_color(l.state)),
            ),
            Span::raw(format!("{hash:<8} {}", l.msg)),
        ])));
        if p.changelog && l.changed() {
            match p.logs.get(&l.name) {
                Some(log) if log.is_empty() => {
                    items.push(ListItem::new("    (no commits in range)"))
                }
                Some(log) => items.extend(log.iter().map(|c| {
                    ListItem::new(format!("    {c}")).style(Style::default().fg(Color::DarkGray))
                })),
                None => {}
            }
        }
    }
    // keep the tail visible while running
    let visible = body.height as usize;
    let skip = items.len().saturating_sub(visible);
    f.render_widget(List::new(items.into_iter().skip(skip)), body);
}
