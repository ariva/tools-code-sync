//! Settings, columns and help popups.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::widgets::{List, ListItem, ListState, Paragraph};

use super::app::{HELP, SETTINGS};
use super::{App, clear_block};

pub fn draw(f: &mut Frame, app: &App, area: Rect) {
    let inner = clear_block(f, area, "settings (this workspace)");
    let items: Vec<ListItem> = SETTINGS
        .iter()
        .enumerate()
        .map(|(i, k)| ListItem::new(format!("{k:<14} {}", app.setting_value(i))))
        .collect();
    let list = List::new(items)
        .highlight_style(Style::default().add_modifier(Modifier::REVERSED))
        .highlight_symbol("> ");
    let mut st = ListState::default().with_selected(Some(app.settings_cursor));
    f.render_stateful_widget(list, inner, &mut st);
}

/// `C`: sort order on the first row, then every column with its on/off flag, in display order.
pub fn draw_columns(f: &mut Frame, app: &App, area: Rect) {
    let inner = clear_block(f, area, "columns (this workspace)");
    let items: Vec<ListItem> = std::iter::once(format!("order  {}", app.order.name()))
        .chain(
            app.columns
                .iter()
                .map(|(c, on)| format!("{}    {c}", if *on { "[x]" } else { "[ ]" })),
        )
        .map(ListItem::new)
        .collect();
    let list = List::new(items)
        .highlight_style(Style::default().add_modifier(Modifier::REVERSED))
        .highlight_symbol("> ");
    let mut st = ListState::default().with_selected(Some(app.col_cursor));
    f.render_stateful_widget(list, inner, &mut st);
}

/// `?`: every key, scrolled with up/down.
pub fn draw_help(f: &mut Frame, app: &App, area: Rect) {
    let inner = clear_block(f, area, "keys");
    f.render_widget(Paragraph::new(HELP).scroll((app.help_scroll, 0)), inner);
}
