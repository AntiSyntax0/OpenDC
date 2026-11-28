//! The window about updates: which build this is, where newer ones come from,
//! and fetching them or going back.

use opendc_render::Rgba;
use opendc_ui::{Font, Pass, Rect, WidgetId, theme};

use super::servers::action_button;
use super::{Action, Hud, Screen, text_area, wrapped};
use crate::strings::Strings;
use crate::update::{
    Channel, CheckMode, DEFAULT_REPO, Problem, Status, UpdateAction, UpdateView, VERSION,
    parse_repo,
};

/// The longest address that can be typed or pasted.
const MOST_REPO: usize = 140;
const LABEL: i32 = 90;
const ROW: i32 = 18;
const TEXT: WidgetId = WidgetId("updates.text", 0);

#[derive(Default)]
pub struct UpdatesState {
    pub view: UpdateView,
    /// What is in the repository box.
    repo: String,
    /// The repository that was last copied into the box.
    shown: String,
    /// Another repository, waiting to be confirmed.
    asked: Option<String>,
    /// What was typed was not a repository.
    bad: bool,
    /// Going back, waiting to be confirmed.
    going_back: bool,
}

/// Why updating did not work, in words.
pub fn problem(strings: &Strings, problem: &Problem) -> String {
    let (key, detail) = match problem {
        Problem::Network(detail) => ("network", detail.as_str()),
        Problem::TooSoon => ("too_soon", ""),
        Problem::NoRelease => ("no_release", ""),
        Problem::BadRelease(detail) => ("bad_release", detail.as_str()),
        Problem::NoPackage => ("no_package", ""),
        Problem::Damaged => ("damaged", ""),
        Problem::DoesNotRun(detail) => ("does_not_run", detail.as_str()),
        Problem::NotPackaged => ("not_packaged", ""),
        Problem::SystemPackage => ("system_package", ""),
        Problem::Translocated => ("translocated", ""),
        Problem::NotWritable(detail) => ("not_writable", detail.as_str()),
        Problem::InTheWay(detail) => ("in_the_way", detail.as_str()),
        Problem::Files(detail) => ("files", detail.as_str()),
        Problem::NoPrevious => ("no_previous", ""),
    };
    strings.with(&format!("ui.updates.problem.{key}"), detail)
}

impl Hud {
    /// A row of choices after a label. Returns the one clicked.
    #[allow(clippy::too_many_arguments)]
    fn choices<T: Copy + PartialEq>(
        &self,
        pass: &mut Pass<'_>,
        area: Rect,
        y: i32,
        name: &'static str,
        all: &[T],
        chosen: T,
        enabled: bool,
        text: impl Fn(T) -> String,
    ) -> Option<T> {
        let label = self.strings.get(&format!("ui.updates.{name}"));
        pass.text(area.x + 2, y + 4, &label, theme::TEXT);
        let left = area.x + LABEL;
        let width = (area.right() - left) / all.len() as i32;
        let mut clicked = None;
        for (i, &choice) in all.iter().enumerate() {
            let rect = Rect::new(left + i as i32 * width, y, width - 1, 16);
            let on = choice == chosen;
            let id = WidgetId(name, i as u32);
            let tip = self.strings.get(&format!("ui.updates.{name}_help"));
            if enabled {
                if pass.button(id, rect, &text(choice), on, &tip) && !on {
                    clicked = Some(choice);
                }
            } else if on {
                pass.button(id, rect, &text(choice), true, &tip);
            } else {
                action_button(pass, id, rect, &text(choice), false, &tip);
            }
        }
        clicked
    }

    pub(super) fn updates_window(&mut self, pass: &mut Pass<'_>, actions: &mut Vec<Action>) {
        let title = self.strings.get("ui.window.updates");
        let area = pass.window(Screen::Updates.id(), &title, theme::TITLE_BLUE);
        let view = self.updates.view.clone();
        let strings = &self.strings;
        let build = view.build;
        let this = if build.number == 0 {
            strings.with("ui.updates.own_build", VERSION)
        } else {
            let text = strings.with("ui.updates.build", VERSION);
            let text = text.replacen("{}", &build.number.to_string(), 1);
            format!("{text} ({})", build.short_commit())
        };
        pass.text(area.x + 2, area.y + 2, &this, theme::HEADING);

        // While files are on their way, nothing about where from can change.
        let free = !matches!(view.status, Status::Fetching(..) | Status::Ready(_));
        let mut y = area.y + 14;
        let named = |strings: &Strings, kind: &str, name: &str| {
            strings.get(&format!("ui.updates.{kind}.{name}"))
        };
        if let Some(mode) = self.choices(
            pass,
            area,
            y,
            "check",
            &CheckMode::ALL,
            view.settings.check,
            true,
            |m| named(strings, "mode", m.name()),
        ) {
            actions.push(Action::Update(UpdateAction::SetCheck(mode)));
        }
        y += ROW;
        if let Some(channel) = self.choices(
            pass,
            area,
            y,
            "channel",
            &Channel::ALL,
            view.settings.channel,
            free,
            |c| named(strings, "channels", c.name()),
        ) {
            actions.push(Action::Update(UpdateAction::SetChannel(channel)));
        }
        y += ROW;
        y = self.repo_rows(pass, area, y, free, actions);

        let foot = area.bottom() - 16;
        let text = Rect::new(area.x, y + 2, area.w, foot - y - 5);
        self.status_text(pass, text);
        self.update_buttons(pass, area, foot, actions);
    }

    /// The box for the repository, and the warning before another is used.
    fn repo_rows(
        &mut self,
        pass: &mut Pass<'_>,
        area: Rect,
        y: i32,
        free: bool,
        actions: &mut Vec<Action>,
    ) -> i32 {
        let strings = &self.strings;
        let state = &mut self.updates;
        let current = state.view.settings.repo.clone();
        if state.shown != current {
            state.repo.clone_from(&current);
            state.shown.clone_from(&current);
            state.asked = None;
            state.bad = false;
        }
        let label = strings.get("ui.updates.repo");
        pass.text(area.x + 2, y + 4, &label, theme::TEXT);
        let field = Rect::new(area.x + LABEL, y + 1, area.w - LABEL - 122, 14);
        let tip = strings.get("ui.updates.repo_help");
        let id = WidgetId("updates.repo", 0);
        pass.text_field(id, field, &mut state.repo, MOST_REPO, &tip);
        let typed = parse_repo(&state.repo);
        let changed = state.repo != current;
        let use_it = Rect::new(field.right() + 2, y, 52, 16);
        let id = WidgetId("updates.repo_use", 0);
        let label = strings.get("ui.updates.use");
        if action_button(pass, id, use_it, &label, free && changed, "") {
            match typed {
                Some(repo) if repo == current => {
                    state.repo = repo;
                }
                Some(repo) if repo.eq_ignore_ascii_case(DEFAULT_REPO) => {
                    actions.push(Action::Update(UpdateAction::SetRepo(repo)));
                }
                Some(repo) => {
                    state.asked = Some(repo);
                    state.bad = false;
                }
                None => state.bad = true,
            }
        }
        let usual = Rect::new(use_it.right() + 2, y, 66, 16);
        let id = WidgetId("updates.repo_usual", 0);
        let label = strings.get("ui.updates.usual");
        let other = current != DEFAULT_REPO;
        if action_button(
            pass,
            id,
            usual,
            &label,
            free && (other || changed),
            DEFAULT_REPO,
        ) {
            state.repo = DEFAULT_REPO.into();
            state.asked = None;
            state.bad = false;
            if other {
                actions.push(Action::Update(UpdateAction::SetRepo(DEFAULT_REPO.into())));
            }
        }
        y + ROW
    }

    /// How things stand, in a scrolling area.
    fn status_text(&self, pass: &mut Pass<'_>, area: Rect) {
        let strings = &self.strings;
        let state = &self.updates;
        let view = &state.view;
        let mut rows: Vec<(String, Rgba)> = Vec::new();
        let mut add = |pass: &Pass<'_>, text: &str, color: Rgba| {
            wrapped(pass, area, text, color, &mut rows);
        };
        if let Some(repo) = &state.asked {
            let warning = strings.with("ui.updates.trust", repo);
            add(pass, &warning, theme::WARNING);
        } else if state.bad {
            add(pass, &strings.get("ui.updates.bad_repo"), theme::WARNING);
        } else if state.going_back {
            add(
                pass,
                &strings.get("ui.updates.back_warning"),
                theme::WARNING,
            );
        } else {
            if let Some(blocked) = &view.blocked {
                add(pass, &problem(strings, blocked), theme::TEXT_SOFT);
            }
            match &view.status {
                Status::Idle => add(pass, &strings.get("ui.updates.idle"), theme::TEXT),
                Status::Checking => add(pass, &strings.get("ui.updates.checking"), theme::TEXT),
                Status::UpToDate => {
                    add(pass, &strings.get("ui.updates.up_to_date"), theme::MONEY);
                }
                Status::Available(found) => {
                    let number = found.manifest.build.to_string();
                    let text = match found.manifest.said_version() {
                        Some(version) => strings
                            .with("ui.updates.available_version", version)
                            .replacen("{}", &number, 1),
                        None => strings.with("ui.updates.available", &number),
                    };
                    add(pass, &text, theme::HEADING);
                    if !view.keeps_saves {
                        let text = strings.get("ui.updates.saves_warning");
                        add(pass, &text, theme::WARNING);
                    }
                    for line in found.notes.lines() {
                        add(pass, line, theme::TEXT);
                    }
                }
                Status::Fetching(found, percent) => {
                    let number = found.manifest.build.to_string();
                    let text = strings.with("ui.updates.fetching", &number);
                    let text = text.replacen("{}", &percent.to_string(), 1);
                    add(pass, &text, theme::TEXT);
                }
                Status::Ready(build) => {
                    let text = strings.with("ui.updates.ready", &build.to_string());
                    add(pass, &text, theme::MONEY);
                }
                Status::Failed(why) => {
                    add(pass, &problem(strings, why), theme::WARNING);
                }
            }
        }
        if rows.is_empty() {
            rows.push((String::new(), theme::TEXT));
        }
        debug_assert!(area.h >= Font::LINE);
        text_area(pass, TEXT, area, &rows);
    }

    fn update_buttons(
        &mut self,
        pass: &mut Pass<'_>,
        area: Rect,
        y: i32,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let state = &mut self.updates;
        let view = &state.view;
        let third = (area.w - 4) / 3;
        let rect = |i: i32| Rect::new(area.x + (third + 2) * i, y, third, 16);
        let button = |pass: &mut Pass<'_>, i: i32, key: &str, value: &str, enabled: bool| {
            let id = WidgetId("updates.button", i as u32);
            let label = strings.with(key, value);
            action_button(pass, id, rect(i), &label, enabled, "")
        };
        // A question is answered before anything else is done.
        if let Some(repo) = state.asked.clone() {
            if button(pass, 0, "ui.updates.trust_yes", "", true) {
                actions.push(Action::Update(UpdateAction::SetRepo(repo)));
                state.asked = None;
            }
            if button(pass, 1, "ui.updates.cancel", "", true) {
                state.asked = None;
                state.repo.clone_from(&state.view.settings.repo);
            }
            return;
        }
        if state.going_back {
            if button(pass, 0, "ui.updates.back_yes", "", true) {
                actions.push(Action::Update(UpdateAction::RollBack));
                state.going_back = false;
            }
            if button(pass, 1, "ui.updates.cancel", "", true) {
                state.going_back = false;
            }
            return;
        }
        if button(pass, 0, "ui.updates.check_now", "", !view.status.busy()) {
            actions.push(Action::Update(UpdateAction::Check));
        }
        if matches!(view.status, Status::Ready(_)) {
            if button(pass, 1, "ui.updates.restart", "", true) {
                actions.push(Action::Update(UpdateAction::Restart));
            }
        } else {
            let can = matches!(view.status, Status::Available(_)) && view.blocked.is_none();
            if button(pass, 1, "ui.updates.install", "", can) {
                actions.push(Action::Update(UpdateAction::Install));
            }
        }
        if let Some(previous) = view.previous {
            let still = !matches!(
                view.status,
                Status::Checking | Status::Fetching(..) | Status::Ready(_)
            );
            let number = previous.to_string();
            if button(pass, 2, "ui.updates.back", &number, still) {
                state.going_back = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use opendc_ui::Event;

    use super::*;
    use crate::hud::tests::Harness;
    use crate::update::{Asset, Found, Manifest};

    #[test]
    fn every_state_has_all_of_its_text() {
        let mut h = Harness::new();
        Screen::Updates.open(&mut h.ui);
        let found = Box::new(Found {
            repo: DEFAULT_REPO.into(),
            manifest: Manifest {
                format: 1,
                version: "0.2.0".into(),
                build: 9,
                commit: "abc".into(),
                save_version: 2,
                content: String::new(),
                oldest_save: None,
                assets: Default::default(),
            },
            asset: Asset {
                file: String::new(),
                sha256: String::new(),
                size: 1,
            },
            url: String::new(),
            notes: "One\nTwo".into(),
        });
        let problems = [
            Problem::Network("x".into()),
            Problem::TooSoon,
            Problem::NoRelease,
            Problem::BadRelease("x".into()),
            Problem::NoPackage,
            Problem::Damaged,
            Problem::DoesNotRun("x".into()),
            Problem::NotPackaged,
            Problem::SystemPackage,
            Problem::Translocated,
            Problem::NotWritable("x".into()),
            Problem::InTheWay("x".into()),
            Problem::Files("x".into()),
            Problem::NoPrevious,
        ];
        let states = [
            Status::Idle,
            Status::Checking,
            Status::UpToDate,
            Status::Available(found.clone()),
            Status::Fetching(found, 40),
            Status::Ready(9),
        ];
        let failures = problems.into_iter().map(Status::Failed);
        for status in states.into_iter().chain(failures) {
            h.hud.updates.view.status = status;
            h.hud.updates.view.previous = Some(3);
            h.hud.updates.view.keeps_saves = false;
            h.hud.updates.view.blocked = Some(Problem::NotPackaged);
            h.pass(Event::Idle, 0);
        }
        h.hud.updates.asked = Some("a/b".into());
        h.pass(Event::Idle, 0);
        h.hud.updates.asked = None;
        h.hud.updates.going_back = true;
        h.pass(Event::Idle, 0);
        h.hud.updates.going_back = false;
        h.hud.updates.bad = true;
        h.pass(Event::Idle, 0);
        for screen in [Screen::Settings, Screen::KeepScale] {
            screen.open(&mut h.ui);
            h.pass(Event::Idle, 0);
        }
        assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
    }
}
