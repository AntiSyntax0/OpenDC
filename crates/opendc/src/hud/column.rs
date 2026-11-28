//! A panel filled from the top down with text and buttons.

use opendc_render::Rgba;
use opendc_sim::MAX_NAME_CHARS;
use opendc_ui::{Font, Pass, Rect, WidgetId, theme};

use super::servers::action_button;

const BUTTON: i32 = 16;

const FIELD: i32 = 16;

pub struct Column {
    pub area: Rect,
    /// Where the next thing goes.
    pub y: i32,
}

impl Column {
    pub fn new(area: Rect) -> Self {
        Self { area, y: area.y }
    }

    /// The height that is left.
    pub fn room(&self) -> i32 {
        (self.area.bottom() - self.y).max(0)
    }

    /// Wrapped text, leaving out what would not fit.
    pub fn text(&mut self, pass: &mut Pass<'_>, text: &str, color: Rgba) {
        for line in pass.font().wrap(text, self.area.w - 4) {
            if self.room() < Font::LINE {
                return;
            }
            pass.text(self.area.x + 2, self.y + 1, &line, color);
            self.y += Font::LINE;
        }
    }

    /// A box to type a name into. Returns whether it has the keyboard.
    pub fn field(
        &mut self,
        pass: &mut Pass<'_>,
        id: WidgetId,
        text: &mut String,
        tooltip: &str,
    ) -> bool {
        if self.room() < FIELD {
            return false;
        }
        let rect = Rect::new(self.area.x, self.y, self.area.w, FIELD - 2);
        self.y += FIELD;
        pass.text_field(id, rect, text, MAX_NAME_CHARS, tooltip)
    }

    pub fn gap(&mut self) {
        self.y += 4;
    }

    /// A button across the column. Returns whether it was clicked while in
    /// use.
    pub fn button(
        &mut self,
        pass: &mut Pass<'_>,
        id: WidgetId,
        label: &str,
        enabled: bool,
        tooltip: &str,
    ) -> bool {
        if self.room() < BUTTON {
            return false;
        }
        let rect = Rect::new(self.area.x, self.y, self.area.w, BUTTON);
        self.y += BUTTON + 2;
        action_button(pass, id, rect, label, enabled, tooltip)
    }

    /// A button that can be pressed in.
    pub fn toggle(&mut self, pass: &mut Pass<'_>, id: WidgetId, label: &str, on: bool) -> bool {
        if self.room() < BUTTON {
            return false;
        }
        let rect = Rect::new(self.area.x, self.y, self.area.w, BUTTON);
        self.y += BUTTON + 2;
        let clicked = pass.button(id, rect, label, on, "");
        if on {
            // A mark that reads better than the pressed frame alone.
            pass.fill(Rect::new(rect.x + 5, rect.y + 6, 4, 4), theme::MONEY);
        }
        clicked
    }

    /// What is left of the column, apart from `below` pixels.
    pub fn rest(&self, below: i32) -> Rect {
        Rect::new(
            self.area.x,
            self.y,
            self.area.w,
            (self.room() - below).max(0),
        )
    }
}
