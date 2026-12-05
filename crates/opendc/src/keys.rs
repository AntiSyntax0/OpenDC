//! Every keyboard action of the game, and the keys bound to them. Each action
//! has up to two keys and no key serves two actions. A key can be bound with
//! Ctrl, Shift or Alt held (Cmd counts as Ctrl on a Mac). A key with Shift held
//! that has nothing of its own does what the key alone does, so Shift still
//! turns a rack the other way; Ctrl and Alt never fall back like that. Ctrl and
//! 0 is kept as the fixed way out of a bad interface size.

use std::collections::HashSet;

use winit::keyboard::KeyCode;

/// How many keys one action may have.
pub const SLOTS: usize = 2;

/// The modifier keys held with a key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Mods(u8);

impl Mods {
    pub const NONE: Self = Self(0);
    pub const CTRL: Self = Self(1);
    pub const SHIFT: Self = Self(2);
    pub const ALT: Self = Self(4);
    /// In the order they are written.
    const NAMES: [(Self, &'static str); 3] = [
        (Self::CTRL, "Ctrl"),
        (Self::SHIFT, "Shift"),
        (Self::ALT, "Alt"),
    ];

    pub fn new(ctrl: bool, shift: bool, alt: bool) -> Self {
        Self(u8::from(ctrl) | (u8::from(shift) << 1) | (u8::from(alt) << 2))
    }

    pub const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub fn has(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The modifiers as written before a key, such as "Ctrl+Shift+".
    fn prefix(self) -> String {
        let mut out = String::new();
        for (mods, name) in Self::NAMES {
            if self.has(mods) {
                out.push_str(name);
                out.push('+');
            }
        }
        out
    }
}

/// A key, with the modifiers that must be held with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Binding {
    pub code: KeyCode,
    pub mods: Mods,
}

impl Binding {
    pub const fn new(code: KeyCode, mods: Mods) -> Self {
        Self { code, mods }
    }
}

impl From<KeyCode> for Binding {
    fn from(code: KeyCode) -> Self {
        Self::new(code, Mods::NONE)
    }
}

macro_rules! actions {
    ($($variant:ident $name:literal [$($key:ident $(+ $m:ident)*),*]),* $(,)?) => {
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
            fn defaults(self) -> [Option<Binding>; SLOTS] {
                let keys: &[Binding] = match self {
                    $(Self::$variant => &[$(
                        Binding::new(KeyCode::$key, Mods::NONE$(.with(Mods::$m))*)
                    ),*]),*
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
    Mods "mods" [],
    Settings "settings" [KeyO],
    Saves "saves" [KeyL],
    Tutorial "tutorial" [F1],
    QuickSave "quick_save" [F5],
    QuickLoad "quick_load" [F9],
    Remove "remove" [KeyX],
    TurnRack "turn_rack" [KeyR],
    Walls "walls" [KeyC],
    DayNight "day_night" [KeyN],
    Undo "undo" [KeyZ + CTRL, F6],
    Redo "redo" [KeyY + CTRL, F8],
    PhotoMode "photo_mode" [F10],
    Trays "trays" [F7],
    Back "back" [Escape],
    Map "map" [KeyM],
    Company "company" [KeyH],
    Notes "notes" [KeyN + SHIFT],
    Blueprints "blueprints" [KeyB + SHIFT],
    GoTo "go_to" [KeyK + CTRL],
    Staff "staff" [KeyT + SHIFT],
    Finance "finance" [KeyF],
    Research "research" [F4],
    Messages "messages" [KeyY + SHIFT],
    Glossary "glossary" [F1 + SHIFT],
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

/// Whether a key may be bound. Ctrl and 0 is kept for setting the interface
/// size back.
pub fn bindable(binding: Binding) -> bool {
    let reserved =
        binding.mods.has(Mods::CTRL) && matches!(binding.code, KeyCode::Digit0 | KeyCode::Numpad0);
    NAMED.iter().any(|(c, _)| *c == binding.code) && !reserved
}

fn key_id(code: KeyCode) -> Option<&'static str> {
    NAMED.iter().find(|(c, _)| *c == code).map(|(_, n)| *n)
}

/// How a key is shown to the player, with its modifiers, such as "Ctrl+Z".
pub fn label(binding: Binding) -> String {
    format!("{}{}", binding.mods.prefix(), key_label(binding.code))
}

/// A binding as written in the settings file, such as "Ctrl+KeyZ".
fn binding_id(binding: Binding) -> Option<String> {
    Some(format!(
        "{}{}",
        binding.mods.prefix(),
        key_id(binding.code)?
    ))
}

/// Reads a binding from the settings file. Plain key names, from before keys
/// took modifiers, are read as they were.
fn parse_binding(text: &str) -> Option<Binding> {
    let mut parts: Vec<&str> = text.split('+').collect();
    let key = parts.pop()?;
    let code = NAMED.iter().find(|(_, id)| *id == key).map(|(c, _)| *c)?;
    let mut mods = Mods::NONE;
    for part in parts {
        let (flag, _) = Mods::NAMES.iter().find(|(_, name)| *name == part)?;
        mods = mods.with(*flag);
    }
    Some(Binding::new(code, mods))
}

/// How a key alone is shown.
fn key_label(code: KeyCode) -> String {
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
    slots: Vec<[Option<Binding>; SLOTS]>,
}

impl Default for Keys {
    fn default() -> Self {
        Self {
            slots: KeyAction::ALL.iter().map(|a| a.defaults()).collect(),
        }
    }
}

impl Keys {
    pub fn get(&self, action: KeyAction) -> [Option<Binding>; SLOTS] {
        self.slots[action as usize]
    }

    /// The action bound to exactly this key and these modifiers.
    pub fn action_for(&self, binding: impl Into<Binding>) -> Option<KeyAction> {
        let binding = binding.into();
        KeyAction::ALL
            .iter()
            .copied()
            .find(|a| self.get(*a).contains(&Some(binding)))
    }

    /// The action a key press does with these modifiers held. With Shift
    /// alone, a key that has no action of its own does what it does without
    /// Shift; with Ctrl or Alt it never does.
    pub fn action_for_press(&self, code: KeyCode, mods: Mods) -> Option<KeyAction> {
        self.action_for(Binding::new(code, mods)).or_else(|| {
            (mods == Mods::SHIFT)
                .then(|| self.action_for(code))
                .flatten()
        })
    }

    /// Gives a key to one of an action's slots. A key another action has is
    /// refused, naming that action.
    pub fn bind(
        &mut self,
        action: KeyAction,
        slot: usize,
        binding: impl Into<Binding>,
    ) -> Result<(), Refused> {
        let code = binding.into();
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

    /// Whether any key of the action is down with what it needs held. A key
    /// bound alone does not count while Ctrl or Alt is held.
    pub fn held(&self, action: KeyAction, down: &HashSet<KeyCode>, mods: Mods) -> bool {
        self.get(action).iter().flatten().any(|b| {
            let wanted = if b.mods.is_empty() {
                !mods.has(Mods::CTRL) && !mods.has(Mods::ALT)
            } else {
                mods.has(b.mods)
            };
            wanted && down.contains(&b.code)
        })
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
                .filter_map(parse_binding)
                .filter(|b| bindable(*b));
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
                .filter_map(|k| binding_id(*k))
                .map(toml::Value::from)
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
        let refused = keys.bind(KeyAction::Build, 1, KeyCode::F1);
        assert_eq!(refused, Err(Refused::Taken(KeyAction::Tutorial)));
        keys.bind(KeyAction::Build, 1, KeyCode::F11).unwrap();
        let both = [Some(KeyCode::KeyG.into()), Some(KeyCode::F11.into())];
        assert_eq!(keys.get(KeyAction::Build), both);
        // The same key moved to the other slot of the same action.
        keys.bind(KeyAction::Build, 0, KeyCode::F11).unwrap();
        assert_eq!(
            keys.get(KeyAction::Build),
            [Some(KeyCode::F11.into()), None]
        );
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
        let build = [Some(KeyCode::KeyU.into()), Some(KeyCode::F11.into())];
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

    #[test]
    fn modifiers_make_keys_of_their_own() {
        let keys = Keys::default();
        let press = |code, mods| keys.action_for_press(code, mods);
        assert_eq!(press(KeyCode::KeyZ, Mods::NONE), Some(KeyAction::Planning));
        assert_eq!(press(KeyCode::KeyZ, Mods::CTRL), Some(KeyAction::Undo));
        assert_eq!(press(KeyCode::KeyY, Mods::CTRL), Some(KeyAction::Redo));
        assert_eq!(press(KeyCode::F6, Mods::NONE), Some(KeyAction::Undo));
        assert_eq!(press(KeyCode::KeyK, Mods::CTRL), Some(KeyAction::GoTo));
        assert_eq!(press(KeyCode::KeyK, Mods::NONE), Some(KeyAction::Racks));
        // Shift alone falls back to the plain key; Ctrl and Alt never do.
        assert_eq!(press(KeyCode::KeyR, Mods::SHIFT), Some(KeyAction::TurnRack));
        assert_eq!(press(KeyCode::KeyN, Mods::SHIFT), Some(KeyAction::Notes));
        assert_eq!(press(KeyCode::KeyG, Mods::CTRL), None);
        assert_eq!(press(KeyCode::KeyG, Mods::ALT), None);
        let both = Mods::CTRL.with(Mods::SHIFT);
        assert_eq!(press(KeyCode::KeyZ, both), None);
        // Panning with W stops while Ctrl is held for something else.
        let down: HashSet<KeyCode> = [KeyCode::KeyW].into();
        assert!(keys.held(KeyAction::PanUp, &down, Mods::SHIFT));
        assert!(!keys.held(KeyAction::PanUp, &down, Mods::CTRL));
    }

    #[test]
    fn a_combination_is_bound_shown_and_refused_like_a_key() {
        let mut keys = Keys::default();
        let ctrl_g = Binding::new(KeyCode::KeyG, Mods::CTRL);
        keys.bind(KeyAction::Build, 1, ctrl_g).unwrap();
        assert_eq!(keys.action_for(ctrl_g), Some(KeyAction::Build));
        assert_eq!(label(ctrl_g), "Ctrl+G");
        let all = Binding::new(KeyCode::KeyG, Mods::CTRL.with(Mods::SHIFT).with(Mods::ALT));
        assert_eq!(label(all), "Ctrl+Shift+Alt+G");
        let refused = keys.bind(KeyAction::Inventory, 0, ctrl_g);
        assert_eq!(refused, Err(Refused::Taken(KeyAction::Build)));
        let refused = keys.bind(
            KeyAction::Inventory,
            0,
            Binding::new(KeyCode::KeyZ, Mods::CTRL),
        );
        assert_eq!(refused, Err(Refused::Taken(KeyAction::Undo)));
        // Ctrl and 0 always sets the interface size back.
        let reserved = Binding::new(KeyCode::Digit0, Mods::CTRL);
        assert_eq!(
            keys.bind(KeyAction::Build, 0, reserved),
            Err(Refused::Unbindable)
        );
        assert_eq!(Keys::read(&keys.write()), keys);
        assert!(keys.write()["build"].to_string().contains("Ctrl+KeyG"));
    }

    #[test]
    fn a_file_from_before_modifiers_still_loads() {
        let text = "build = [\"KeyG\", \"F11\"]\nundo = [\"F6\"]\ngo_to = [\"Ctrl+Nonsense\"]\n\
                    redo = [\"Hyper+KeyY\", \"Shift+F8\"]\n";
        let keys = Keys::read(&text.parse().unwrap());
        let build = [Some(KeyCode::KeyG.into()), Some(KeyCode::F11.into())];
        assert_eq!(keys.get(KeyAction::Build), build);
        assert_eq!(keys.get(KeyAction::Undo), [Some(KeyCode::F6.into()), None]);
        assert_eq!(keys.get(KeyAction::GoTo), [None, None]);
        let shift_f8 = Binding::new(KeyCode::F8, Mods::SHIFT);
        assert_eq!(keys.get(KeyAction::Redo), [Some(shift_f8), None]);
    }

    #[test]
    fn help_text_shows_a_combination() {
        let mut keys = Keys::default();
        assert_eq!(keys.relabel("Go to (Ctrl+K)"), "Go to (Ctrl+K)");
        keys.bind(KeyAction::GoTo, 0, Binding::new(KeyCode::KeyP, Mods::ALT))
            .unwrap();
        assert_eq!(keys.relabel("Go to (Ctrl+K)"), "Go to (Alt+P)");
    }
}
