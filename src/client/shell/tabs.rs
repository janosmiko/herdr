use super::*;

const TAB_SCROLL_BUTTON_WIDTH: u16 = 3;
const MIN_TAB_STRIP_WIDTH: u16 =
    MIN_TAB_WIDTH + NEW_TAB_WIDTH + TAB_SCROLL_BUTTON_WIDTH.saturating_mul(2);

pub(crate) fn render_tab_bar(
    buffer: &mut Buffer,
    area: Rect,
    snapshot: &ClientShellSnapshot,
    config: &ClientShellConfig,
    tab_scroll: &mut usize,
    reveal_focused_tab: &mut bool,
    tab_drag_insert_index: Option<usize>,
    spinner_frame: usize,
    stale: bool,
    hits: &mut ShellHitMap,
) {
    let palette = &config.palette;
    buffer.set_style(area, Style::default().bg(palette.panel_bg));
    let tabs = snapshot
        .tabs
        .iter()
        .filter(|tab| Some(tab.workspace_id.as_str()) == snapshot.focused_workspace_id.as_deref())
        .collect::<Vec<_>>();
    let texts = tabs
        .iter()
        .enumerate()
        .map(|(index, tab)| {
            // A disconnected server's statuses are cached, so they must not look live.
            let icon = (!stale)
                .then(|| tab_icon(tab, config.status_indicators, spinner_frame))
                .flatten();
            let (text, column) = tab_text(tab, index + 1, icon.map(|(glyph, _)| glyph));
            (text, column.zip(icon))
        })
        .collect::<Vec<_>>();
    let desired_widths = texts
        .iter()
        .map(|(text, _)| display_width(text).saturating_add(4).max(MIN_TAB_WIDTH))
        .collect::<Vec<_>>();
    let content = tab_bar_content_area(snapshot, area);
    let mouse_chrome = config.mouse_capture;
    let new_tab_width = if mouse_chrome { NEW_TAB_WIDTH } else { 0 };
    let desired_total = desired_widths
        .iter()
        .copied()
        .fold(0_u16, u16::saturating_add)
        .saturating_add(tabs.len().saturating_sub(1).min(u16::MAX as usize) as u16)
        .saturating_add(new_tab_width);
    let overflow =
        desired_total > content.width && (!mouse_chrome || content.width >= MIN_TAB_STRIP_WIDTH);
    let available = if overflow && mouse_chrome {
        content
            .width
            .saturating_sub(NEW_TAB_WIDTH)
            .saturating_sub(TAB_SCROLL_BUTTON_WIDTH.saturating_mul(2))
    } else {
        content.width.saturating_sub(new_tab_width)
    };
    let max_scroll = max_tab_scroll(&desired_widths, available);
    if !overflow {
        *tab_scroll = 0;
    } else if *reveal_focused_tab {
        if let Some(focused) = tabs.iter().position(|tab| tab.focused) {
            *tab_scroll = centered_tab_scroll(focused, &desired_widths, available).min(max_scroll);
        }
    } else {
        *tab_scroll = (*tab_scroll).min(max_scroll);
    }
    *reveal_focused_tab = false;

    let mut x = content.x;
    let tab_right = if overflow && mouse_chrome {
        hits.tab_scroll_left = Rect::new(
            content.x,
            content.y,
            TAB_SCROLL_BUTTON_WIDTH.min(content.width),
            1,
        );
        put_text(
            buffer,
            hits.tab_scroll_left.x,
            content.y,
            hits.tab_scroll_left.width,
            " < ",
            Style::default()
                .fg(if *tab_scroll > 0 {
                    palette.overlay1
                } else {
                    palette.overlay0
                })
                .bg(palette.surface0),
        );
        x = hits.tab_scroll_left.right();
        content
            .right()
            .saturating_sub(NEW_TAB_WIDTH + TAB_SCROLL_BUTTON_WIDTH)
    } else {
        content.right().saturating_sub(new_tab_width)
    };

    let mut first_visible = None;
    let mut last_visible = None;
    for (index, tab) in tabs.iter().enumerate().skip(*tab_scroll) {
        let (name, icon_cell) = &texts[index];
        let desired = desired_widths[index];
        let remaining = tab_right.saturating_sub(x);
        let width = desired.min(remaining);
        if width == 0 {
            break;
        }
        let rect = Rect::new(x, area.y, width, 1);
        let style = if tab.focused {
            let base = Style::default()
                .fg(palette.accent_foreground())
                .bg(palette.accent);
            if tab.custom_label {
                base.add_modifier(Modifier::BOLD)
            } else {
                base
            }
        } else if tab.custom_label {
            Style::default().fg(palette.overlay1).bg(palette.surface0)
        } else {
            Style::default().fg(palette.overlay0).bg(palette.surface0)
        };
        let padding = width.saturating_sub(display_width(name));
        let left = padding / 2;
        let text = format!(
            "{empty:left$}{name}{empty:right_padding$}",
            empty = "",
            left = left as usize,
            right_padding = padding.saturating_sub(left) as usize,
        );
        put_text(buffer, rect.x, rect.y, rect.width, &text, style);
        if let Some((column, (icon, status))) = icon_cell.filter(|_| !tab.focused) {
            let icon_x = rect.x.saturating_add(left).saturating_add(column as u16);
            if icon_x < rect.right() {
                put_text(
                    buffer,
                    icon_x,
                    rect.y,
                    1,
                    icon,
                    style.fg(status_color(status, palette)),
                );
            }
        }
        hits.tabs.push((rect, tab.tab_id.clone()));
        first_visible.get_or_insert(index);
        last_visible = Some(index);
        x = x.saturating_add(width + 1);
        if width < desired {
            break;
        }
    }

    if overflow && mouse_chrome {
        hits.tab_scroll_right = Rect::new(tab_right, area.y, TAB_SCROLL_BUTTON_WIDTH, 1);
        let can_scroll_right = *tab_scroll < max_scroll;
        put_text(
            buffer,
            hits.tab_scroll_right.x,
            area.y,
            hits.tab_scroll_right.width,
            " > ",
            Style::default()
                .fg(if can_scroll_right {
                    palette.overlay1
                } else {
                    palette.overlay0
                })
                .bg(palette.surface0),
        );
        hits.new_tab = Rect::new(
            hits.tab_scroll_right.right(),
            area.y,
            content
                .right()
                .saturating_sub(hits.tab_scroll_right.right())
                .min(NEW_TAB_WIDTH),
            1,
        );
    } else if mouse_chrome {
        hits.new_tab = Rect::new(
            x.min(content.right()),
            area.y,
            content.right().saturating_sub(x).min(NEW_TAB_WIDTH),
            1,
        );
    }
    if mouse_chrome {
        put_text(
            buffer,
            hits.new_tab.x,
            area.y,
            hits.new_tab.width,
            " + ",
            Style::default().fg(palette.overlay1).bg(palette.panel_bg),
        );
    }

    if first_visible.is_some_and(|index| index > 0) {
        let ellipsis_x = if hits.tab_scroll_left.width > 0 {
            hits.tab_scroll_left.right()
        } else {
            content.x
        };
        put_text(
            buffer,
            ellipsis_x,
            area.y,
            u16::from(ellipsis_x < content.right()),
            "…",
            Style::default().fg(palette.overlay0),
        );
    }
    if last_visible.is_some_and(|index| index + 1 < tabs.len()) {
        let ellipsis_x = if hits.tab_scroll_right.width > 0 {
            hits.tab_scroll_right.x.saturating_sub(1)
        } else {
            content.right().saturating_sub(1)
        };
        put_text(
            buffer,
            ellipsis_x,
            area.y,
            u16::from(ellipsis_x >= content.x && ellipsis_x < content.right()),
            "…",
            Style::default().fg(palette.overlay0),
        );
    }

    if let Some(insert_index) = tab_drag_insert_index {
        if let Some(indicator_x) = tab_drop_indicator_x(hits, &tabs, insert_index) {
            put_text(
                buffer,
                indicator_x.min(content.right().saturating_sub(1)),
                area.y,
                1,
                "│",
                Style::default().fg(palette.accent),
            );
        }
    }
    render_tab_bar_status(buffer, area, snapshot, palette);
}

pub(crate) fn tab_bar_status_width(snapshot: &ClientShellSnapshot) -> u16 {
    let content = snapshot.tab_bar_right.iter().fold(0u16, |width, segment| {
        width.saturating_add(display_width(&segment.text))
    });
    let separators = snapshot.tab_bar_right.len().saturating_sub(1);
    content.saturating_add(
        display_width(&snapshot.tab_bar_right_separator)
            .saturating_mul(separators.min(u16::MAX as usize) as u16),
    )
}

fn tab_bar_status_area(snapshot: &ClientShellSnapshot, area: Rect) -> Option<Rect> {
    let width = tab_bar_status_width(snapshot);
    if width == 0 {
        return None;
    }
    let reserved = width.saturating_add(1);
    (area.width.saturating_sub(reserved) >= MIN_TAB_STRIP_WIDTH)
        .then(|| Rect::new(area.right().saturating_sub(width), area.y, width, 1))
}

fn tab_bar_content_area(snapshot: &ClientShellSnapshot, area: Rect) -> Rect {
    let reserved = tab_bar_status_area(snapshot, area)
        .map(|status| status.width.saturating_add(1))
        .unwrap_or(0);
    Rect {
        width: area.width.saturating_sub(reserved),
        ..area
    }
}

fn render_tab_bar_status(
    buffer: &mut Buffer,
    area: Rect,
    snapshot: &ClientShellSnapshot,
    palette: &Palette,
) {
    let Some(status) = tab_bar_status_area(snapshot, area) else {
        return;
    };
    let separator_width = display_width(&snapshot.tab_bar_right_separator);
    let mut x = status.x;
    for (index, segment) in snapshot.tab_bar_right.iter().enumerate() {
        if index > 0 && separator_width > 0 {
            put_text(
                buffer,
                x,
                area.y,
                separator_width,
                &snapshot.tab_bar_right_separator,
                Style::default().fg(palette.overlay0).bg(palette.panel_bg),
            );
            x = x.saturating_add(separator_width);
        }
        let width = display_width(&segment.text);
        let style = if segment.accent {
            Style::default()
                .fg(palette.accent_foreground())
                .bg(palette.accent)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(palette.overlay1).bg(palette.panel_bg)
        };
        put_text(buffer, x, area.y, width, &segment.text, style);
        x = x.saturating_add(width);
    }
}

fn tab_drop_indicator_x(
    hits: &ShellHitMap,
    tabs: &[&ClientShellTab],
    insert_index: usize,
) -> Option<u16> {
    let visible = hits
        .tabs
        .iter()
        .filter_map(|(rect, tab_id)| {
            tabs.iter()
                .position(|tab| tab.tab_id == *tab_id)
                .map(|index| (index, *rect))
        })
        .collect::<Vec<_>>();
    let (first_index, first_rect) = *visible.first()?;
    let (last_index, last_rect) = *visible.last()?;
    if insert_index == 0 {
        return Some(if first_index == 0 {
            first_rect.x
        } else {
            hits.tab_scroll_left.right()
        });
    }
    if let Some((_, rect)) = visible.iter().find(|(index, _)| *index == insert_index) {
        return Some(rect.x.saturating_sub(1));
    }
    if insert_index >= tabs.len() {
        return Some(if last_index + 1 >= tabs.len() {
            last_rect.right()
        } else {
            hits.tab_scroll_right.x.saturating_sub(1)
        });
    }
    None
}

fn centered_tab_scroll(focused: usize, widths: &[u16], available: u16) -> usize {
    let mut best = focused;
    let mut best_distance = u16::MAX;
    for start in 0..=focused {
        let before = widths
            .iter()
            .copied()
            .enumerate()
            .skip(start)
            .take(focused.saturating_sub(start))
            .fold(0u16, |width, (_, tab)| width.saturating_add(tab + 1));
        if before >= available {
            continue;
        }
        let focused_width = widths[focused].min(available.saturating_sub(before));
        let center = before.saturating_mul(2).saturating_add(focused_width);
        let distance = center.abs_diff(available);
        if distance <= best_distance {
            best_distance = distance;
            best = start;
        }
    }
    best
}

fn max_tab_scroll(widths: &[u16], available: u16) -> usize {
    let Some((&last, preceding)) = widths.split_last() else {
        return 0;
    };
    let mut start = preceding.len();
    let mut used = u32::from(last);
    // Keep the longest fully visible suffix, not merely a sliver of the last tab.
    // An oversized last tab must still be reachable at the start of the strip.
    for width in preceding.iter().rev() {
        let required = used + 1 + u32::from(*width);
        if required > u32::from(available) {
            break;
        }
        used = required;
        start -= 1;
    }
    start
}

pub(crate) const TAB_SPINNER_FRAMES: [&str; 8] = ["⣾", "⣽", "⣻", "⢿", "⡿", "⣟", "⣯", "⣷"];
pub(crate) const TAB_SPINNER_INTERVAL: std::time::Duration = std::time::Duration::from_millis(100);

fn tab_status_icon(
    status: crate::api::schema::AgentStatus,
    style: crate::config::StatusIndicatorStyle,
    spinner_frame: usize,
) -> Option<&'static str> {
    use crate::api::schema::AgentStatus;
    match status {
        AgentStatus::Working => Some(TAB_SPINNER_FRAMES[spinner_frame % TAB_SPINNER_FRAMES.len()]),
        AgentStatus::Blocked | AgentStatus::Done => Some(status_icon(status, style)),
        AgentStatus::Idle | AgentStatus::Unknown => None,
    }
}

/// The Nerd Font terminal glyph.
pub(crate) const TAB_COMMAND_ICON: &str = "\u{f489}";
/// Spinner frames per blink phase of the running command icon.
pub(crate) const TAB_BLINK_FRAMES: usize = 5;

/// Returns the tab's icon and the status that colors it: the agent's first, then the shell command's.
fn tab_icon(
    tab: &ClientShellTab,
    style: crate::config::StatusIndicatorStyle,
    spinner_frame: usize,
) -> Option<(&'static str, crate::api::schema::AgentStatus)> {
    use crate::api::schema::AgentStatus;
    use crate::protocol::ClientShellCommandStatus as Command;
    if let Some(icon) = tab_status_icon(tab.agent_status, style, spinner_frame) {
        return Some((icon, tab.agent_status));
    }
    Some(match tab.command_status? {
        Command::Running if (spinner_frame / TAB_BLINK_FRAMES).is_multiple_of(2) => {
            (TAB_COMMAND_ICON, AgentStatus::Working)
        }
        // A blank keeps the tab width steady while the icon is off.
        Command::Running => (" ", AgentStatus::Working),
        Command::Done => (status_icon(AgentStatus::Done, style), AgentStatus::Done),
        Command::Failed => (
            status_icon(AgentStatus::Blocked, style),
            AgentStatus::Blocked,
        ),
    })
}

/// The powerline soft divider, so it needs a Nerd Font.
pub(crate) const TAB_SEPARATOR: &str = " \u{e0b1} ";

/// Returns the tab's text and the display column of its status icon within that text.
fn tab_text(tab: &ClientShellTab, position: usize, icon: Option<&str>) -> (String, Option<usize>) {
    let mut text = position.to_string();
    let icon = icon.map(|icon| {
        text.push_str(TAB_SEPARATOR);
        let column = display_width(&text) as usize;
        text.push_str(icon);
        column
    });
    // Herdr names an unnamed tab after its position, which the text already starts with.
    if tab.label != position.to_string() {
        text.push_str(TAB_SEPARATOR);
        text.push_str(&tab.label);
    }
    if tab.zoomed {
        text.push_str(" Z");
    }
    (text, icon)
}

fn focused_workspace_has_tab(
    snapshot: &ClientShellSnapshot,
    matches: impl Fn(&ClientShellTab) -> bool,
) -> bool {
    snapshot.tabs.iter().any(|tab| {
        matches(tab) && Some(tab.workspace_id.as_str()) == snapshot.focused_workspace_id.as_deref()
    })
}

impl ClientShellState {
    /// Advances the tab spinner and asks for a repaint only while a visible tab spins or blinks.
    pub(crate) fn tick_tab_spinner(&mut self, now: std::time::Instant) -> bool {
        let frame = (now
            .saturating_duration_since(self.tab_spinner_epoch)
            .as_millis()
            / TAB_SPINNER_INTERVAL.as_millis()) as usize;
        if frame == self.tab_spinner_frame {
            return false;
        }
        let blink_flipped = frame / TAB_BLINK_FRAMES != self.tab_spinner_frame / TAB_BLINK_FRAMES;
        self.tab_spinner_frame = frame;
        !self.active_endpoint_stale()
            && self.snapshot.as_deref().is_some_and(|snapshot| {
                focused_workspace_has_tab(snapshot, |tab| {
                    tab.agent_status == crate::api::schema::AgentStatus::Working
                        || (blink_flipped
                            && tab.command_status
                                == Some(crate::protocol::ClientShellCommandStatus::Running))
                })
            })
    }

    pub(crate) fn active_endpoint_stale(&self) -> bool {
        self.endpoint_status(&self.active_endpoint_id)
            .is_some_and(|status| status != ClientEndpointStatus::Online)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        max_tab_scroll, tab_icon, tab_status_icon, tab_text, TAB_BLINK_FRAMES, TAB_COMMAND_ICON,
        TAB_SEPARATOR, TAB_SPINNER_FRAMES,
    };
    use crate::api::schema::AgentStatus;
    use crate::config::StatusIndicatorStyle;
    use crate::protocol::ClientShellCommandStatus;
    use crate::protocol::ClientShellTab;

    fn tab(label: &str, custom_label: bool, agent_status: AgentStatus) -> ClientShellTab {
        ClientShellTab {
            tab_id: "tab_9".into(),
            workspace_id: "ws_1".into(),
            number: 9,
            label: label.into(),
            custom_label,
            zoomed: false,
            focused: false,
            agent_status,
            command_status: None,
        }
    }

    fn text_of(
        tab: &ClientShellTab,
        position: usize,
        style: StatusIndicatorStyle,
        spinner_frame: usize,
    ) -> (String, Option<usize>) {
        tab_text(
            tab,
            position,
            tab_status_icon(tab.agent_status, style, spinner_frame),
        )
    }

    #[test]
    fn auto_named_tab_shows_only_its_position() {
        let text = text_of(
            &tab("2", false, AgentStatus::Idle),
            2,
            StatusIndicatorStyle::Symbols,
            0,
        );
        assert_eq!(text, ("2".to_owned(), None));
    }

    #[test]
    fn auto_named_tab_with_another_label_keeps_it() {
        let text = text_of(
            &tab("beta", false, AgentStatus::Idle),
            2,
            StatusIndicatorStyle::Symbols,
            0,
        );
        assert_eq!(text, (format!("2{TAB_SEPARATOR}beta"), None));
    }

    #[test]
    fn named_tab_shows_position_then_name() {
        let text = text_of(
            &tab("build", true, AgentStatus::Unknown),
            3,
            StatusIndicatorStyle::Symbols,
            0,
        );
        assert_eq!(text, (format!("3{TAB_SEPARATOR}build"), None));
    }

    #[test]
    fn working_tab_shows_the_spinner_frame_between_position_and_name() {
        let working = tab("build", true, AgentStatus::Working);
        for frame in 0..TAB_SPINNER_FRAMES.len() * 2 {
            let glyph = TAB_SPINNER_FRAMES[frame % TAB_SPINNER_FRAMES.len()];
            assert_eq!(
                text_of(&working, 12, StatusIndicatorStyle::Symbols, frame),
                (
                    format!("12{TAB_SEPARATOR}{glyph}{TAB_SEPARATOR}build"),
                    Some(5)
                ),
            );
        }
    }

    #[test]
    fn finished_and_blocked_tabs_use_the_configured_status_icon() {
        let done = tab("2", false, AgentStatus::Done);
        assert_eq!(
            text_of(&done, 2, StatusIndicatorStyle::Symbols, 0),
            (format!("2{TAB_SEPARATOR}✓"), Some(4)),
        );
        assert_eq!(
            text_of(&done, 2, StatusIndicatorStyle::Dots, 0),
            (format!("2{TAB_SEPARATOR}●"), Some(4)),
        );
        let blocked = tab("x", true, AgentStatus::Blocked);
        assert_eq!(
            text_of(&blocked, 1, StatusIndicatorStyle::Symbols, 0),
            (format!("1{TAB_SEPARATOR}×{TAB_SEPARATOR}x"), Some(4)),
        );
    }

    #[test]
    fn zoomed_tab_keeps_its_marker_last() {
        let mut zoomed = tab("build", true, AgentStatus::Done);
        zoomed.zoomed = true;
        assert_eq!(
            text_of(&zoomed, 1, StatusIndicatorStyle::Symbols, 0),
            (format!("1{TAB_SEPARATOR}✓{TAB_SEPARATOR}build Z"), Some(4)),
        );
    }

    fn command_tab(command: ClientShellCommandStatus) -> ClientShellTab {
        ClientShellTab {
            command_status: Some(command),
            ..tab("build", true, AgentStatus::Unknown)
        }
    }

    #[test]
    fn running_command_blinks_the_terminal_icon() {
        let running = command_tab(ClientShellCommandStatus::Running);
        for frame in 0..TAB_BLINK_FRAMES * 4 {
            let icon = if (frame / TAB_BLINK_FRAMES).is_multiple_of(2) {
                TAB_COMMAND_ICON
            } else {
                " "
            };
            assert_eq!(
                tab_icon(&running, StatusIndicatorStyle::Symbols, frame),
                Some((icon, AgentStatus::Working)),
                "frame {frame}"
            );
        }
    }

    #[test]
    fn finished_commands_show_done_or_failed() {
        assert_eq!(
            tab_icon(
                &command_tab(ClientShellCommandStatus::Done),
                StatusIndicatorStyle::Symbols,
                0
            ),
            Some(("✓", AgentStatus::Done)),
        );
        assert_eq!(
            tab_icon(
                &command_tab(ClientShellCommandStatus::Failed),
                StatusIndicatorStyle::Symbols,
                0
            ),
            Some(("×", AgentStatus::Blocked)),
        );
    }

    #[test]
    fn agent_icon_wins_over_the_command_icon() {
        let finished = ClientShellTab {
            agent_status: AgentStatus::Done,
            ..command_tab(ClientShellCommandStatus::Failed)
        };
        assert_eq!(
            tab_icon(&finished, StatusIndicatorStyle::Symbols, 0),
            Some(("✓", AgentStatus::Done)),
        );
        let idle = ClientShellTab {
            agent_status: AgentStatus::Idle,
            ..command_tab(ClientShellCommandStatus::Running)
        };
        assert_eq!(
            tab_icon(&idle, StatusIndicatorStyle::Symbols, 0),
            Some((TAB_COMMAND_ICON, AgentStatus::Working)),
        );
        assert_eq!(
            tab_icon(
                &tab("x", true, AgentStatus::Idle),
                StatusIndicatorStyle::Symbols,
                0
            ),
            None
        );
    }

    #[test]
    fn trailing_scroll_limit_accounts_for_full_widths_and_separators() {
        for (widths, available, expected) in [
            (&[][..], 0, 0),
            (&[8, 13][..], 0, 1),
            (&[8, 13][..], 1, 1),
            (&[8, 13][..], 12, 1),
            (&[8, 13][..], 21, 1),
            (&[8, 13][..], 22, 0),
            (&[8, 13][..], 30, 0),
            (&[8, u16::MAX][..], u16::MAX, 1),
        ] {
            assert_eq!(
                max_tab_scroll(widths, available),
                expected,
                "widths={widths:?}, available={available}"
            );
        }
    }
}
