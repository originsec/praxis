mod about;
mod agents;
mod connector_author;
mod forms;
mod intercept;
mod llm;
mod orchestrator;
mod service;

use crate::app::{App, SettingsState, SettingsTab};
use crate::ui::chrome;
use crate::ui::hits::MouseAction;
use crate::ui::overlay_hits;
use crate::ui::theme::{
    ACCENT, BG_SELECTED, BORDER_SUBTLE, DIM, MUTED, OK, STATUS_FAIL, TEXT_BRIGHT,
};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

pub(super) const EDIT_FG: Color = Color::Rgb(225, 228, 232);

pub fn content_area(body: Rect) -> Rect {
    Rect {
        x: body.x + 2,
        width: body.width.saturating_sub(4),
        ..body
    }
}

pub fn render(f: &mut Frame, area: Rect, app: &App) {
    let state = &app.settings;
    let chunks = Layout::vertical([
        Constraint::Length(1), // tabs
        Constraint::Length(1), // divider
        Constraint::Min(1),    // content
        Constraint::Length(1), // hints / status
    ])
    .split(area);

    render_tabs(f, chunks[0], app, state);
    f.render_widget(
        Paragraph::new(Line::from(Span::styled(
            "\u{2500}".repeat(chunks[1].width as usize),
            Style::default().fg(BORDER_SUBTLE),
        ))),
        chunks[1],
    );

    let content = Rect {
        x: area.x + 2,
        width: area.width.saturating_sub(4),
        ..chunks[2]
    };

    let overlay_open = state.model_form.is_some()
        || state.dropdown_open
        || state.connector_form.is_some()
        || state.connector_view.is_some();
    if !overlay_open {
        overlay_hits::register_settings_content_hits(app, content);
    }

    match state.tab {
        SettingsTab::Llm => llm::render_llm(f, content, state),
        SettingsTab::Orchestrator => orchestrator::render_orchestrator(f, content, state),
        SettingsTab::Agents => agents::render_agents(f, content, state),
        SettingsTab::Intercept => intercept::render_intercept(f, content, state),
        SettingsTab::Service => service::render_service(f, content, state),
        SettingsTab::About => about::render_about(f, content, state),
    }

    if state.dropdown_open {
        forms::render_model_dropdown(f, area, state);
        crate::ui::overlay_hits::register_settings_dropdown_hits(app, area, state);
    }

    if let Some(ref form) = state.model_form {
        forms::render_model_form(f, area, form);
        crate::ui::overlay_hits::register_settings_model_form_hits(app, area, form);
    }

    if let Some(ref form) = state.connector_form {
        connector_author::render_connector_form(f, area, form);
    }

    if let Some(ref view) = state.connector_view {
        connector_author::render_connector_view(f, area, view);
    }

    if let Some(ref msg) = state.status_message {
        let (icon, style) = if msg.starts_with("Failed") || msg.starts_with("Save failed") {
            (
                chrome::dot(STATUS_FAIL),
                Style::default()
                    .fg(STATUS_FAIL)
                    .add_modifier(Modifier::BOLD),
            )
        } else {
            (chrome::dot(OK), Style::default().fg(MUTED))
        };
        let line = Line::from(vec![
            icon,
            Span::raw(" "),
            Span::styled(msg.as_str(), style),
        ]);
        f.render_widget(Paragraph::new(line), chunks[3]);
    } else if !overlay_open {
        render_settings_hints(f, chunks[3], state);
    }
}

fn render_settings_hints(f: &mut Frame, area: Rect, state: &SettingsState) {
    use crate::keymap::action;
    use crate::ui::hint_row::{self, HintItem};

    let mut items = vec![
        HintItem::new(action::ARROWS, "select"),
        HintItem::new(action::ENTER, "edit"),
        HintItem::new(action::TAB, "switch"),
    ];
    match state.tab {
        SettingsTab::Llm => {
            items.push(HintItem::new(action::DELETE, "delete model"));
        }
        SettingsTab::Orchestrator => {
            items.push(HintItem::new(action::DELETE, "delete playbook"));
        }
        SettingsTab::Agents => {
            items.push(HintItem::new(action::SPACE, "toggle script"));
            items.push(HintItem::new("r", "repair"));
            items.push(HintItem::new("v", "validate"));
            items.push(HintItem::new(action::DELETE, "delete script"));
        }
        _ => {}
    }
    hint_row::render(f, area, &items, None);
}

fn render_tabs(f: &mut Frame, area: Rect, app: &App, state: &SettingsState) {
    let pairs: &[(SettingsTab, &str)] = &[
        (SettingsTab::Llm, "LLM"),
        (SettingsTab::Orchestrator, "Orchestrator"),
        (SettingsTab::Agents, "Agents"),
        (SettingsTab::Intercept, "Intercept"),
        (SettingsTab::Service, "Service"),
        (SettingsTab::About, "About"),
    ];
    let mut x = 0u16;
    for (i, (tab, label)) in pairs.iter().enumerate() {
        let w = chrome::tab_width(label, None);
        app.hits_register(
            Rect::new(area.x.saturating_add(x), area.y, w, 1),
            MouseAction::SettingsTab(*tab),
        );
        x += w;
        if i + 1 < pairs.len() {
            x += chrome::tab_sep_width();
        }
    }

    let mut spans: Vec<Span> = Vec::new();
    for (i, (tab, label)) in pairs.iter().enumerate() {
        if i > 0 {
            spans.push(chrome::tab_sep());
        }
        spans.extend(chrome::tab(label, None, state.tab == *tab));
    }
    spans.push(Span::raw("      "));
    spans.push(Span::styled("tab", Style::default().fg(TEXT_BRIGHT)));
    spans.push(Span::styled(" switch", Style::default().fg(MUTED)));

    f.render_widget(Paragraph::new(Line::from(spans)), area);
}

pub(super) fn setting_row<'a>(
    label: &'a str,
    value: &'a str,
    selected: bool,
    editing: bool,
    edit_buffer: &'a str,
) -> Line<'a> {
    let label_style = if selected {
        Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(MUTED)
    };

    let val_display = if editing && selected {
        edit_buffer
    } else {
        value
    };

    let val_style = if editing && selected {
        Style::default().fg(EDIT_FG)
    } else if selected {
        Style::default().fg(TEXT_BRIGHT)
    } else {
        Style::default().fg(DIM)
    };

    let cursor = if editing && selected { "\u{2588}" } else { "" };
    let prefix = if selected { "\u{276f} " } else { "  " };

    Line::from(vec![
        Span::styled(prefix, label_style),
        Span::styled(format!("{:<28}", label), label_style),
        Span::styled(val_display.to_string(), val_style),
        Span::styled(cursor, Style::default().fg(ACCENT)),
    ])
}

pub(super) fn toggle_row(label: &str, enabled: bool, selected: bool) -> Line<'_> {
    let label_style = if selected {
        Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(MUTED)
    };

    let (indicator_text, indicator_color) = if enabled {
        ("\u{25cf} enabled", OK)
    } else {
        ("\u{25cb} disabled", DIM)
    };

    let prefix = if selected { "\u{276f} " } else { "  " };

    Line::from(vec![
        Span::styled(prefix, label_style),
        Span::styled(format!("{:<28}", label), label_style),
        Span::styled(indicator_text, Style::default().fg(indicator_color)),
    ])
}

pub(super) fn section_header(title: &str) -> Line<'_> {
    Line::from(vec![Span::styled(
        title.to_string(),
        Style::default()
            .fg(TEXT_BRIGHT)
            .add_modifier(Modifier::BOLD),
    )])
}

fn _unused() {
    let _ = (BG_SELECTED, ACCENT);
}
