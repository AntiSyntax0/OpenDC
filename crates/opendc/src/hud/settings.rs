//! The Settings window: one tab each for how the game plays, how it looks and
//! sounds, which keys it takes, and where it gets its updates.

use opendc_sim::{Command, Complexity};
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::{Action, Hud, Info, Screen, World, levels, new_game};
use crate::locale::{LANGUAGES, Units};
use crate::options::{AUTOSAVE_KEEP, AUTOSAVE_MINUTES, Autosave, FPS_CAPS, Graphics};
use crate::settings::{SCALE_STEP, nearest_scale};
use crate::strings::Strings;

pub const BUTTON: i32 = 16;
/// The height of a row of choices.
pub const ROW: i32 = 22;
/// How far in the choices of a row start.
pub const LABEL: i32 = 150;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    General,
    Customization,
    Graphics,
    Locale,
    Accessibility,
    Sound,
    Saving,
    Keybinds,
    Updates,
}

impl Tab {
    pub const ALL: [Self; 9] = [
        Self::General,
        Self::Customization,
        Self::Graphics,
        Self::Locale,
        Self::Accessibility,
        Self::Sound,
        Self::Saving,
        Self::Keybinds,
        Self::Updates,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Customization => "customization",
            Self::Graphics => "graphics",
            Self::Locale => "locale",
            Self::Accessibility => "accessibility",
            Self::Sound => "sound",
            Self::Saving => "saving",
            Self::Keybinds => "keybinds",
            Self::Updates => "updates",
        }
    }

    /// Whether a browser tab, which keeps and plays nothing, has it.
    fn in_the_demo(self) -> bool {
        !matches!(self, Self::Sound | Self::Saving | Self::Updates)
    }
}

#[derive(Debug, Default)]
pub struct SettingsState {
    tab: Tab,
}

impl SettingsState {
    /// Turns to a tab, for when the window is opened.
    pub fn show(&mut self, tab: Tab) {
        self.tab = tab;
    }
}

/// A labeled row of choices, one of them pressed in. Returns the one that was
/// newly picked.
pub(super) fn choose(
    pass: &mut Pass<'_>,
    area: Rect,
    y: i32,
    name: &'static str,
    label: &str,
    choices: &[(String, bool)],
) -> Option<usize> {
    pass.text(area.x + 3, y + 4, label, theme::TEXT);
    let left = area.x + LABEL;
    let width = ((area.right() - left) / choices.len().max(1) as i32).min(110);
    let mut chosen = None;
    for (i, (text, on)) in choices.iter().enumerate() {
        let rect = Rect::new(left + i as i32 * width, y, width - 1, BUTTON);
        if pass.button(WidgetId(name, i as u32), rect, text, *on, "") && !on {
            chosen = Some(i);
        }
    }
    chosen
}

/// A bar that is clicked or pulled across, from 0 to 100 in steps of five.
/// Returns the value if it changed.
pub(super) fn slider(
    pass: &mut Pass<'_>,
    id: WidgetId,
    bar: Rect,
    value: u8,
    tip: &str,
) -> Option<u8> {
    pass.fill(bar, theme::WELL);
    let full = Rect::new(bar.x, bar.y, bar.w * i32::from(value.min(100)) / 100, bar.h);
    pass.fill(full, theme::SELECTED);
    let (_, at, _) = pass.handle(
        id,
        Rect::new(bar.x - 2, bar.y - 3, bar.w + 4, bar.h + 6),
        tip,
    );
    let at = at?;
    let part = ((at - bar.x) * 100 / bar.w.max(1)).clamp(0, 100);
    let stepped = ((part + 2) / 5 * 5) as u8;
    (stepped != value).then_some(stepped)
}

impl Hud {
    pub(super) fn settings_window(
        &mut self,
        pass: &mut Pass<'_>,
        info: &Info,
        world: &World<'_>,
        actions: &mut Vec<Action>,
    ) {
        let title = self.strings.get("ui.window.settings");
        let area = pass.window(Screen::Settings.id(), &title, theme::TITLE_BLUE);
        let demo = self.demo;
        if demo && !self.settings.tab.in_the_demo() {
            self.settings.tab = Tab::General;
        }
        let mut x = area.x;
        for (i, tab) in Tab::ALL.into_iter().enumerate() {
            if demo && !tab.in_the_demo() {
                continue;
            }
            let text = self.strings.get(&format!("ui.settings.tab.{}", tab.key()));
            let w = pass.font().width(&text) + 14;
            let rect = Rect::new(x, area.y, w, BUTTON);
            x += w + 2;
            let id = WidgetId("settings.tab", i as u32);
            if pass.button(id, rect, &text, self.settings.tab == tab, "") {
                self.settings.tab = tab;
            }
        }
        let below = Rect::new(area.x, area.y + BUTTON + 8, area.w, area.h - BUTTON - 8);
        match self.settings.tab {
            Tab::General => self.general_tab(pass, below, info, actions),
            Tab::Customization => self.customize_tab(pass, below, info, world, actions),
            Tab::Graphics => self.graphics_tab(pass, below, info, actions),
            Tab::Locale => self.locale_tab(pass, below, info, actions),
            Tab::Accessibility => self.accessibility_tab(pass, below, info, actions),
            Tab::Sound => self.sound_settings(pass, below, info, actions),
            Tab::Saving => self.saving_tab(pass, below, info, actions),
            Tab::Keybinds => self.keybinds_tab(pass, below, info, actions),
            Tab::Updates => self.updates_tab(pass, below, actions),
        }
    }

    fn on_off(&self, on: bool) -> [(String, bool); 2] {
        [true, false].map(|v| {
            (
                self.strings.get(if v { "ui.on" } else { "ui.off" }),
                on == v,
            )
        })
    }

    fn general_tab(
        &mut self,
        pass: &mut Pass<'_>,
        area: Rect,
        info: &Info,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let mut y = area.y;
        pass.text(
            area.x + 3,
            y,
            &strings.get("ui.settings.complexity"),
            theme::HEADING,
        );
        y += 12;
        // One choice that sets every area, then each area's own.
        let global: Vec<(String, bool)> = Complexity::ALL
            .into_iter()
            .map(|level| {
                let key = new_game::complexity_key(level);
                let text = strings.get(&format!("ui.complexity.{key}"));
                (text, info.levels.overall() == Some(level))
            })
            .collect();
        if let Some(i) = choose(
            pass,
            area,
            y,
            "settings.global",
            &strings.get("ui.settings.global"),
            &global,
        ) {
            let complexity = Complexity::ALL[i];
            actions.push(Action::Issue(Command::SetComplexity { complexity }));
        }
        y += BUTTON + 4;
        let (chosen, end) =
            levels::level_rows(pass, strings, area, y, "settings.skill", info.levels);
        if let Some((skill, level)) = chosen {
            actions.push(Action::Issue(Command::SetLevel { skill, level }));
        }
        y = end;
        if info.to_separate > 0 && info.levels.network == Complexity::Technician {
            let text = strings.with("ui.levels.separate", &info.to_separate.to_string());
            for line in pass.font().wrap(&text, area.w - 6) {
                pass.text(area.x + 3, y + 1, &line, theme::TEXT_SOFT);
                y += 10;
            }
        }
        y += 8;
        let alerts: Vec<(String, bool)> = crate::options::Alerts::ALL
            .iter()
            .map(|&m| {
                let text = strings.get(&format!("ui.options.alerts.{}", m.name()));
                (text, info.alerts == m)
            })
            .collect();
        let label = strings.get("ui.options.alerts_when");
        if let Some(i) = choose(pass, area, y, "settings.alerts", &label, &alerts) {
            actions.push(Action::SetAlerts(crate::options::Alerts::ALL[i]));
        }
        y += ROW;
        let label = strings.get("ui.settings.pause_on_join");
        let join = self.on_off(info.pause_on_join);
        if let Some(i) = choose(pass, area, y, "settings.join", &label, &join) {
            actions.push(Action::SetPauseOnJoin(i == 0));
        }
        y += ROW;
        let label = strings.get("ui.settings.turn");
        let turns: Vec<(String, bool)> = crate::settings::TurnWith::ALL
            .iter()
            .map(|&with| {
                let text = strings.get(&format!("ui.turn_with.{}", with.name()));
                (text, info.turn_with == with)
            })
            .collect();
        if let Some(i) = choose(pass, area, y, "settings.turn", &label, &turns) {
            actions.push(Action::SetTurnWith(crate::settings::TurnWith::ALL[i]));
        }
        if self.demo {
            let note = self.strings.get("ui.settings.not_saved");
            pass.text(area.x + 3, area.bottom() - 10, &note, theme::TEXT_SOFT);
        }
    }

    fn graphics_tab(
        &mut self,
        pass: &mut Pass<'_>,
        area: Rect,
        info: &Info,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let g = &info.graphics;
        let mut next: Option<Graphics> = None;
        let caps: Vec<(String, bool)> = FPS_CAPS
            .iter()
            .map(|&cap| {
                let text = if cap == 0 {
                    strings.get("ui.options.unlimited")
                } else {
                    cap.to_string()
                };
                (text, g.fps_cap == cap)
            })
            .collect();
        let label = strings.get("ui.options.fps");
        if let Some(i) = choose(pass, area, area.y, "options.fps", &label, &caps) {
            next = Some(Graphics {
                fps_cap: FPS_CAPS[i],
                ..g.clone()
            });
        }
        let switches: [(&'static str, &str, bool); 4] = [
            ("options.vsync", "ui.options.vsync", g.vsync),
            ("options.show_fps", "ui.options.show_fps", g.show_fps),
            ("options.idle", "ui.options.idle", g.idle_saving),
            (
                "options.background",
                "ui.options.background",
                g.background_saving,
            ),
        ];
        for (n, (name, key, on)) in switches.into_iter().enumerate() {
            let y = area.y + ROW * (n as i32 + 1);
            let choices = self.on_off(on);
            let Some(i) = choose(pass, area, y, name, &strings.get(key), &choices) else {
                continue;
            };
            let value = i == 0;
            next = Some(match n {
                0 => Graphics {
                    vsync: value,
                    ..g.clone()
                },
                1 => Graphics {
                    show_fps: value,
                    ..g.clone()
                },
                2 => Graphics {
                    idle_saving: value,
                    ..g.clone()
                },
                _ => Graphics {
                    background_saving: value,
                    ..g.clone()
                },
            });
        }
        // The size of the window, or of the screen in the exclusive mode.
        let y = area.y + ROW * 5;
        pass.text(
            area.x + 3,
            y + 4,
            &strings.get("ui.options.size"),
            theme::TEXT,
        );
        let sizes: Vec<(u32, u32)> = info
            .screen_sizes
            .iter()
            .rev()
            .take(6)
            .copied()
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        let mut x = area.x + LABEL;
        let native = strings.get("ui.options.size_usual");
        let rect = Rect::new(x, y, 56, BUTTON);
        x += 58;
        let id = WidgetId("options.size", 99);
        if pass.button(id, rect, &native, g.size.is_none(), "") && g.size.is_some() {
            next = Some(Graphics {
                size: None,
                ..g.clone()
            });
        }
        for (i, &(w, h)) in sizes.iter().enumerate() {
            let text = format!("{w}x{h}");
            let width = pass.font().width(&text) + 10;
            if x + width > area.right() {
                break;
            }
            let rect = Rect::new(x, y, width, BUTTON);
            x += width + 2;
            let on = g.size == Some((w, h));
            if pass.button(WidgetId("options.size", i as u32), rect, &text, on, "") && !on {
                next = Some(Graphics {
                    size: Some((w, h)),
                    ..g.clone()
                });
            }
        }
        if let Some(next) = next {
            actions.push(Action::SetGraphics(next));
        }
        self.scale_row(pass, area, area.y + ROW * 6, info, actions);
    }

    /// The size of the interface: following the display, or typed in.
    fn scale_row(
        &mut self,
        pass: &mut Pass<'_>,
        area: Rect,
        y: i32,
        info: &Info,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let tip = strings.get("ui.settings.scale_help");
        pass.text(
            area.x + 3,
            y + 4,
            &strings.get("ui.settings.scale"),
            theme::TEXT,
        );
        let left = area.x + LABEL;
        let auto = Rect::new(left, y, 70, BUTTON);
        let on = info.scale_choice.is_none();
        let label = strings.get("ui.settings.auto");
        if pass.button(WidgetId("settings.scale", 0), auto, &label, on, "") && !on {
            actions.push(Action::SetScale(None));
        }
        let step = |pass: &mut Pass<'_>, i: u32, x: i32, label: &str, by: i32| {
            let rect = Rect::new(x, y, 18, BUTTON);
            if !pass.button(WidgetId("settings.scale", i), rect, label, false, "") {
                return None;
            }
            let next = i32::from(info.scale_percent) + by;
            Some(nearest_scale(next.max(0) as u32))
        };
        let down = step(pass, 1, left + 76, "-", -i32::from(SCALE_STEP));
        let field = Rect::new(left + 96, y + 1, 40, 14);
        let up = step(pass, 2, left + 154, "+", i32::from(SCALE_STEP));
        if let Some(percent) = down.or(up) {
            actions.push(Action::SetScale(Some(percent)));
        }
        let id = WidgetId("settings.scale_text", 0);
        let typing = pass.text_field(id, field, &mut self.scale_text, 3, &tip);
        pass.text(field.right() + 3, y + 4, "%", theme::TEXT);
        if typing {
            // Taking up the box empties it, ready for a new size.
            if !std::mem::replace(&mut self.scale_typed, true) {
                self.scale_text.clear();
            }
            self.scale_text.retain(|c| c.is_ascii_digit());
        } else {
            // What was typed takes hold on leaving the box.
            if std::mem::take(&mut self.scale_typed)
                && let Ok(percent) = self.scale_text.parse()
            {
                let percent = nearest_scale(percent);
                if percent != info.scale_percent || info.scale_choice.is_none() {
                    actions.push(Action::SetScale(Some(percent)));
                }
            }
            self.scale_text = info.scale_percent.to_string();
        }
    }

    fn locale_tab(
        &mut self,
        pass: &mut Pass<'_>,
        area: Rect,
        info: &Info,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let left = area.x + LABEL;
        let auto = strings.get("ui.settings.auto");
        let auto_help = strings.get("ui.settings.auto.help");

        // The language: the computer's, or one of those with a file. Every
        // language but English is marked as machine translated, so the
        // choices take the whole width, under their heading.
        pass.text(
            area.x + 3,
            area.y + 4,
            &strings.get("ui.settings.language"),
            theme::TEXT,
        );
        let following = info.language.is_none();
        let choices = language_choices(strings);
        let mark = strings.get("ui.settings.machine_translated");
        let mark_width = pass.font().width(&mark) + 6;
        let across = 2;
        let top = area.y + BUTTON + 4;
        let width = (area.w - 6) / across;
        for (i, (code, text, marked)) in choices.iter().enumerate() {
            let (column, line) = (i as i32 % across, i as i32 / across);
            let x = area.x + 3 + column * width;
            let y = top + line * (BUTTON + 2);
            let rect = Rect::new(x, y, width - mark_width - 4, BUTTON);
            let on = match code {
                None => following,
                Some(code) => info.language.as_deref() == Some(*code),
            };
            let tip = if code.is_none() {
                auto_help.as_str()
            } else {
                ""
            };
            if pass.button(WidgetId("settings.language", i as u32), rect, text, on, tip) && !on {
                actions.push(Action::SetLanguage(code.map(str::to_owned)));
            }
            if *marked {
                pass.text(rect.right() + 4, y + 4, &mark, theme::TEXT_SOFT);
            }
        }
        let lines = (choices.len() as i32 + across - 1) / across;

        let y = top + lines * (BUTTON + 2) + 8;
        pass.text(
            area.x + 3,
            y + 4,
            &strings.get("ui.settings.currency"),
            theme::TEXT,
        );
        let following = info.currency_choice.is_none();
        let rect = Rect::new(left, y, 70, BUTTON);
        let id = WidgetId("settings.currency", 0);
        if pass.button(id, rect, &auto, following, &auto_help) && !following {
            actions.push(Action::SetCurrency(None));
        }
        let count = self.currencies.len();
        let at = info
            .currency_choice
            .as_ref()
            .and_then(|id| self.currencies.iter().position(|(c, _)| c == id));
        let help = strings.get("ui.settings.currency.help");
        for (i, (arrow, x, step)) in [
            ("<", left + 74, count.saturating_sub(1)),
            (">", area.right() - 18, 1),
        ]
        .into_iter()
        .enumerate()
        {
            let id = WidgetId("settings.currency", 1 + i as u32);
            if pass.button(id, Rect::new(x, y, 17, BUTTON), arrow, false, &help) && count > 0 {
                // Stepping from the computer's choice starts at an end.
                let next = at.map_or(if i == 0 { count - 1 } else { 0 }, |at| (at + step) % count);
                actions.push(Action::SetCurrency(Some(self.currencies[next].0.clone())));
            }
        }
        // What is in use, and what a thousand comes to in it.
        let thousand = crate::catalog::money(opendc_sim::Money::from_units(1000));
        let text = match at {
            Some(at) => format!("{}  ({thousand})", self.currencies[at].1),
            None => thousand,
        };
        let room = area.right() - 22 - (left + 95);
        let text = pass.font().fit(&text, room);
        let x = left + 95 + (room - pass.font().width(&text)) / 2;
        pass.text(x, y + 4, &text, theme::TEXT);

        let y = y + ROW;
        pass.text(
            area.x + 3,
            y + 4,
            &strings.get("ui.settings.units"),
            theme::TEXT,
        );
        let choices = [None, Some(Units::Metric), Some(Units::Imperial)];
        let width = (area.right() - left) / choices.len() as i32;
        for (i, choice) in choices.into_iter().enumerate() {
            let rect = Rect::new(left + i as i32 * width, y, width - 1, BUTTON);
            let (name, tip) = match choice {
                None => (auto.clone(), auto_help.as_str()),
                Some(units) => (strings.get(&format!("ui.settings.{}", units.name())), ""),
            };
            let id = WidgetId("settings.units", i as u32);
            let on = info.units_choice == choice;
            if pass.button(id, rect, &name, on, tip) && !on {
                actions.push(Action::SetUnits(choice));
            }
        }
    }

    fn accessibility_tab(
        &mut self,
        pass: &mut Pass<'_>,
        area: Rect,
        info: &Info,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let label = strings.get("ui.settings.weather");
        let weather = self.on_off(info.show_weather);
        if let Some(i) = choose(pass, area, area.y, "settings.weather", &label, &weather) {
            actions.push(Action::SetShowWeather(i == 0));
        }
        let modes: Vec<(String, bool)> = crate::options::Vision::ALL
            .iter()
            .map(|&m| {
                let text = strings.get(&format!("ui.options.vision.{}", m.name()));
                (text, info.vision == m)
            })
            .collect();
        let label = strings.get("ui.options.vision");
        if let Some(i) = choose(pass, area, area.y + ROW, "options.vision", &label, &modes) {
            actions.push(Action::SetVision(crate::options::Vision::ALL[i]));
        }
        let label = strings.get("ui.settings.day_night");
        let cycle = self.on_off(info.day_night);
        if let Some(i) = choose(
            pass,
            area,
            area.y + ROW * 2,
            "settings.day_night",
            &label,
            &cycle,
        ) {
            actions.push(Action::SetDayNight(i == 0));
        }
    }

    fn saving_tab(
        &mut self,
        pass: &mut Pass<'_>,
        area: Rect,
        info: &Info,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let a = info.autosave;
        let mut next: Option<Autosave> = None;
        let label = strings.get("ui.options.autosave");
        if let Some(i) = choose(
            pass,
            area,
            area.y,
            "options.autosave",
            &label,
            &self.on_off(a.on),
        ) {
            next = Some(Autosave { on: i == 0, ..a });
        }
        // Minutes between saves, and how many are kept.
        #[allow(clippy::type_complexity)]
        let steppers: [(&'static str, &str, String, (i32, i32, i32)); 2] = [
            (
                "options.minutes",
                "ui.options.minutes",
                strings.with("ui.options.minutes_value", &a.minutes.to_string()),
                (
                    i32::from(a.minutes),
                    i32::from(AUTOSAVE_MINUTES.0),
                    i32::from(AUTOSAVE_MINUTES.1),
                ),
            ),
            (
                "options.keep",
                "ui.options.keep",
                a.keep.to_string(),
                (
                    i32::from(a.keep),
                    i32::from(AUTOSAVE_KEEP.0),
                    i32::from(AUTOSAVE_KEEP.1),
                ),
            ),
        ];
        for (n, (name, key, text, (now, least, most))) in steppers.into_iter().enumerate() {
            let y = area.y + ROW * (n as i32 + 1);
            pass.text(area.x + 3, y + 4, &strings.get(key), theme::TEXT);
            let left = area.x + LABEL;
            let step = if n == 0 { 5 } else { 1 };
            for (i, (sign, to)) in [("-", now - step), ("+", now + step)]
                .into_iter()
                .enumerate()
            {
                let rect = Rect::new(left + i as i32 * 90, y, 22, BUTTON);
                let to = to.clamp(least, most);
                if pass.button(WidgetId(name, i as u32), rect, sign, false, "") && to != now {
                    next = Some(if n == 0 {
                        Autosave {
                            minutes: to as u16,
                            ..a
                        }
                    } else {
                        Autosave {
                            keep: to as u8,
                            ..a
                        }
                    });
                }
            }
            pass.text(left + 28, y + 4, &text, theme::TEXT);
        }
        let label = strings.get("ui.options.autosave_exit");
        let exit = self.on_off(a.on_exit);
        if let Some(i) = choose(pass, area, area.y + ROW * 3, "options.exit", &label, &exit) {
            next = Some(Autosave {
                on_exit: i == 0,
                ..a
            });
        }
        if let Some(next) = next {
            actions.push(Action::SetAutosave(next));
        }
    }
}

impl Hud {
    /// The frame rate, in a corner, if it is asked for.
    pub(super) fn show_fps(&self, pass: &mut Pass<'_>, info: &Info) {
        let Some(fps) = info.fps else {
            return;
        };
        let text = self.strings.with("ui.options.fps_shown", &fps.to_string());
        let (width, _) = pass.screen();
        let w = pass.font().width(&text) + 8;
        let rect = Rect::new(width - w - 4, super::TOOLBAR_HEIGHT + 4, w, 13);
        pass.fill(rect, theme::TOOLTIP);
        pass.text(rect.x + 4, rect.y + 3, &text, theme::TEXT);
    }
}

/// The languages to choose from: the computer's ("Auto") first, then those
/// with a file, each by its name and with whether it is marked as machine
/// translated, which all but English are.
pub fn language_choices(strings: &Strings) -> Vec<(Option<&'static str>, String, bool)> {
    std::iter::once((None, strings.get("ui.settings.auto"), false))
        .chain(LANGUAGES.iter().map(|(code, name)| {
            let text = strings.get(&format!("ui.language.{name}"));
            (Some(*code), text, *code != "en")
        }))
        .collect()
}
