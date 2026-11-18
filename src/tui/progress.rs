//! Sync progress popup: running counters, one line per finished repo, filters,
//! changelog of new commits.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{List, ListItem, Paragraph};

use super::app::{Filter, ProgressRow};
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
    // counters (with the summary once finished), tabs, a blank line, the rows
    let [head, body] = Layout::vertical([Constraint::Length(3), Constraint::Min(1)]).areas(inner);

    let done = p.lines.len();
    // running: the repos in flight; finished: the summary instead
    let tail = match &p.summary {
        Some(s) => format!(
            "{} updated, {} cloned, {} skipped, {} failed, {} ms",
            s.updated, s.cloned, s.skipped, s.failed, s.duration_ms
        ),
        None if p.active.is_empty() => "active: -".into(),
        None => format!("active: {}", p.active.join(", ")),
    };
    let mut head_lines = vec![Line::raw(format!("{done}/{} done   {tail}", p.total))];
    let tab = |name: &str, fl: Filter| {
        let on = p.filter == fl;
        Span::styled(
            format!(" {name} "),
            if on {
                Style::default().add_modifier(Modifier::REVERSED)
            } else {
                Style::default().fg(Color::Gray)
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

    let items: Vec<ListItem> = p
        .rows()
        .into_iter()
        .map(|row| match row {
            ProgressRow::Line(l) => {
                let hash = l
                    .hash
                    .as_deref()
                    .map(|h| &h[..h.len().min(8)])
                    .unwrap_or("-");
                ListItem::new(Line::from(vec![
                    Span::raw(format!(
                        "{:<5} {:<36} ",
                        if l.no == 0 {
                            "-".into()
                        } else {
                            format!("#{}", l.no)
                        },
                        l.name
                    )),
                    Span::styled(
                        format!("{:<12} ", l.state.name()),
                        Style::default().fg(state_color(l.state)),
                    ),
                    Span::raw(format!("{hash:<8} {}", l.msg)),
                ]))
            }
            ProgressRow::NoCommits => ListItem::new("          (no commits in range)"),
            ProgressRow::Log(c) => {
                ListItem::new(format!("          {c}")).style(Style::default().fg(Color::Gray))
            }
        })
        .collect();
    // the tail stays visible while running, until the user scrolls up
    let visible = body.height as usize;
    p.shown.set(visible);
    let max_top = items.len().saturating_sub(visible);
    let skip = if p.pinned {
        p.scroll.min(max_top)
    } else {
        max_top
    };
    f.render_widget(List::new(items.into_iter().skip(skip)), body);
}
