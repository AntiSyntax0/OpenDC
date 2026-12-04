//! More settings: how the game is drawn and how often it saves.

use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::{Action, Hud, Info, Screen};
use crate::options::{
    AUTOSAVE_KEEP, AUTOSAVE_MINUTES, Autosave, FPS_CAPS, Graphics, Visuals, WindowMode,
};

const BUTTON: i32 = 16;
const LABEL: i32 = 120;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Graphics,
    Saving,
    Alerts,
    Access,
}

#[derive(Debug, Default)]
pub struct OptionsState {
    tab: Tab,
}

impl Hud {
    pub(super) fn options_window(
        &mut self,
        pass: &mut Pass<'_>,
        info: &Info,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let title = strings.get("ui.window.options");
        let area = pass.window(Screen::Options.id(), &title, theme::TITLE_BLUE);
        let state = &mut self.options;
        for (i, (tab, key)) in [
            (Tab::Graphics, "ui.options.graphics"),
            (Tab::Saving, "ui.options.saving"),
            (Tab::Alerts, "ui.options.alerts"),
            (Tab::Access, "ui.options.access"),
        ]
        .into_iter()
        .enumerate()
        {
            let rect = Rect::new(area.x + i as i32 * 102, area.y, 100, BUTTON);
            let text = strings.get(key);
            if pass.button(
                WidgetId("options.tab", i as u32),
                rect,
                &text,
                state.tab == tab,
                "",
            ) {
                state.tab = tab;
            }
        }
        let below = Rect::new(area.x, area.y + BUTTON + 6, area.w, area.h - BUTTON - 6);
        // A labeled row of choices, one of them pressed in.
        let row = |pass: &mut Pass<'_>,
                   line: i32,
                   name: &'static str,
                   label: &str,
                   choices: &[(String, bool)]|
         -> Option<usize> {
            let y = below.y + 22 * line;
            pass.text(below.x + 3, y + 4, label, theme::TEXT);
            let left = below.x + LABEL;
            let width = ((below.right() - left) / choices.len().max(1) as i32).min(96);
            let mut chosen = None;
            for (i, (text, on)) in choices.iter().enumerate() {
                let rect = Rect::new(left + i as i32 * width, y, width - 1, BUTTON);
                if pass.button(WidgetId(name, i as u32), rect, text, *on, "") && !on {
                    chosen = Some(i);
                }
            }
            chosen
        };
        let on_off = |on: bool| {
            [true, false].map(|v| (strings.get(if v { "ui.on" } else { "ui.off" }), on == v))
        };
        match state.tab {
            Tab::Graphics => {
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
                if let Some(i) = row(
                    pass,
                    0,
                    "options.fps",
                    &strings.get("ui.options.fps"),
                    &caps,
                ) {
                    next = Some(Graphics {
                        fps_cap: FPS_CAPS[i],
                        ..g.clone()
                    });
                }
                if let Some(i) = row(
                    pass,
                    1,
                    "options.vsync",
                    &strings.get("ui.options.vsync"),
                    &on_off(g.vsync),
                ) {
                    next = Some(Graphics {
                        vsync: i == 0,
                        ..g.clone()
                    });
                }
                let counter = strings.get("ui.options.show_fps");
                if let Some(i) = row(pass, 2, "options.show_fps", &counter, &on_off(g.show_fps)) {
                    next = Some(Graphics {
                        show_fps: i == 0,
                        ..g.clone()
                    });
                }
                let idle = strings.get("ui.options.idle");
                if let Some(i) = row(pass, 3, "options.idle", &idle, &on_off(g.idle_saving)) {
                    next = Some(Graphics {
                        idle_saving: i == 0,
                        ..g.clone()
                    });
                }
                let modes: Vec<(String, bool)> = WindowMode::ALL
                    .iter()
                    .map(|&m| {
                        (
                            strings.get(&format!("ui.options.mode.{}", m.name())),
                            g.mode == m,
                        )
                    })
                    .collect();
                let label = strings.get("ui.options.mode");
                if let Some(i) = row(pass, 4, "options.mode", &label, &modes) {
                    next = Some(Graphics {
                        mode: WindowMode::ALL[i],
                        ..g.clone()
                    });
                }
                let looks: Vec<(String, bool)> = Visuals::ALL
                    .iter()
                    .map(|&v| {
                        (
                            strings.get(&format!("ui.options.visuals.{}", v.name())),
                            g.visuals == v,
                        )
                    })
                    .collect();
                let label = strings.get("ui.options.visuals");
                if let Some(i) = row(pass, 5, "options.visuals", &label, &looks) {
                    next = Some(Graphics {
                        visuals: Visuals::ALL[i],
                        ..g.clone()
                    });
                }
                // The size of the window, or of the screen in the exclusive
                // mode.
                let label = strings.get("ui.options.size");
                let y = below.y + 22 * 6;
                pass.text(below.x + 3, y + 4, &label, theme::TEXT);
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
                let mut x = below.x + LABEL;
                let usual = strings.get("ui.options.size_usual");
                let rect = Rect::new(x, y, 56, BUTTON);
                x += 58;
                if pass.button(
                    WidgetId("options.size", 99),
                    rect,
                    &usual,
                    g.size.is_none(),
                    "",
                ) && g.size.is_some()
                {
                    next = Some(Graphics {
                        size: None,
                        ..g.clone()
                    });
                }
                for (i, &(w, h)) in sizes.iter().enumerate() {
                    let text = format!("{w}x{h}");
                    let width = pass.font().width(&text) + 10;
                    if x + width > below.right() {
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
                let note = strings.get("ui.options.size_note");
                let mut ny = y + BUTTON + 8;
                for line in pass.font().wrap(&note, below.w - 6) {
                    pass.text(below.x + 3, ny, &line, theme::TEXT_SOFT);
                    ny += 10;
                }
                if let Some(next) = next {
                    actions.push(Action::SetGraphics(next));
                }
            }
            Tab::Access => {
                let modes: Vec<(String, bool)> = crate::options::Vision::ALL
                    .iter()
                    .map(|&m| {
                        let text = strings.get(&format!("ui.options.vision.{}", m.name()));
                        (text, info.vision == m)
                    })
                    .collect();
                let label = strings.get("ui.options.vision");
                if let Some(i) = row(pass, 0, "options.vision", &label, &modes) {
                    actions.push(Action::SetVision(crate::options::Vision::ALL[i]));
                }
                let note = strings.get("ui.options.vision_note");
                let mut ny = below.y + 28;
                for line in pass.font().wrap(&note, below.w - 6) {
                    pass.text(below.x + 3, ny, &line, theme::TEXT_SOFT);
                    ny += 10;
                }
            }
            Tab::Alerts => {
                let modes: Vec<(String, bool)> = crate::options::Alerts::ALL
                    .iter()
                    .map(|&m| {
                        let text = strings.get(&format!("ui.options.alerts.{}", m.name()));
                        (text, info.alerts == m)
                    })
                    .collect();
                let label = strings.get("ui.options.alerts_when");
                if let Some(i) = row(pass, 0, "options.alerts", &label, &modes) {
                    actions.push(Action::SetAlerts(crate::options::Alerts::ALL[i]));
                }
                let note = strings.get("ui.options.alerts_note");
                let mut ny = below.y + 28;
                for line in pass.font().wrap(&note, below.w - 6) {
                    pass.text(below.x + 3, ny, &line, theme::TEXT_SOFT);
                    ny += 10;
                }
            }
            Tab::Saving => {
                let a = info.autosave;
                let mut next: Option<Autosave> = None;
                let label = strings.get("ui.options.autosave");
                if let Some(i) = row(pass, 0, "options.autosave", &label, &on_off(a.on)) {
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
                    let y = below.y + 22 * (n as i32 + 1);
                    pass.text(below.x + 3, y + 4, &strings.get(key), theme::TEXT);
                    let left = below.x + LABEL;
                    let step = if n == 0 { 5 } else { 1 };
                    for (i, (sign, to)) in [("-", now - step), ("+", now + step)]
                        .into_iter()
                        .enumerate()
                    {
                        let rect = Rect::new(left + i as i32 * 90, y, 22, BUTTON);
                        let to = to.clamp(least, most);
                        if pass.button(WidgetId(name, i as u32), rect, sign, false, "") && to != now
                        {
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
                let note = strings.get("ui.options.autosave_note");
                let mut ny = below.y + 22 * 3 + 6;
                for line in pass.font().wrap(&note, below.w - 6) {
                    pass.text(below.x + 3, ny, &line, theme::TEXT_SOFT);
                    ny += 10;
                }
                if let Some(next) = next {
                    actions.push(Action::SetAutosave(next));
                }
            }
        }
    }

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
