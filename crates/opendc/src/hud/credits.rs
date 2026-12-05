//! Credits, from the main menu: who made the game, the music, the fonts and the
//! map, the libraries it is built from, and the licenses of each.

use opendc_ui::{Pass, WidgetId, theme};

use super::{Hud, Screen, text_area, wrapped};

const TEXT: WidgetId = WidgetId("credits.text", 0);

/// The parts of the credits, each with a heading and text.
const SECTIONS: [&str; 6] = ["game", "music", "fonts", "map", "libraries", "licenses"];

impl Hud {
    pub(super) fn credits_window(&self, pass: &mut Pass<'_>) {
        let strings = &self.strings;
        let title = strings.get("ui.window.credits");
        let area = pass.window(Screen::Credits.id(), &title, theme::TITLE_BLUE);
        let mut rows = Vec::new();
        let version = self.version_line();
        wrapped(pass, area, &version, theme::TEXT_SOFT, &mut rows);
        for section in SECTIONS {
            rows.push((String::new(), theme::TEXT));
            let heading = strings.get(&format!("ui.credits.{section}.title"));
            wrapped(pass, area, &heading, theme::HEADING, &mut rows);
            let body = strings.get(&format!("ui.credits.{section}.body"));
            for paragraph in body.split('\n') {
                wrapped(pass, area, paragraph, theme::TEXT, &mut rows);
            }
        }
        text_area(pass, TEXT, area, &rows);
    }
}
