//! The command palette: type a few letters, and open the window they name.

use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::servers::{row_colors, tall_row};
use super::{Action, Hud, Screen};

const FIELD: WidgetId = WidgetId("palette.field", 0);
const LIST: WidgetId = WidgetId("palette.list", 0);

/// The windows that can be opened from nothing but their name.
const GOTO: [Screen; 33] = [
    Screen::Build,
    Screen::Utilities,
    Screen::Servers,
    Screen::Rack,
    Screen::Inventory,
    Screen::Power,
    Screen::Catalog,
    Screen::Mods,
    Screen::Settings,
    Screen::Business,
    Screen::Monitor,
    Screen::Saves,
    Screen::Tutorial,
    Screen::Problems,
    Screen::Arrays,
    Screen::Drives,
    Screen::Cabling,
    Screen::Plans,
    Screen::Blueprints,
    Screen::Cooling,
    Screen::NetBuild,
    Screen::Notes,
    Screen::Map,
    Screen::Company,
    Screen::Log,
    Screen::Rules,
    Screen::Maintenance,
    Screen::Staff,
    Screen::Finance,
    Screen::Research,
    Screen::Glossary,
    Screen::Credits,
    Screen::Feedback,
];

#[derive(Debug, Default)]
pub struct PaletteState {
    /// The keyboard was given to the box since the window opened.
    pub active: bool,
    text: String,
    /// The box had the keyboard in the last frame.
    typing: bool,
}

/// The windows whose names have the typed letters in order, best first.
fn matches(names: &[(Screen, String)], typed: &str) -> Vec<Screen> {
    let typed = typed.trim().to_lowercase();
    let mut found: Vec<(usize, usize, Screen)> = Vec::new();
    for (i, (screen, name)) in names.iter().enumerate() {
        let name = name.to_lowercase();
        let rank = if typed.is_empty() || name.starts_with(&typed) {
            0
        } else if name.contains(&typed) {
            1
        } else if is_subsequence(&typed, &name) {
            2
        } else {
            continue;
        };
        found.push((rank, i, *screen));
    }
    found.sort_by_key(|&(rank, i, _)| (rank, i));
    found.into_iter().map(|(_, _, s)| s).collect()
}

fn is_subsequence(small: &str, big: &str) -> bool {
    let mut big = big.chars();
    small.chars().all(|c| big.any(|b| b == c))
}

impl Hud {
    pub(super) fn palette_window(&mut self, pass: &mut Pass<'_>, actions: &mut Vec<Action>) {
        let strings = &self.strings;
        let title = strings.get("ui.window.palette");
        let area = pass.window(Screen::Palette.id(), &title, theme::TITLE_BLUE);
        let state = &mut self.palette;
        if !state.active {
            state.active = true;
            state.text.clear();
            pass.take_keyboard(FIELD);
        }
        let entered = pass.entered() && state.typing;
        let field = Rect::new(area.x, area.y, area.w, 16);
        let help = strings.get("ui.palette.help");
        state.typing = pass.text_field(FIELD, field, &mut state.text, 30, &help);
        let names: Vec<(Screen, String)> = GOTO
            .iter()
            .map(|&s| (s, strings.get(&format!("ui.window.{}", s.name()))))
            .collect();
        let found = matches(&names, &state.text);
        let list = Rect::new(area.x, area.y + 20, area.w, area.h - 20);
        let mut chosen = if entered {
            found.first().copied()
        } else {
            None
        };
        if found.is_empty() {
            pass.text(
                list.x + 4,
                list.y + 4,
                &strings.get("ui.palette.none"),
                theme::TEXT_SOFT,
            );
        } else {
            let clicked = pass.list(LIST, list, 14, found.len(), None, |pass, i, row, _| {
                let name = strings.get(&format!("ui.window.{}", found[i].name()));
                tall_row(
                    pass,
                    row,
                    row_colors(i == 0 && !state.text.is_empty()),
                    [&name, ""],
                    "",
                );
            });
            if let Some(i) = clicked {
                chosen = Some(found[i]);
            }
        }
        if let Some(screen) = chosen {
            actions.push(Action::Open(screen));
            actions.push(Action::Close(Screen::Palette));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_best_names_come_first() {
        let names = vec![
            (Screen::Build, "Build".to_owned()),
            (Screen::Business, "Business".to_owned()),
            (Screen::Cabling, "Cable all".to_owned()),
            (Screen::Notes, "Notes".to_owned()),
        ];
        assert_eq!(matches(&names, "bu"), [Screen::Build, Screen::Business]);
        assert_eq!(matches(&names, "ote"), [Screen::Notes]);
        assert_eq!(matches(&names, "cal"), [Screen::Cabling]);
        assert!(matches(&names, "zzz").is_empty());
        assert_eq!(matches(&names, "").len(), 4);
    }
}
