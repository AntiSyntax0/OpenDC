//! The music and sound window: a jukebox on one tab, and what is heard and how
//! loud on the other.

use opendc_audio::Mood;
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::finder;
use super::{Action, Hud, Info, Screen};
use crate::audio::{self, Deck};
use crate::settings::SoundSettings;

const ROW: i32 = 11;
const BUTTON: i32 = 15;
const VOLUME_STEP: u8 = 10;
const MOODS_ACROSS: i32 = 5;
const TRACKS: WidgetId = WidgetId("music.tracks", 0);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Jukebox,
    Sound,
}

#[derive(Default)]
pub struct MusicState {
    pub tab: Tab,
    /// The track picked in the list.
    chosen: Option<usize>,
}

fn clock(seconds: f32) -> String {
    let whole = seconds.max(0.0) as u32;
    format!("{}:{:02}", whole / 60, whole % 60)
}

/// Asks for the settings with one thing changed.
fn change(info: &Info, actions: &mut Vec<Action>, with: impl FnOnce(&mut SoundSettings)) {
    let mut settings = info.jukebox.settings.clone();
    with(&mut settings);
    actions.push(Action::SetSound(settings));
}

fn flip(set: &mut std::collections::BTreeSet<String>, key: &str) {
    if !set.remove(key) {
        set.insert(key.to_owned());
    }
}

impl Hud {
    pub(super) fn music_window(
        &mut self,
        pass: &mut Pass<'_>,
        info: &Info,
        actions: &mut Vec<Action>,
    ) {
        let title = self.strings.get("ui.window.music");
        let area = pass.window(Screen::Music.id(), &title, theme::TITLE_BLUE);
        for (i, (tab, key)) in [
            (Tab::Jukebox, "ui.music.jukebox"),
            (Tab::Sound, "ui.music.sound"),
        ]
        .into_iter()
        .enumerate()
        {
            let rect = Rect::new(area.x + i as i32 * 102, area.y, 100, BUTTON);
            let on = self.music.tab == tab;
            let text = self.strings.get(key);
            if pass.button(WidgetId("music.tab", i as u32), rect, &text, on, "") {
                self.music.tab = tab;
            }
        }
        let below = Rect::new(area.x, area.y + 19, area.w, area.h - 19);
        match self.music.tab {
            Tab::Jukebox => self.jukebox_tab(pass, below, info, actions),
            Tab::Sound => self.sound_tab(pass, below, info, actions),
        }
    }

    fn jukebox_tab(
        &mut self,
        pass: &mut Pass<'_>,
        area: Rect,
        info: &Info,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let jukebox = &info.jukebox;
        let tracks = &jukebox.tracks;
        let now = jukebox.now;
        let mood_name = |mood: Mood| strings.get(&format!("ui.music.mood.{}", mood.name()));

        let on_air = now.track.and_then(|t| tracks.get(t));
        let line = match on_air {
            Some(track) => format!("{} - {}", track.title, mood_name(track.mood)),
            None if !jukebox.available => strings.get("ui.music.no_device"),
            None => strings.get("ui.music.silence"),
        };
        let line = pass.font().fit(&line, area.w - 80);
        pass.text(area.x + 2, area.y + 2, &line, theme::HEADING);
        if on_air.is_some() {
            let time = match now.length {
                Some(length) => format!("{} / {}", clock(now.elapsed), clock(length)),
                None => clock(now.elapsed),
            };
            let x = area.right() - 2 - pass.font().width(&time);
            pass.text(x, area.y + 2, &time, theme::TEXT);
        }

        let y = area.y + 13;
        let pause_key = if now.paused {
            "ui.music.resume"
        } else {
            "ui.music.pause"
        };
        for (i, (key, asked)) in [
            ("ui.music.back", Deck::Back),
            (pause_key, Deck::Pause(!now.paused)),
            ("ui.music.skip", Deck::Skip),
        ]
        .into_iter()
        .enumerate()
        {
            let rect = Rect::new(area.x + i as i32 * 66, y, 64, BUTTON);
            let text = strings.get(key);
            if pass.button(WidgetId("music.deck", i as u32), rect, &text, false, "") {
                actions.push(Action::Jukebox(asked));
            }
        }
        let rect = Rect::new(area.right() - 90, y, 90, BUTTON);
        let text = strings.get("ui.music.shuffle");
        let tip = strings.get("ui.music.shuffle.help");
        let on = jukebox.settings.shuffle;
        if pass.button(WidgetId("music.shuffle", 0), rect, &text, on, &tip) {
            change(info, actions, |s| s.shuffle = !on);
        }

        // The kinds of music that are heard; the player's own only if any.
        let top = y + BUTTON + 3;
        let own = tracks.iter().any(|t| t.mood == Mood::Added);
        let moods = Mood::ALL.into_iter().filter(|&m| m != Mood::Added || own);
        let width = area.w / MOODS_ACROSS;
        let mut rows = 0;
        for (i, mood) in moods.enumerate() {
            let (column, row) = (i as i32 % MOODS_ACROSS, i as i32 / MOODS_ACROSS);
            rows = row + 1;
            let y = top + row * (BUTTON + 1);
            let rect = Rect::new(area.x + column * width, y, width - 2, BUTTON);
            let on = !jukebox.settings.moods_off.contains(mood.name());
            let tip = strings.get("ui.music.mood.help");
            let id = WidgetId("music.mood", i as u32);
            if pass.button(id, rect, &mood_name(mood), on, &tip) {
                change(info, actions, |s| flip(&mut s.moods_off, mood.name()));
            }
        }

        let y = top + rows * (BUTTON + 1) + 2;
        let foot = BUTTON + 3 + 2 * 9 + 2;
        let below = Rect::new(area.x, y, area.w, area.bottom() - y - foot);
        let cards: Vec<finder::Card> = tracks
            .iter()
            .map(|track| {
                let place = Mood::ALL.iter().position(|&m| m == track.mood);
                finder::Card {
                    name: track.title.clone(),
                    tags: vec![vec![(place.unwrap_or(0) as i64, mood_name(track.mood))]],
                    ..finder::Card::default()
                }
            })
            .collect();
        let bar = finder::Bar {
            filters: &finder::names(strings, &["genre"]),
            sorts: &[
                finder::sort(strings, "listed", finder::By::Given),
                finder::sort(strings, "name", finder::By::Name),
            ],
        };
        let found = finder::find(
            pass,
            strings,
            &mut self.finds,
            "jukebox",
            "music.find",
            below,
            &bar,
            &cards,
        );
        let (shown, rect) = (found.shown, found.rest);
        if found.changed {
            pass.scroll_to_top(TRACKS);
        }
        let chosen = self.music.chosen.filter(|&c| c < tracks.len());
        let clicked = pass.list(
            TRACKS,
            rect,
            ROW,
            shown.len(),
            chosen.and_then(|c| shown.iter().position(|&i| i == c)),
            |pass, i, row, _| {
                let i = shown[i];
                let track = &tracks[i];
                let left_out = jukebox.settings.tracks_off.contains(&track.key)
                    || jukebox.settings.moods_off.contains(track.mood.name());
                let color = if chosen == Some(i) {
                    theme::TEXT_LIGHT
                } else if left_out {
                    theme::TEXT_SOFT
                } else {
                    theme::TEXT
                };
                let mark = if now.track == Some(i) { "> " } else { "" };
                let right = if jukebox.settings.tracks_off.contains(&track.key) {
                    strings.get("ui.music.left_out")
                } else {
                    mood_name(track.mood)
                };
                let x = row.right() - 3 - pass.font().width(&right);
                pass.text(x, row.y + 2, &right, color);
                let name = format!("{mark}{}", track.title);
                let name = pass.font().fit(&name, x - row.x - 10);
                pass.text(row.x + 3, row.y + 2, &name, color);
            },
        );
        if shown.is_empty() {
            finder::nothing(pass, strings, rect);
        }
        if let Some(index) = clicked.map(|i| shown[i]) {
            self.music.chosen = Some(index);
        }

        let y = rect.bottom() + 3;
        if let Some(index) = self.music.chosen
            && let Some(track) = tracks.get(index)
        {
            let play = Rect::new(area.x, y, 90, BUTTON);
            let text = strings.get("ui.music.play");
            if pass.button(WidgetId("music.play", 0), play, &text, false, "") {
                actions.push(Action::Jukebox(Deck::Play(index)));
            }
            let keep = Rect::new(area.x + 92, y, 120, BUTTON);
            let out = jukebox.settings.tracks_off.contains(&track.key);
            let key = if out {
                "ui.music.put_back"
            } else {
                "ui.music.leave_out"
            };
            let text = strings.get(key);
            let tip = strings.get("ui.music.leave_out.help");
            if pass.button(WidgetId("music.keep", 0), keep, &text, false, &tip) {
                change(info, actions, |s| flip(&mut s.tracks_off, &track.key));
            }
        } else {
            let hint = strings.get("ui.music.pick");
            pass.text(area.x + 2, y + 4, &hint, theme::TEXT_SOFT);
        }
        if !jukebox.folder.is_empty() {
            let y = y + BUTTON + 3;
            let hint = strings.get("ui.music.folder");
            pass.text(area.x + 2, y, &hint, theme::TEXT_SOFT);
            // The end of a long path is the part that tells.
            let mut shown = jukebox.folder.as_str();
            while pass.font().width(shown) > area.w - 6 {
                let mut chars = shown.chars();
                chars.next();
                shown = chars.as_str();
            }
            pass.text(area.x + 2, y + 9, shown, theme::TEXT_SOFT);
        }
    }

    fn sound_tab(
        &mut self,
        pass: &mut Pass<'_>,
        area: Rect,
        info: &Info,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let settings = &info.jukebox.settings;
        let left = area.x + 110;
        let label = |pass: &mut Pass<'_>, y: i32, key: &str| {
            pass.text(area.x + 3, y + 4, &strings.get(key), theme::TEXT);
        };
        type Set = fn(&mut SoundSettings, bool);
        let switches: [(&str, bool, Set); 3] = [
            ("ui.music.all", !settings.muted, |s, on| s.muted = !on),
            ("ui.music.music", settings.music_on, |s, on| s.music_on = on),
            ("ui.music.effects", settings.effects_on, |s, on| {
                s.effects_on = on;
            }),
        ];
        // The rows: all sound, then music and effects, each with its volume.
        for (n, (key, is_on, set)) in switches.into_iter().enumerate() {
            let y = area.y + 2 + [0, 24, 62][n];
            label(pass, y, key);
            for (i, on) in [true, false].into_iter().enumerate() {
                let rect = Rect::new(left + i as i32 * 46, y, 44, BUTTON);
                let text = strings.get(if on { "ui.on" } else { "ui.off" });
                let id = WidgetId("music.switch", (n * 2 + i) as u32);
                if pass.button(id, rect, &text, is_on == on, "") && is_on != on {
                    change(info, actions, |s| set(s, on));
                }
            }
        }
        type Turn = fn(&mut SoundSettings, u8);
        let volumes: [(u8, Turn); 2] = [
            (settings.music, |s, v| s.music = v),
            (settings.effects, |s, v| s.effects = v),
        ];
        for (n, (volume, set)) in volumes.into_iter().enumerate() {
            let y = area.y + 2 + [42, 80][n];
            label(pass, y, "ui.music.volume");
            let steps = [
                ("-", volume.saturating_sub(VOLUME_STEP)),
                ("+", volume.saturating_add(VOLUME_STEP).min(100)),
            ];
            for (i, (sign, to)) in steps.into_iter().enumerate() {
                let rect = Rect::new(left + i as i32 * 150, y, BUTTON + 5, BUTTON);
                let id = WidgetId("music.volume", (n * 2 + i) as u32);
                if pass.button(id, rect, sign, false, "") && to != volume {
                    change(info, actions, |s| set(s, to));
                }
            }
            let bar = Rect::new(left + 24, y + 3, 90, BUTTON - 6);
            pass.fill(bar, theme::WELL);
            let full = Rect::new(bar.x, bar.y, bar.w * i32::from(volume) / 100, bar.h);
            pass.fill(full, theme::SELECTED);
            let text = format!("{volume}%");
            pass.text(left + 119, y + 4, &text, theme::TEXT);
        }
        let y = area.y + 108;
        label(pass, y, "ui.music.mute_unfocused");
        for (i, on) in [true, false].into_iter().enumerate() {
            let rect = Rect::new(left + i as i32 * 46, y, 44, BUTTON);
            let text = strings.get(if on { "ui.on" } else { "ui.off" });
            let id = WidgetId("music.mute_unfocused", i as u32);
            let tip = strings.get("ui.music.mute_unfocused.help");
            let now = settings.mute_unfocused;
            if pass.button(id, rect, &text, now == on, &tip) && now != on {
                change(info, actions, |s| s.mute_unfocused = on);
            }
        }
        let y = area.y + 136;
        label(pass, y, "ui.music.heard");
        let width = (area.right() - left) / 2;
        for (i, (_, name)) in audio::categories().into_iter().enumerate() {
            let (column, line) = (i as i32 % 2, i as i32 / 2);
            let rect = Rect::new(
                left + column * width,
                y + line * (BUTTON + 2),
                width - 2,
                BUTTON,
            );
            let on = !settings.effects_off.contains(name);
            let text = strings.get(&format!("ui.music.category.{name}"));
            let tip = strings.get(&format!("ui.music.category.{name}.help"));
            let id = WidgetId("music.category", i as u32);
            let name_rect = Rect::new(rect.x, rect.y, rect.w - 38, rect.h);
            if pass.button(id, name_rect, &text, on, &tip) {
                change(info, actions, |s| flip(&mut s.effects_off, name));
            }
            // How loud, in steps: full, three quarters, a half, a quarter.
            let loud = settings.mix.get(name).copied().unwrap_or(100);
            let pct = Rect::new(rect.right() - 36, rect.y, 36, rect.h);
            let id = WidgetId("music.mix", i as u32);
            let tip = strings.get("ui.music.mix.help");
            if pass.button(id, pct, &format!("{loud}%"), false, &tip) {
                let next = match loud {
                    76..=100 => 75,
                    51..=75 => 50,
                    26..=50 => 25,
                    _ => 100,
                };
                change(info, actions, |s| {
                    if next == 100 {
                        s.mix.remove(name);
                    } else {
                        s.mix.insert(name.to_owned(), next);
                    }
                });
            }
        }
        if !info.jukebox.available {
            let note = strings.get("ui.music.no_device");
            pass.text(area.x + 3, y + 61, &note, theme::WARNING);
        }
    }
}
