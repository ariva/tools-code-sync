//! Terminal dashboard: ratatui + crossterm. `app.rs` holds state and the reducer;
//! the other files only draw.

pub mod app;
mod dashboard;
mod progress;
mod settings;
mod workspaces;

use std::time::Duration;

use anyhow::Result;
use ratatui::Frame;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, Clear, Paragraph};

use crate::config::{Global, Workspace};
pub use app::{App, Key, Msg, Screen};

pub fn run(ws: Workspace, global: Global, dry: bool) -> Result<()> {
    let mut app = App::new(ws, global);
    app.dry_run = dry;
    let mut term = ratatui::init(); // installs a panic hook that restores the terminal
    let res = event_loop(&mut term, &mut app);
    ratatui::restore();
    res
}

fn event_loop(term: &mut ratatui::DefaultTerminal, app: &mut App) -> Result<()> {
    while !app.quit {
        while let Ok(m) = app.rx.try_recv() {
            app.handle(m);
        }
        term.draw(|f| draw(f, app))?;
        if event::poll(Duration::from_millis(100))?
            && let Event::Key(k) = event::read()?
            && k.kind == KeyEventKind::Press
        {
            if k.modifiers.contains(KeyModifiers::CONTROL) && k.code == KeyCode::Char('c') {
                break;
            }
            let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
            app.key(match k.code {
                KeyCode::Char(c) => Key::Char(c),
                KeyCode::Up => Key::Up,
                KeyCode::Down => Key::Down,
                KeyCode::Left if ctrl => Key::WordLeft,
                KeyCode::Right if ctrl => Key::WordRight,
                KeyCode::Left => Key::Left,
                KeyCode::Right => Key::Right,
                KeyCode::Enter => Key::Enter,
                KeyCode::Esc => Key::Esc,
                KeyCode::Backspace => Key::Backspace,
                KeyCode::Delete => Key::Delete,
                KeyCode::Home => Key::Home,
                KeyCode::End => Key::End,
                KeyCode::PageUp => Key::PageUp,
                KeyCode::PageDown => Key::PageDown,
                _ => Key::Other,
            });
        }
    }
    Ok(())
}

/// Full frame: dashboard plus the current popup and footer. Public for headless tests.
pub fn draw(f: &mut Frame, app: &App) {
    let [body, footer] =
        Layout::vertical([Constraint::Min(1), Constraint::Length(2)]).areas(f.area());
    // Dashboard is always the base layer; popups draw over it.
    dashboard::draw(f, app, body);
    match app.screen() {
        Screen::Dashboard => {}
        Screen::Detail => dashboard::draw_detail(f, app, popup(body, 80, 90)),
        Screen::Owner => dashboard::draw_owner(f, app, popup(body, 80, 90)),
        Screen::DirtyPrompt => dashboard::draw_dirty(f, app, popup(body, 70, 30)),
        Screen::Progress => progress::draw(f, app, popup(body, 90, 80)),
        Screen::History => workspaces::draw_history(f, app, popup(body, 80, 60)),
        Screen::Workspaces => workspaces::draw(f, app, popup(body, 80, 60)),
        Screen::Settings => settings::draw(f, app, popup(body, 60, 50)),
        Screen::Columns => settings::draw_columns(f, app, popup(body, 50, 70)),
        Screen::Edit => dashboard::draw_edit(f, app, popup(body, 70, 70)),
        Screen::Help => settings::draw_help(f, app, popup(body, 80, 90)),
    }
    let msg = if app.status_msg.is_empty() {
        app.footer().to_string()
    } else {
        app.status_msg.clone()
    };
    let style = if app.status_msg.is_empty() {
        Style::default().fg(Color::Gray)
    } else {
        Style::default().fg(Color::Yellow)
    };
    f.render_widget(
        Paragraph::new(Line::styled(msg, style)).block(Block::default()),
        footer,
    );
}

/// Centered rectangle, `pw`/`ph` percent of `area`.
fn popup(area: Rect, pw: u16, ph: u16) -> Rect {
    let [_, mid, _] = Layout::vertical([
        Constraint::Percentage((100 - ph) / 2),
        Constraint::Percentage(ph),
        Constraint::Percentage((100 - ph) / 2),
    ])
    .areas(area);
    let [_, r, _] = Layout::horizontal([
        Constraint::Percentage((100 - pw) / 2),
        Constraint::Percentage(pw),
        Constraint::Percentage((100 - pw) / 2),
    ])
    .areas(mid);
    r
}

fn clear_block(f: &mut Frame, area: Rect, title: &str) -> Rect {
    f.render_widget(Clear, area);
    let b = Block::bordered().title(format!(" {title} "));
    let inner = b.inner(area);
    f.render_widget(b, area);
    inner
}
