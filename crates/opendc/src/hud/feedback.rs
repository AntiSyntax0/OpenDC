//! The Feedback window: a bug, an idea or anything else, sent as a new GitHub
//! issue that opens in the browser already filled in.

use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::menu::Menu;
use super::servers::action_button;
use super::{Action, Hud, Info, Screen, World};
use crate::feedback::{Kind, MOST_TEXT, MOST_TITLE, cut, issue_url};
use crate::update::{DEFAULT_REPO, VERSION};

const BUTTON: i32 = 16;

/// What has been typed, and what became of the last sending.
#[derive(Debug, Default)]
pub struct FeedbackState {
    pub(super) kind: Kind,
    pub(super) title: String,
    pub(super) text: String,
    /// The browser was asked to open the issue.
    sent: bool,
    /// The browser could not be opened.
    pub failed: bool,
    /// The graphics card the game draws with, as it names itself.
    pub adapter: String,
}

impl Hud {
    pub(super) fn feedback_window(
        &mut self,
        pass: &mut Pass<'_>,
        info: &Info,
        world: &World<'_>,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let title = strings.get("ui.window.feedback");
        let area = pass.window(Screen::Feedback.id(), &title, theme::TITLE_BLUE);
        let mut y = area.y;
        let intro = strings.get("ui.feedback.intro");
        for line in pass.font().wrap(&intro, area.w - 4) {
            pass.text(area.x + 2, y + 2, &line, theme::TEXT);
            y += opendc_ui::Font::LINE;
        }
        y += 4;

        // Bug, idea or other.
        let width = area.w / Kind::ALL.len() as i32 - 2;
        for (i, kind) in Kind::ALL.into_iter().enumerate() {
            let rect = Rect::new(area.x + i as i32 * (width + 2), y, width, BUTTON);
            let label = strings.get(&format!("ui.feedback.kind.{}", kind.key()));
            let id = WidgetId("feedback.kind", i as u32);
            if pass.button(id, rect, &label, self.feedback.kind == kind, "") {
                self.feedback.kind = kind;
            }
        }
        y += BUTTON + 4;

        let state = &mut self.feedback;
        let before = (state.title.clone(), state.text.clone());
        let help = strings.get("ui.feedback.title_tip");
        let field = Rect::new(area.x, y, area.w, BUTTON);
        pass.text_field(
            WidgetId("feedback.title", 0),
            field,
            &mut state.title,
            MOST_TITLE,
            &help,
        );
        if state.title.is_empty() {
            let hint = strings.get("ui.feedback.title_hint");
            pass.text(field.x + 4, field.y + 4, &hint, theme::TEXT_SOFT);
        }
        y += BUTTON + 3;
        let line_height = opendc_ui::Font::LINE;
        let bottom = area.bottom() - BUTTON - 4 - 2 * line_height;
        let body = Rect::new(area.x, y, area.w, bottom - y);
        let help = strings.get("ui.feedback.text_tip");
        pass.text_area(
            WidgetId("feedback.text", 0),
            body,
            &mut state.text,
            MOST_TEXT,
            &help,
        );
        if state.text.is_empty() {
            let hint = strings.get("ui.feedback.text_hint");
            let lines = pass.font().wrap(&hint, body.w - 8);
            for (i, line) in lines.iter().enumerate() {
                let y = body.y + 4 + i as i32 * line_height;
                pass.text(body.x + 4, y, line, theme::TEXT_SOFT);
            }
        }
        if (state.title.clone(), state.text.clone()) != before {
            state.sent = false;
            state.failed = false;
        }

        // What goes with it, or what became of it.
        let (note, color) = if state.failed {
            (strings.get("ui.feedback.failed"), theme::WARNING)
        } else if state.sent {
            (strings.get("ui.feedback.sent"), theme::TITLE_GREEN)
        } else {
            (strings.get("ui.feedback.attached"), theme::TEXT_SOFT)
        };
        let mut note_y = bottom + 2;
        for line in pass.font().wrap(&note, area.w - 4).into_iter().take(2) {
            pass.text(area.x + 2, note_y, &line, color);
            note_y += opendc_ui::Font::LINE;
        }

        let send = Rect::new(area.right() - 120, area.bottom() - BUTTON, 120, BUTTON);
        let label = strings.get("ui.feedback.send");
        let tip = strings.get("ui.feedback.send_tip");
        let ready = !state.title.trim().is_empty();
        if action_button(
            pass,
            WidgetId("feedback.send", 0),
            send,
            &label,
            ready,
            &tip,
        ) {
            let body = self.feedback_body(info, world);
            let state = &mut self.feedback;
            let kind = self
                .strings
                .get(&format!("ui.feedback.kind.{}", state.kind.key()));
            let title = format!("[{kind}] {}", state.title.trim());
            actions.push(Action::OpenLink(issue_url(DEFAULT_REPO, &title, &body)));
            state.sent = true;
            state.failed = false;
        }
    }

    /// The text of the issue: what the player wrote, then the version, the
    /// computer and a short account of the game in play.
    fn feedback_body(&self, info: &Info, world: &World<'_>) -> String {
        let strings = &self.strings;
        let state = &self.feedback;
        let build = &self.updates.view.build;
        let mut body = cut(state.text.trim(), MOST_TEXT).to_owned();
        body.push_str("\n\n---\n");
        let version = if build.number == 0 {
            VERSION.to_owned()
        } else {
            format!(
                "{VERSION}, build {}, {}",
                build.number,
                build.short_commit()
            )
        };
        let mut system = format!("{} {}", std::env::consts::OS, std::env::consts::ARCH);
        if !state.adapter.is_empty() {
            system = format!("{system}, {}", state.adapter);
        }
        let mut lines = vec![
            (strings.get("ui.feedback.body.version"), version),
            (strings.get("ui.feedback.body.system"), system),
        ];
        if info.menu == Some(Menu::Main) {
            lines.push((
                strings.get("ui.feedback.body.game"),
                strings.get("ui.feedback.body.no_game"),
            ));
        } else {
            let game = world.real;
            let levels = game.levels();
            let levels = format!(
                "power {:?}, cooling {:?}, cabling {:?}, network {:?}, hardware {:?}, chores {:?}",
                levels.power,
                levels.cooling,
                levels.cabling,
                levels.network,
                levels.hardware,
                levels.chores
            );
            let mods: Vec<&str> = world.registry.mods.keys().map(String::as_str).collect();
            lines.extend([
                (strings.get("ui.feedback.body.date"), info.date.clone()),
                (
                    strings.get("ui.feedback.body.difficulty"),
                    format!("{:?}", game.difficulty()),
                ),
                (strings.get("ui.feedback.body.levels"), levels),
                (strings.get("ui.feedback.body.mods"), mods.join(", ")),
                (
                    strings.get("ui.feedback.body.sites"),
                    game.sites().count().to_string(),
                ),
            ]);
        }
        for (label, value) in lines {
            body.push_str(&format!("**{label}:** {value}\n"));
        }
        body
    }
}
