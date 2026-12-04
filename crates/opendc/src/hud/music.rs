//! The music and sound window: a jukebox on one tab, and what is heard and how
//! loud on the other.

use opendc_audio::Mood;
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::finder;
use super::settings::{LABEL, slider};
use super::{Action, Hud, Info};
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
    pub(super) fn sound_settings(
        &mut self,
        pass: &mut Pass<'_>,
        area: Rect,
        info: &Info,
        actions: &mut Vec<Action>,
    ) {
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
        let left = area.x + LABEL;
        let label = |pass: &mut Pass<'_>, y: i32, key: &str| {
            pass.text(area.x + 3, y + 4, &strings.get(key), theme::TEXT);
        };
        let on_off = |pass: &mut Pass<'_>, y: i32, id: &'static str, now: bool, tip: &str| {
            let mut chosen = None;
            for (i, on) in [true, false].into_iter().enumerate() {
                let rect = Rect::new(left + i as i32 * 46, y, 44, BUTTON);
                let text = strings.get(if on { "ui.on" } else { "ui.off" });
                if pass.button(WidgetId(id, i as u32), rect, &text, now == on, tip) && now != on {
                    chosen = Some(on);
                }
            }
            chosen
        };
        // A volume, with - and + beside a bar showing how loud.
        let volume_bar =
            |pass: &mut Pass<'_>, x: i32, y: i32, id: &'static str, n: u32, volume: u8| {
                let steps = [
                    ("-", volume.saturating_sub(VOLUME_STEP)),
                    ("+", volume.saturating_add(VOLUME_STEP).min(100)),
                ];
                let mut chosen = None;
                for (i, (sign, to)) in steps.into_iter().enumerate() {
                    let rect = Rect::new(x + i as i32 * 114, y, BUTTON + 5, BUTTON);
                    if pass.button(WidgetId(id, n * 2 + i as u32), rect, sign, false, "")
                        && to != volume
                    {
                        chosen = Some(to);
                    }
                }
                let bar = Rect::new(x + 24, y + 3, 86, BUTTON - 6);
                pass.fill(bar, theme::WELL);
                let full = Rect::new(bar.x, bar.y, bar.w * i32::from(volume) / 100, bar.h);
                pass.fill(full, theme::SELECTED);
                pass.text(x + 140, y + 4, &format!("{volume}%"), theme::TEXT);
                chosen
            };

        // Master volume: a slider that multiplies everything else, 0x to 1x.
        let y = area.y + 2;
        label(pass, y, "ui.music.all");
        let bar = Rect::new(left + 2, y + 3, 230, BUTTON - 6);
        let tip = strings.get("ui.music.all.help");
        if let Some(to) = slider(
            pass,
            WidgetId("music.master", 0),
            bar,
            settings.master,
            &tip,
        ) {
            change(info, actions, |s| s.master = to);
        }
        let text = format!("{:.2}x", f32::from(settings.master) / 100.0);
        pass.text(bar.right() + 8, y + 4, &text, theme::TEXT);

        type Set = fn(&mut SoundSettings, bool);
        type Turn = fn(&mut SoundSettings, u8);
        let rows: [(&str, bool, u8, Set, Turn); 2] = [
            (
                "ui.music.music",
                settings.music_on,
                settings.music,
                |s, on| s.music_on = on,
                |s, v| s.music = v,
            ),
            (
                "ui.music.effects",
                settings.effects_on,
                settings.effects,
                |s, on| s.effects_on = on,
                |s, v| s.effects = v,
            ),
        ];
        for (n, (key, is_on, volume, set, turn)) in rows.into_iter().enumerate() {
            let y = area.y + 2 + 24 * (n as i32 + 1);
            label(pass, y, key);
            let id = ["music.music_on", "music.effects_on"][n];
            if let Some(on) = on_off(pass, y, id, is_on, "") {
                change(info, actions, |s| set(s, on));
            }
            if let Some(to) = volume_bar(pass, left + 100, y, "music.volume", n as u32, volume) {
                change(info, actions, |s| turn(s, to));
            }
        }
        let y = area.y + 2 + 24 * 3;
        label(pass, y, "ui.music.mute_unfocused");
        let tip = strings.get("ui.music.mute_unfocused.help");
        if let Some(on) = on_off(
            pass,
            y,
            "music.mute_unfocused",
            settings.mute_unfocused,
            &tip,
        ) {
            change(info, actions, |s| s.mute_unfocused = on);
        }
        let y = area.y + 2 + 24 * 4;
        label(pass, y, "ui.music.menu_music");
        if let Some(on) = on_off(pass, y, "music.menu_music", settings.menu_music, "") {
            change(info, actions, |s| s.menu_music = on);
        }

        // What kinds of effect are heard, and how loud each is.
        let y = area.y + 2 + 24 * 5 + 4;
        pass.text(
            area.x + 3,
            y,
            &strings.get("ui.music.heard"),
            theme::HEADING,
        );
        for (i, (_, name)) in audio::categories().into_iter().enumerate() {
            let y = y + 12 + i as i32 * (BUTTON + 2);
            let on = !settings.effects_off.contains(name);
            let text = strings.get(&format!("ui.music.category.{name}"));
            let tip = strings.get(&format!("ui.music.category.{name}.help"));
            let id = WidgetId("music.category", i as u32);
            let rect = Rect::new(area.x + 3, y, LABEL - 8, BUTTON);
            if pass.button(id, rect, &text, on, &tip) {
                change(info, actions, |s| flip(&mut s.effects_off, name));
            }
            let loud = settings.mix.get(name).copied().unwrap_or(100);
            if let Some(to) = volume_bar(pass, left + 100, y, "music.mix", i as u32, loud) {
                change(info, actions, |s| {
                    if to >= 100 {
                        s.mix.remove(name);
                    } else {
                        s.mix.insert(name.to_owned(), to);
                    }
                });
            }
        }
        if !info.jukebox.available {
            let note = strings.get("ui.music.no_device");
            pass.text(area.x + 3, area.bottom() - 10, &note, theme::WARNING);
        }
    }
}
