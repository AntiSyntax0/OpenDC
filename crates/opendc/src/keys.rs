//! Every keyboard action of the game, and the keys bound to them. Each action
//! has up to two keys and no key serves two actions. Only plain keys can be
//! bound: Ctrl, Shift and Alt are not part of a binding. (Shift still turns a
//! rack the other way, and Ctrl and 0 is the fixed way out of a bad interface
//! size.)

use std::collections::HashSet;

use winit::keyboard::KeyCode;

/// How many keys one action may have.
pub const SLOTS: usize = 2;

macro_rules! actions {
    ($($variant:ident $name:literal [$($key:ident),*]),* $(,)?) => {
        /// Something the keyboard can do.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum KeyAction {
            $($variant),*
        }

        impl KeyAction {
            pub const ALL: &'static [Self] = &[$(Self::$variant),*];

            /// The name used in the settings file and the text of the window.
            pub fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => $name),*
                }
            }

            /// The keys the game starts with.
            fn defaults(self) -> [Option<KeyCode>; SLOTS] {
                let keys: &[KeyCode] = match self {
                    $(Self::$variant => &[$(KeyCode::$key),*]),*
                };
                std::array::from_fn(|i| keys.get(i).copied())
            }
        }
    };
}

actions! {
    PanLeft "pan_left" [KeyA, ArrowLeft],
    PanRight "pan_right" [KeyD, ArrowRight],
    PanUp "pan_up" [KeyW, ArrowUp],
    PanDown "pan_down" [KeyS, ArrowDown],
    RotateLeft "rotate_left" [KeyQ],
    RotateRight "rotate_right" [KeyE],
    ZoomIn "zoom_in" [Equal, NumpadAdd],
    ZoomOut "zoom_out" [Minus, NumpadSubtract],
    Home "home" [Home],
    Pause "pause" [Space],
    SpeedNormal "speed_normal" [Digit1, Numpad1],
    SpeedFast "speed_fast" [Digit2, Numpad2],
    SpeedFastest "speed_fastest" [Digit3, Numpad3],
    Planning "planning" [KeyZ],
    Build "build" [KeyG],
    Utilities "utilities" [KeyU],
    Servers "servers" [KeyV],
    Racks "racks" [KeyK],
    Inventory "inventory" [KeyJ],
    Power "power" [KeyP],
    Business "business" [KeyT],
    Monitor "monitor" [KeyI],
    Problems "problems" [KeyY],
    Cooling "cooling" [F3],
    HeatMap "heat_map" [F2],
    Catalog "catalog" [KeyB],
    Mods "mods" [KeyM],
    Settings "settings" [KeyO],
    Saves "saves" [KeyL],
    Music "music" [KeyF],
    Tutorial "tutorial" [KeyH],
    QuickSave "quick_save" [F5],
    QuickLoad "quick_load" [F9],
    Remove "remove" [KeyX],
    TurnRack "turn_rack" [KeyR],
    Walls "walls" [KeyC],
    DayNight "day_night" [KeyN],
    Undo "undo" [F6],
    Redo "redo" [F8],
    PhotoMode "photo_mode" [F10],
    Trays "trays" [F7],
    Back "back" [Escape],
}

macro_rules! key_names {
    ($($key:ident),* $(,)?) => {
        /// The keys that can be bound, by the names used in the settings file.
        const NAMED: &[(KeyCode, &str)] = &[$((KeyCode::$key, stringify!($key))),*];
    };
}

key_names! {
    KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM,
    KeyN, KeyO, KeyP, KeyQ, KeyR, KeyS, KeyT, KeyU, KeyV, KeyW, KeyX, KeyY, KeyZ,
    Digit0, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9,
    Numpad0, Numpad1, Numpad2, Numpad3, Numpad4, Numpad5, Numpad6, Numpad7, Numpad8,
    Numpad9, NumpadAdd, NumpadSubtract, NumpadMultiply, NumpadDivide, NumpadDecimal,
    F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12,
    ArrowLeft, ArrowRight, ArrowUp, ArrowDown,
    Space, Tab, Enter, Backspace, Escape, Delete, Insert, Home, End, PageUp, PageDown,
    Backquote, Backslash, BracketLeft, BracketRight, Comma, Equal, Minus, Period,
    Quote, Semicolon, Slash, IntlBackslash,
}

/// Whether a key may be bound.
pub fn bindable(code: KeyCode) -> bool {
    NAMED.iter().any(|(c, _)| *c == code)
}

fn key_id(code: KeyCode) -> Option<&'static str> {
    NAMED.iter().find(|(c, _)| *c == code).map(|(_, n)| *n)
}

/// How a key is shown to the player.
pub fn label(code: KeyCode) -> String {
    let id = key_id(code).unwrap_or("?");
    let single = |prefix: &str| id.strip_prefix(prefix).filter(|rest| rest.len() == 1);
    if let Some(rest) = single("Key").or_else(|| single("Digit")) {
        return rest.to_owned();
    }
    if let Some(rest) = id.strip_prefix("Numpad") {
        let rest = rest.replace("Subtract", "-").replace("Add", "+");
        return format!(
            "Num {}",
            rest.replace("Multiply", "*").replace("Divide", "/")
        );
    }
    match id {
        "Equal" => "=",
        "Minus" => "-",
        "Comma" => ",",
        "Period" => ".",
        "Slash" => "/",
        "Backslash" | "IntlBackslash" => "\\",
        "Backquote" => "`",
        "BracketLeft" => "[",
        "BracketRight" => "]",
        "Quote" => "'",
        "Semicolon" => ";",
        other => other.strip_prefix("Arrow").unwrap_or(other),
    }
    .to_owned()
}

/// Why a key was not given to an action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Another action has the key.
    Taken(KeyAction),
    /// The key cannot be bound.
    Unbindable,
}

/// The keys of every action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keys {
    slots: Vec<[Option<KeyCode>; SLOTS]>,
}

impl Default for Keys {
    fn default() -> Self {
        Self {
            slots: KeyAction::ALL.iter().map(|a| a.defaults()).collect(),
        }
    }
}

impl Keys {
    pub fn get(&self, action: KeyAction) -> [Option<KeyCode>; SLOTS] {
        self.slots[action as usize]
    }

    /// The action a key does.
    pub fn action_for(&self, code: KeyCode) -> Option<KeyAction> {
        KeyAction::ALL
            .iter()
            .copied()
            .find(|a| self.get(*a).contains(&Some(code)))
    }

    /// Gives a key to one of an action's slots. A key another action has is
    /// refused, naming that action.
    pub fn bind(&mut self, action: KeyAction, slot: usize, code: KeyCode) -> Result<(), Refused> {
        if !bindable(code) {
            return Err(Refused::Unbindable);
        }
        if let Some(other) = self.action_for(code)
            && other != action
        {
            return Err(Refused::Taken(other));
        }
        let slots = &mut self.slots[action as usize];
        for key in slots.iter_mut().filter(|k| **k == Some(code)) {
            *key = None;
        }
        slots[slot.min(SLOTS - 1)] = Some(code);
        Ok(())
    }

    pub fn clear(&mut self, action: KeyAction, slot: usize) {
        self.slots[action as usize][slot.min(SLOTS - 1)] = None;
    }

    /// Puts an action's keys back, unless that would take a key another
    /// action has now. Returns the action in the way.
    pub fn reset(&mut self, action: KeyAction) -> Result<(), KeyAction> {
        let usual = action.defaults();
        for code in usual.into_iter().flatten() {
            if let Some(other) = self.action_for(code).filter(|o| *o != action) {
                return Err(other);
            }
        }
        self.slots[action as usize] = usual;
        Ok(())
    }

    pub fn reset_all(&mut self) {
        *self = Self::default();
    }

    pub fn is_default(&self, action: KeyAction) -> bool {
        self.get(action) == action.defaults()
    }

    /// Whether any key of the action is down.
    pub fn held(&self, action: KeyAction, down: &HashSet<KeyCode>) -> bool {
        self.get(action).iter().flatten().any(|k| down.contains(k))
    }

    /// The first key of an action, as shown, or a dash.
    pub fn label(&self, action: KeyAction) -> String {
        self.get(action)
            .iter()
            .flatten()
            .next()
            .map_or_else(|| "-".to_owned(), |k| label(*k))
    }

    /// Text with the usual key of an action in brackets, such as "(G)", shown
    /// with the key the action has now.
    pub fn relabel(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(start) = rest.find('(') {
            out.push_str(&rest[..=start]);
            rest = &rest[start + 1..];
            let Some(end) = rest.find(')') else { break };
            let inner = &rest[..end];
            let action = KeyAction::ALL
                .iter()
                .find(|a| a.defaults()[0].is_some_and(|k| label(k) == inner));
            match action {
                Some(a) => out.push_str(&self.label(*a)),
                None => out.push_str(inner),
            }
            rest = &rest[end..];
        }
        out.push_str(rest);
        out
    }

    /// Reads the `[keys]` table of the settings file. What is not there stays
    /// as usual, and a key that two actions claim goes to the first that is
    /// named in the file.
    pub fn read(table: &toml::Table) -> Self {
        let mut slots = Self::default().slots;
        for action in KeyAction::ALL {
            let Some(list) = table.get(action.name()).and_then(toml::Value::as_array) else {
                continue;
            };
            let codes = list
                .iter()
                .filter_map(toml::Value::as_str)
                .filter_map(|n| NAMED.iter().find(|(_, id)| *id == n).map(|(c, _)| *c));
            let mut found = [None; SLOTS];
            for (slot, code) in found.iter_mut().zip(codes) {
                *slot = Some(code);
            }
            slots[*action as usize] = found;
        }
        let mut used = HashSet::new();
        for named in [true, false] {
            for action in KeyAction::ALL {
                if table.contains_key(action.name()) != named {
                    continue;
                }
                for key in &mut slots[*action as usize] {
                    if let Some(code) = *key
                        && !used.insert(code)
                    {
                        *key = None;
                    }
                }
            }
        }
        Self { slots }
    }

    /// The actions whose keys are not the usual ones, for the settings file.
    pub fn write(&self) -> toml::Table {
        let mut table = toml::Table::new();
        for action in KeyAction::ALL {
            if self.is_default(*action) {
                continue;
            }
            let names = self
                .get(*action)
                .iter()
                .flatten()
                .filter_map(|k| key_id(*k))
                .map(|n| n.into())
                .collect();
            table.insert(action.name().into(), toml::Value::Array(names));
        }
        table
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_usual_keys_do_not_clash() {
        let keys = Keys::default();
        let mut seen = HashSet::new();
        for action in KeyAction::ALL {
            for code in keys.get(*action).into_iter().flatten() {
                assert!(bindable(code), "{action:?}");
                assert!(seen.insert(code), "{code:?} is used twice");
            }
        }
        let names: HashSet<_> = KeyAction::ALL.iter().map(|a| a.name()).collect();
        assert_eq!(names.len(), KeyAction::ALL.len());
        assert_eq!(keys.action_for(KeyCode::KeyG), Some(KeyAction::Build));
        assert_eq!(
            keys.action_for(KeyCode::Numpad3),
            Some(KeyAction::SpeedFastest)
        );
    }

    #[test]
    fn a_key_in_use_is_refused_with_the_action_that_has_it() {
        let mut keys = Keys::default();
        let refused = keys.bind(KeyAction::Build, 0, KeyCode::KeyU);
        assert_eq!(refused, Err(Refused::Taken(KeyAction::Utilities)));
        assert_eq!(keys, Keys::default());
        let refused = keys.bind(KeyAction::Build, 1, KeyCode::KeyF);
        assert_eq!(refused, Err(Refused::Taken(KeyAction::Music)));
        keys.bind(KeyAction::Build, 1, KeyCode::F11).unwrap();
        let both = [Some(KeyCode::KeyG), Some(KeyCode::F11)];
        assert_eq!(keys.get(KeyAction::Build), both);
        // The same key moved to the other slot of the same action.
        keys.bind(KeyAction::Build, 0, KeyCode::F11).unwrap();
        assert_eq!(keys.get(KeyAction::Build), [Some(KeyCode::F11), None]);
        let shift = keys.bind(KeyAction::Build, 0, KeyCode::ShiftLeft);
        assert_eq!(shift, Err(Refused::Unbindable));
    }

    #[test]
    fn speed_keys_can_be_changed_and_reset() {
        let mut keys = Keys::default();
        keys.bind(KeyAction::SpeedFast, 0, KeyCode::F11).unwrap();
        assert_eq!(keys.action_for(KeyCode::F11), Some(KeyAction::SpeedFast));
        assert_eq!(keys.action_for(KeyCode::Digit2), None);
        // Digit2 is free, so taking it for another action blocks the reset.
        keys.bind(KeyAction::Build, 1, KeyCode::Digit2).unwrap();
        assert_eq!(keys.reset(KeyAction::SpeedFast), Err(KeyAction::Build));
        keys.reset(KeyAction::Build).unwrap();
        keys.reset(KeyAction::SpeedFast).unwrap();
        assert_eq!(keys, Keys::default());
    }

    #[test]
    fn keys_come_back_from_the_file() {
        let mut keys = Keys::default();
        keys.bind(KeyAction::PanLeft, 0, KeyCode::KeyJ).unwrap_err();
        keys.bind(KeyAction::Inventory, 0, KeyCode::F12).unwrap();
        keys.bind(KeyAction::PanLeft, 0, KeyCode::KeyJ).unwrap();
        keys.clear(KeyAction::PanLeft, 1);
        assert_eq!(Keys::read(&keys.write()), keys);
        assert!(Keys::default().write().is_empty());
    }

    #[test]
    fn a_file_with_clashes_or_nonsense_is_repaired() {
        let text = "build = [\"KeyU\", \"Nonsense\", \"F11\"]\nutilities = [\"KeyU\"]\n\
                    from_the_future = 1\n";
        let keys = Keys::read(&text.parse().unwrap());
        let build = [Some(KeyCode::KeyU), Some(KeyCode::F11)];
        assert_eq!(keys.get(KeyAction::Build), build);
        assert_eq!(keys.get(KeyAction::Utilities), [None, None]);
        // No key is used twice, whatever the file said.
        let mut seen = HashSet::new();
        for action in KeyAction::ALL {
            for code in keys.get(*action).into_iter().flatten() {
                assert!(seen.insert(code));
            }
        }
    }

    #[test]
    fn help_text_shows_the_current_key() {
        let mut keys = Keys::default();
        let text = "Build (G) and (F3), (1)";
        assert_eq!(keys.relabel(text), text);
        keys.bind(KeyAction::Build, 0, KeyCode::F11).unwrap();
        keys.bind(KeyAction::Cooling, 0, KeyCode::F12).unwrap();
        assert_eq!(
            keys.relabel("Build (G) and (F3) (x"),
            "Build (F11) and (F12) (x"
        );
    }
}
