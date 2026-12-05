//! The Keybinds window: every keyboard action, and the two keys it has.

use opendc_ui::{Pass, Rect, WidgetId, theme};
use winit::keyboard::KeyCode;

use super::{Action, Hud, Info};
use crate::keys::{self, Binding, KeyAction, Keys, Refused, SLOTS};

const LIST: WidgetId = WidgetId("keys.list", 0);
const ROW: i32 = 16;
const BUTTON: i32 = 15;
const SLOT_WIDTH: i32 = 66;
const RESET_WIDTH: i32 = 50;

#[derive(Debug, Default)]
pub struct KeybindsState {
    /// The action and slot that wait for a key.
    waiting: Option<(KeyAction, usize)>,
    /// What was last refused.
    message: Option<String>,
    /// The keys in use, for text that names them.
    pub keys: Keys,
}

impl Hud {
    /// Whether the Keybinds window waits for a key.
    pub fn keys_waiting(&self) -> bool {
        self.keybinds.waiting.is_some()
    }

    pub fn keys_cancel(&mut self) {
        self.keybinds.waiting = None;
    }

    fn action_name(&self, action: KeyAction) -> String {
        self.strings
            .get(&format!("ui.keys.action.{}", action.name()))
    }

    /// A key pressed while waiting for one. Returns the new keys, if the key
    /// was taken. Escape gives up, and Delete empties the slot. The key comes
    /// with the modifiers held, such as Ctrl.
    pub fn keys_pressed(&mut self, keys: &Keys, binding: Binding) -> Option<Keys> {
        let (action, slot) = self.keybinds.waiting?;
        let mut new = keys.clone();
        self.keybinds.message = None;
        match binding.code {
            KeyCode::Escape => {
                self.keybinds.waiting = None;
                return None;
            }
            KeyCode::Delete => new.clear(action, slot),
            _ => match new.bind(action, slot, binding) {
                Ok(()) => {}
                Err(Refused::Taken(other)) => {
                    let name = self.action_name(other);
                    self.keybinds.message = Some(self.strings.with("ui.keys.taken", &name));
                    return None;
                }
                Err(Refused::Unbindable) => {
                    self.keybinds.message = Some(self.strings.get("ui.keys.unbindable"));
                    return None;
                }
            },
        }
        self.keybinds.waiting = None;
        Some(new)
    }

    pub(super) fn keybinds_tab(
        &mut self,
        pass: &mut Pass<'_>,
        area: Rect,
        info: &Info,
        actions: &mut Vec<Action>,
    ) {
        let help = self.strings.get("ui.keys.help");
        let mut y = area.y;
        pass.text(area.x + 2, y, &help, theme::TEXT_SOFT);
        y += 12;
        // The columns: what the key does, and its two keys.
        let reset_x = area.right() - 9 - RESET_WIDTH;
        let headers = ["ui.keys.name", "ui.keys.primary", "ui.keys.secondary"];
        for (i, key) in headers.into_iter().enumerate() {
            let text = self.strings.get(key);
            let x = match i {
                0 => area.x + 2,
                _ => {
                    let at = reset_x - (SLOTS + 1 - i) as i32 * SLOT_WIDTH;
                    at + (SLOT_WIDTH - 2 - pass.font().width(&text)) / 2
                }
            };
            pass.text(x, y, &text, theme::HEADING);
        }
        y += 11;
        let foot = area.bottom() - BUTTON - 4;
        let list = Rect::new(area.x, y, area.w, foot - y);
        // Escape always goes back, so it is not on the list.
        let all: Vec<KeyAction> = KeyAction::ALL
            .iter()
            .copied()
            .filter(|a| *a != KeyAction::Back)
            .collect();
        let mut clicked = None;
        let mut reset = None;
        let waiting = self.keybinds.waiting;
        let strings = &self.strings;
        pass.list(LIST, list, ROW, all.len(), None, |pass, i, row, _| {
            let action = all[i];
            let name = strings.get(&format!("ui.keys.action.{}", action.name()));
            let right = row.right() - 9;
            let reset_at = Rect::new(right - RESET_WIDTH, row.y, RESET_WIDTH, BUTTON);
            let room = reset_at.x - SLOTS as i32 * SLOT_WIDTH - row.x - 6;
            let name = pass.font().fit(&name, room);
            pass.text(row.x + 2, row.y + 3, &name, theme::TEXT);
            for slot in 0..SLOTS {
                let x = reset_at.x - (SLOTS - slot) as i32 * SLOT_WIDTH;
                let rect = Rect::new(x, row.y, SLOT_WIDTH - 2, BUTTON);
                let on = waiting == Some((action, slot));
                let text = if on {
                    "...".to_owned()
                } else {
                    info.keys
                        .get(action)
                        .get(slot)
                        .copied()
                        .flatten()
                        .map_or_else(|| "-".to_owned(), keys::label)
                };
                let text = pass.font().fit(&text, SLOT_WIDTH - 6);
                let id = WidgetId("keys.slot", (i * SLOTS + slot) as u32);
                if pass.button(id, rect, &text, on, "") {
                    clicked = Some((action, slot));
                }
            }
            if !info.keys.is_default(action) {
                let text = strings.get("ui.keys.reset");
                let tip = strings.get("ui.keys.reset.help");
                let id = WidgetId("keys.reset", i as u32);
                if pass.button(id, reset_at, &text, false, &tip) {
                    reset = Some(action);
                }
            }
        });
        if let Some(pick) = clicked {
            self.keybinds.message = None;
            self.keybinds.waiting = (self.keybinds.waiting != Some(pick)).then_some(pick);
        }
        if let Some(action) = reset {
            let mut new = info.keys.clone();
            self.keybinds.waiting = None;
            self.keybinds.message = match new.reset(action) {
                Ok(()) => {
                    actions.push(Action::SetKeys(new));
                    None
                }
                Err(other) => {
                    let name = self.action_name(other);
                    Some(self.strings.with("ui.keys.taken", &name))
                }
            };
        }
        if let Some(message) = &self.keybinds.message {
            let line = pass.font().fit(message, area.w - 4);
            pass.text(area.x + 2, foot + 1, &line, theme::WARNING);
        }
        let all_rect = Rect::new(area.x, area.bottom() - BUTTON, 110, BUTTON);
        let text = self.strings.get("ui.keys.reset_all");
        let id = WidgetId("keys.reset_all", 0);
        if pass.button(id, all_rect, &text, false, "") && info.keys != Keys::default() {
            self.keybinds.waiting = None;
            self.keybinds.message = None;
            actions.push(Action::SetKeys(Keys::default()));
        }
    }
}
