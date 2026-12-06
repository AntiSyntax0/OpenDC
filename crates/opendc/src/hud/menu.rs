//! The main menu, which the game opens to, and the pause menu that Escape
//! opens over the game. Both are a column of buttons at the left.

use opendc_ui::{Pass, Rect, WidgetId};

use super::servers::action_button;
use super::{Action, Hud, Info};

/// Which menu is up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Menu {
    /// The way in to the game, over a picture.
    Main,
    /// Over the game, which is blurred.
    Pause,
}

/// What a button of a menu asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuChoice {
    Resume,
    Save,
    Load,
    ToMain,
    ToDesktop,
    Continue,
    New,
    LoadGame,
    Settings,
    Mods,
    Credits,
    Feedback,
}

const BUTTON_WIDTH: i32 = 168;
const BUTTON_HEIGHT: i32 = 22;
const GAP: i32 = 6;
const PAD: i32 = 12;

impl MenuChoice {
    fn key(self) -> &'static str {
        match self {
            Self::Resume => "resume",
            Self::Save => "save",
            Self::Load => "load",
            Self::ToMain => "to_main",
            Self::ToDesktop => "to_desktop",
            Self::Continue => "continue",
            Self::New => "new",
            Self::LoadGame => "load_game",
            Self::Settings => "settings",
            Self::Mods => "mods",
            Self::Credits => "credits",
            Self::Feedback => "feedback",
        }
    }
}

impl Hud {
    /// The buttons of the menu, left of the middle of the screen. The menu
    /// also takes the pointer from everything under it.
    pub(super) fn menu_buttons(
        &self,
        pass: &mut Pass<'_>,
        menu: Menu,
        info: &Info,
        actions: &mut Vec<Action>,
    ) {
        use MenuChoice::*;
        let choices: &[MenuChoice] = match menu {
            Menu::Main => &[
                Continue, New, LoadGame, Settings, Mods, Feedback, Credits, ToDesktop,
            ],
            Menu::Pause => &[Resume, Save, Load, Mods, Feedback, ToMain, ToDesktop],
        };
        let (width, height) = pass.screen();
        pass.panel(0, Rect::new(0, 0, width, height));
        let count = choices.len() as i32;
        let total = count * BUTTON_HEIGHT + (count - 1) * GAP;
        let x = (width * 8 / 100).max(24);
        let y = (height - total) / 2;
        // Dark behind the buttons, so that they read over any picture.
        let shade = Rect::new(x - PAD, y - PAD, BUTTON_WIDTH + 2 * PAD, total + 2 * PAD);
        pass.fill(shade.inset(-1), [0, 0, 0, 90]);
        pass.fill(shade, [0, 0, 0, 120]);
        for (i, &choice) in choices.iter().enumerate() {
            let rect = Rect::new(
                x,
                y + i as i32 * (BUTTON_HEIGHT + GAP),
                BUTTON_WIDTH,
                BUTTON_HEIGHT,
            );
            pass.panel(1 + i as u32, rect);
            let label = self.strings.get(&format!("ui.menu.{}", choice.key()));
            let enabled = choice != Continue || info.can_continue;
            let tip = if enabled {
                String::new()
            } else {
                self.strings.get("ui.menu.continue.none")
            };
            let id = WidgetId("menu", i as u32);
            if action_button(pass, id, rect, &label, enabled, &tip) {
                actions.push(Action::Menu(choice));
            }
        }
        // The version, in a corner of the main menu.
        if menu == Menu::Main {
            let version = self.version_line();
            let w = pass.font().width(&version);
            let at = (width - w - 6, height - 14);
            pass.fill(Rect::new(at.0 - 3, at.1 - 3, w + 6, 14), [0, 0, 0, 120]);
            pass.text(at.0, at.1, &version, opendc_ui::theme::TEXT_LIGHT);
        }
    }
}
