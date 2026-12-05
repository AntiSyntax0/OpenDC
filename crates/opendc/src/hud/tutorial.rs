//! The tutorial: a list of things to do, which ticks itself off by looking at
//! the game. It never changes the game, so it can be left and taken up again.

use opendc_data::defs::TrayCarries;
use opendc_sim::GameState;
use opendc_sim::plant::{End, Kind, Place};
use opendc_sim::server::Goods;
use opendc_ui::{Font, Pass, Rect, WidgetId, theme};

use super::words::fill;
use super::{Action, Hud, Screen, World};
use crate::keys::KeyAction;

const BUTTON: i32 = 15;

/// One thing to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Welcome,
    Rack,
    Kit,
    Server,
    Place,
    Mount,
    Trays,
    Circuit,
    Cords,
    Cabling,
    Pool,
    Join,
    Plan,
    Sale,
    Done,
}

impl Step {
    pub const ALL: [Self; 15] = [
        Self::Welcome,
        Self::Rack,
        Self::Kit,
        Self::Server,
        Self::Place,
        Self::Mount,
        Self::Trays,
        Self::Circuit,
        Self::Cords,
        Self::Cabling,
        Self::Pool,
        Self::Join,
        Self::Plan,
        Self::Sale,
        Self::Done,
    ];

    pub(super) fn key(self) -> &'static str {
        match self {
            Self::Welcome => "welcome",
            Self::Rack => "rack",
            Self::Kit => "kit",
            Self::Server => "server",
            Self::Place => "place",
            Self::Mount => "mount",
            Self::Trays => "trays",
            Self::Circuit => "circuit",
            Self::Cords => "cords",
            Self::Cabling => "cabling",
            Self::Pool => "pool",
            Self::Join => "join",
            Self::Plan => "plan",
            Self::Sale => "sale",
            Self::Done => "done",
        }
    }

    /// The keyboard actions whose keys the step's text names, in the order of
    /// its `{}`.
    fn keys(self) -> &'static [KeyAction] {
        use KeyAction::*;
        match self {
            Self::Welcome => &[
                PanUp,
                PanLeft,
                PanDown,
                PanRight,
                RotateLeft,
                RotateRight,
                Pause,
                SpeedNormal,
                SpeedFast,
                SpeedFastest,
                Tutorial,
            ],
            Self::Rack => &[Servers],
            Self::Place => &[SpeedFastest, Inventory, TurnRack],
            Self::Mount => &[Racks],
            Self::Trays => &[Build],
            Self::Circuit => &[Power],
            Self::Pool => &[Business],
            Self::Done => &[Monitor, Staff, QuickSave, Back],
            _ => &[],
        }
    }

    /// The window the step is done in.
    fn window(self) -> Option<Screen> {
        match self {
            Self::Welcome | Self::Done => None,
            Self::Rack | Self::Kit | Self::Server => Some(Screen::Servers),
            Self::Place => Some(Screen::Inventory),
            Self::Mount | Self::Cords | Self::Cabling => Some(Screen::Rack),
            Self::Trays => Some(Screen::Build),
            Self::Circuit => Some(Screen::Power),
            Self::Pool | Self::Join | Self::Plan | Self::Sale => Some(Screen::Business),
        }
    }

    /// Whether the game shows that the step has been taken. The first and last
    /// only end when the player says so.
    pub fn done(self, world: &World<'_>) -> bool {
        // Planning a step does not take it.
        let World {
            registry,
            real: game,
            ..
        } = *world;
        let business = game.business();
        match self {
            Self::Welcome | Self::Done => false,
            Self::Rack => has(
                game,
                |k| matches!(k, Kind::Rack(_)),
                |id| registry.rack.contains_key(id),
            ),
            Self::Kit => {
                has(
                    game,
                    |k| matches!(k, Kind::Panel(_)),
                    |id| registry.panel.contains_key(id),
                ) && has(
                    game,
                    |k| matches!(k, Kind::Pdu(_)),
                    |id| registry.pdu.contains_key(id),
                ) && has_network(registry, game, false)
                    && (!game.plant().router_rule() || has_network(registry, game, true))
            }
            Self::Server => {
                game.plant()
                    .gear()
                    .any(|(_, g)| matches!(g.kind, Kind::Server { .. }))
                    || game
                        .shop()
                        .orders()
                        .iter()
                        .flat_map(|o| &o.lines)
                        .any(|l| matches!(l.goods, Goods::Server(_)))
            }
            Self::Place => {
                installed(game, |g| matches!(g, Kind::Rack(_)))
                    && installed(game, |g| matches!(g, Kind::Panel(_)))
            }
            Self::Mount => {
                installed(game, |g| matches!(g, Kind::Pdu(_)))
                    && installed(game, |g| matches!(g, Kind::Switch(_)))
                    && (!game.plant().router_rule() || {
                        game.plant().gear().any(|(id, g)| {
                            g.installed
                                && g.place != Place::Store
                                && game.plant().is_router(registry, id)
                        })
                    })
                    && installed(game, |g| matches!(g, Kind::Server { .. }))
            }
            Self::Trays => [TrayCarries::Power, TrayCarries::Data].iter().all(|&sort| {
                game.campus()
                    .trays()
                    .any(|(slot, tray)| slot.carries == sort && tray.todo == 0)
            }),
            Self::Circuit => game.plant().links().any(|(_, l)| {
                l.installed
                    && (matches!(l.a, End::Breaker { .. }) || matches!(l.b, End::Breaker { .. }))
            }),
            Self::Cords => {
                let power = game.power_flow(registry);
                let running = |kind: fn(&Kind) -> bool| {
                    game.plant()
                        .gear()
                        .any(|(id, g)| kind(&g.kind) && power.running(id))
                };
                running(|k| matches!(k, Kind::Server { .. }))
                    && running(|k| matches!(k, Kind::Switch(_)))
            }
            Self::Cabling => {
                let network = game.network(registry);
                game.plant().gear().any(|(id, g)| {
                    matches!(g.kind, Kind::Server { .. }) && network.online.contains_key(&id)
                })
            }
            Self::Pool => !business.pools().is_empty(),
            Self::Join => business.members().next().is_some(),
            Self::Plan => business.plans().iter().any(|p| p.terms.on_sale),
            Self::Sale => business.clients().next().is_some(),
        }
    }
}

/// Whether a switch, or with `router` a router, is owned or on its way.
fn has_network(registry: &opendc_data::Registry, game: &GameState, router: bool) -> bool {
    let is = |id: &opendc_data::Id| {
        registry
            .switch
            .get(id)
            .is_some_and(|s| s.spec.item.routing.is_some() == router)
    };
    game.plant()
        .gear()
        .any(|(_, g)| matches!(&g.kind, Kind::Switch(part) if is(part)))
        || game
            .shop()
            .orders()
            .iter()
            .flat_map(|o| &o.lines)
            .any(|l| matches!(&l.goods, Goods::Part { part, .. } if is(part)))
}

/// Whether something is owned or on its way.
fn has(
    game: &GameState,
    owned: fn(&Kind) -> bool,
    ordered: impl Fn(&opendc_data::Id) -> bool,
) -> bool {
    game.plant().gear().any(|(_, g)| owned(&g.kind))
        || game
            .shop()
            .orders()
            .iter()
            .flat_map(|o| &o.lines)
            .any(|l| matches!(&l.goods, Goods::Part { part, .. } if ordered(part)))
}

fn installed(game: &GameState, kind: impl Fn(&Kind) -> bool) -> bool {
    game.plant()
        .gear()
        .any(|(_, g)| kind(&g.kind) && g.installed && g.place != Place::Store)
}

#[derive(Clone, Copy, Debug, Default)]
pub struct TutorialState {
    /// Whether it is being followed.
    pub active: bool,
    /// The first step not yet taken.
    reached: usize,
    /// The step in the window, which can be an earlier one looked back at.
    shown: usize,
}

impl TutorialState {
    pub fn begin() -> Self {
        Self {
            active: true,
            ..Self::default()
        }
    }

    pub(super) fn go(&mut self, to: usize) {
        self.shown = to.min(Step::ALL.len() - 1);
        self.reached = self.reached.max(self.shown);
    }

    /// Ticks off what the game shows to be done.
    pub fn follow(&mut self, world: &World<'_>) {
        while self.active && self.reached + 1 < Step::ALL.len() {
            if !Step::ALL[self.reached].done(world) {
                return;
            }
            let was_there = self.shown == self.reached;
            self.reached += 1;
            if was_there {
                self.shown = self.reached;
            }
        }
    }

    pub fn current(&self) -> Step {
        Step::ALL[self.reached]
    }
}

impl Hud {
    /// The line for the status bar while the tutorial is being followed.
    pub(super) fn tutorial_line(&self) -> Option<String> {
        let state = &self.tutorial;
        let step = state.current();
        (state.active && step != Step::Done).then(|| {
            let number = state.reached.to_string();
            let count = (Step::ALL.len() - 2).to_string();
            let name = self
                .strings
                .get(&format!("ui.tutorial.{}.title", step.key()));
            let tutorial = self.keybinds.keys.label(KeyAction::Tutorial);
            if state.reached == 0 {
                fill(&self.strings, "ui.tutorial.status_start", &[&tutorial])
            } else {
                let values = [&number, &count, &name, &tutorial];
                fill(
                    &self.strings,
                    "ui.tutorial.status",
                    &values.map(String::as_str),
                )
            }
        })
    }

    /// The text of a step, naming the keys bound now.
    pub(super) fn tutorial_body(&self, step: Step) -> String {
        // The last step speaks of saving, which the demo does not have.
        let key = if self.demo && step == Step::Done {
            "ui.tutorial.done.body_demo".to_owned()
        } else {
            format!("ui.tutorial.{}.body", step.key())
        };
        let keys = &self.keybinds.keys;
        let labels: Vec<String> = step.keys().iter().map(|a| keys.label(*a)).collect();
        let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
        // Text that still names the usual keys in brackets is put right too.
        keys.relabel(&fill(&self.strings, &key, &labels))
    }

    pub(super) fn tutorial_window(&mut self, pass: &mut Pass<'_>, actions: &mut Vec<Action>) {
        let strings = &self.strings;
        let title = strings.get("ui.window.tutorial");
        let area = pass.window(Screen::Tutorial.id(), &title, theme::TITLE_GREEN);
        let step = Step::ALL[self.tutorial.shown];
        let body = self.tutorial_body(step);
        let state = &mut self.tutorial;

        let name = strings.get(&format!("ui.tutorial.{}.title", step.key()));
        let heading = if matches!(step, Step::Welcome | Step::Done) {
            name
        } else {
            format!("{}. {name}", state.shown)
        };
        pass.text(area.x + 2, area.y + 1, &heading, theme::HEADING);
        if state.shown < state.reached {
            let done = strings.get("ui.tutorial.done_mark");
            let width = pass.font().width(&done);
            pass.text(area.right() - width - 2, area.y + 1, &done, theme::MONEY);
        }

        let foot = area.bottom() - 2 * BUTTON - 2;
        let mut y = area.y + Font::LINE + 4;
        for paragraph in body.split('\n') {
            for line in pass.font().wrap(paragraph, area.w - 4) {
                if y + Font::LINE <= foot {
                    pass.text(area.x + 2, y, &line, theme::TEXT);
                    y += Font::LINE;
                }
            }
            y += 3;
        }

        let third = (area.w - 4) / 3;
        let at = |column: i32, row: i32| {
            Rect::new(
                area.x + column * (third + 2),
                foot + row * (BUTTON + 2),
                third,
                BUTTON,
            )
        };
        let press = |pass: &mut Pass<'_>, number, rect, key: &str| {
            let label = strings.get(key);
            pass.button(WidgetId("tutorial.button", number), rect, &label, false, "")
        };
        if let Some(screen) = step.window() {
            let wide = Rect::new(area.x, foot, area.w, BUTTON);
            if press(pass, 0, wide, "ui.tutorial.open") {
                actions.push(Action::Open(screen));
            }
        }
        if state.shown > 0 && press(pass, 1, at(0, 1), "ui.tutorial.back") {
            state.shown -= 1;
        }
        if step == Step::Done {
            if press(pass, 2, at(2, 1), "ui.tutorial.finish") {
                state.active = false;
                actions.push(Action::Close(Screen::Tutorial));
            }
        } else {
            let key = match step {
                Step::Welcome => "ui.tutorial.begin",
                _ if state.shown < state.reached => "ui.tutorial.next",
                _ => "ui.tutorial.skip",
            };
            if press(pass, 3, at(2, 1), key) {
                state.go(state.shown + 1);
            }
            if press(pass, 4, at(1, 1), "ui.tutorial.end") {
                state.active = false;
                actions.push(Action::Close(Screen::Tutorial));
            }
        }
    }
}
