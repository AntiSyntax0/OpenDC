//! The power window: the electrical panels with their circuits and loads, and
//! the chain that feeds them.

mod cables;
mod chain;
mod upkeep;

pub use cables::cable_state;
pub use chain::unit_state;
pub use upkeep::{care_controls, care_state, is_cooling};

use opendc_data::Id;
use opendc_sim::Command;
use opendc_sim::Complexity;
use opendc_sim::plant::{
    CircuitLoad, End, Kind, LONG_PERCENT, LinkSpec, Place, PowerFlow, STRAIN_MINUTES, Task,
};
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::column::Column;
use super::rack::cabling;
use super::rack::context::amps;
use super::servers::{action_button, row_colors, tall_row};
use super::words::{fill, name_of};
use super::{Action, Hud, Screen, World};
use crate::catalog::money;
use crate::gear::{label, label_of, tech_status, wait_label};
use crate::tools::Tool;

/// The width of the side that shows the panel as it is.
const LEFT: i32 = 372;
const ROW: i32 = 22;
const BUTTON: i32 = 16;
const CIRCUITS: WidgetId = WidgetId("power.circuits", 0);
const BREAKERS: WidgetId = WidgetId("power.breakers", 0);
const STRIPS: WidgetId = WidgetId("power.strips", 0);
const FEED: &str = "base:cable/feed";

const BAR_GOOD: opendc_render::Rgba = [70, 140, 60, 255];
const BAR_HIGH: opendc_render::Rgba = [200, 150, 30, 255];
const BAR_OVER: opendc_render::Rgba = [180, 40, 30, 255];

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Tab {
    #[default]
    Panels,
    Chain,
    Upkeep,
    Cables,
}

#[derive(Default)]
pub struct PowerState {
    /// The chosen circuit, by its cable.
    circuit: Option<u32>,
    /// What is picked for a new circuit.
    breaker: Option<Id>,
    strip: Option<u32>,
    tab: Tab,
    /// The gear chosen in the upkeep list,
    care: Option<u32>,
    /// the cable chosen in the cable list, and whose cables it shows.
    cable: Option<u32>,
    cables_of: Option<u32>,
    /// The place in the panel picked for a new circuit, at the expert level.
    slot: Option<u8>,
    /// The panel showing.
    panel: Option<u32>,
    /// What is chosen in the diagram of the chain, a panel or a unit,
    unit: Option<u32>,
    /// the input a source is being picked for, and the source picked.
    picking: Option<u8>,
    source: Option<End>,
    /// Which pair of panels the diagram shows.
    page: usize,
}

impl PowerState {
    /// Shows one circuit, by its cable.
    pub fn show_circuit(&mut self, link: u32) {
        self.circuit = Some(link);
        self.panel = None;
        self.tab = Tab::Panels;
    }

    pub fn show_panel(&mut self, panel: u32) {
        self.panel = Some(panel);
        self.tab = Tab::Panels;
    }

    /// Shows the upkeep of a piece of gear.
    pub fn show_care(&mut self, gear: u32) {
        self.care = Some(gear);
        self.tab = Tab::Upkeep;
    }

    /// Shows the cables, all of them or those of one piece of equipment, with
    /// one chosen if asked.
    pub fn show_cables(&mut self, of: Option<u32>, cable: Option<u32>) {
        self.cables_of = of;
        self.cable = cable;
        self.tab = Tab::Cables;
    }

    #[cfg(test)]
    pub fn pick_input(&mut self, input: u8) {
        self.picking = Some(input);
        self.source = Some(End::Utility { hookup: 1 });
    }

    /// Shows a panel or a unit in the diagram of the chain.
    pub fn show_unit(&mut self, gear: u32) {
        self.unit = Some(gear);
        self.picking = None;
        self.tab = Tab::Chain;
    }
}

/// A load against a rating, with a mark where continuous load should stop.
fn bar(pass: &mut Pass<'_>, rect: Rect, current: u32, rating: u32, continuous: u16) {
    pass.bevel(rect, theme::WELL, false);
    let inner = rect.inset(1);
    let rating = u64::from(rating.max(1));
    let percent = u64::from(current) * 100 / rating;
    let color = if percent > 100 {
        BAR_OVER
    } else if percent > u64::from(continuous) {
        BAR_HIGH
    } else {
        BAR_GOOD
    };
    let width = (u64::from(current) * inner.w as u64 / rating).min(inner.w as u64) as i32;
    pass.fill(Rect::new(inner.x, inner.y, width, inner.h), color);
    let mark = inner.x + inner.w * i32::from(continuous) / 100;
    pass.fill(Rect::new(mark, inner.y, 1, inner.h), theme::OUTLINE);
}

/// A place in a panel and the phases it is on.
fn slot_name(strings: &crate::strings::Strings, slot: u8, poles: u8) -> String {
    let phases: Vec<String> = (0..poles)
        .map(|pole| ((u16::from(slot) + u16::from(pole)) % 3 + 1).to_string())
        .collect();
    let first = u16::from(slot) + 1;
    fill(
        strings,
        "ui.power.slot",
        &[&first.to_string(), &phases.join("+")],
    )
}

/// The free places for a circuit's breaker just before and just after where
/// it is.
fn neighbouring_slots(world: &World<'_>, panel: u32, circuit: u32) -> [Option<u8>; 2] {
    let (registry, plant) = (world.registry, world.game.plant());
    let none = [None; 2];
    let Some(link) = plant.link(circuit) else {
        return none;
    };
    let End::Breaker { slot: at, .. } = link.a else {
        return none;
    };
    let poles = link
        .breaker
        .as_ref()
        .and_then(|b| registry.breaker.get(b))
        .map_or(1, |b| b.spec.item.poles);
    let slots = match plant.item(panel).map(|g| &g.kind) {
        Some(Kind::Panel(part)) => registry.panel.get(part).map_or(0, |p| p.spec.item.slots),
        _ => return none,
    };
    let taken = plant.pole_spaces(registry, panel);
    let free = |s: &u8| {
        (*s..s.saturating_add(poles)).all(|space| taken.get(&space).is_none_or(|&by| by == circuit))
    };
    let last = slots.saturating_sub(poles.saturating_sub(1));
    [
        (0..at).rev().find(free),
        (at.saturating_add(1)..last).find(free),
    ]
}

struct Circuit {
    link: u32,
    title: String,
    under: String,
    right: String,
    warn: bool,
}

impl Hud {
    pub(super) fn power_window(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        actions: &mut Vec<Action>,
    ) {
        let title = self.strings.get("ui.window.power");
        let area = pass.window(Screen::Power.id(), &title, theme::TITLE_GREEN);
        let plant = world.game.plant();
        let panels: Vec<u32> = plant
            .gear()
            .filter(|(_, g)| {
                matches!(g.kind, Kind::Panel(_)) && matches!(g.place, Place::Wall { .. })
            })
            .map(|(id, _)| id)
            .collect();
        let tabs = [
            (Tab::Panels, "ui.power.tab.panels"),
            (Tab::Chain, "ui.power.tab.chain"),
            (Tab::Upkeep, "ui.power.tab.upkeep"),
            (Tab::Cables, "ui.power.tab.cables"),
        ];
        for (i, (tab, key)) in tabs.into_iter().enumerate() {
            let rect = Rect::new(area.x + i as i32 * 78, area.y, 76, BUTTON);
            let text = self.strings.get(key);
            let id = WidgetId("power.tab", i as u32);
            if pass.button(id, rect, &text, self.power.tab == tab, "") {
                self.power.tab = tab;
                // The tab on its own shows every cable.
                self.power.cables_of = None;
            }
        }
        let tab_row = area.y;
        let area = Rect::new(area.x, area.y + BUTTON + 3, area.w, area.h - BUTTON - 3);
        match self.power.tab {
            Tab::Panels => {}
            Tab::Chain => return self.chain_view(pass, world, area, actions),
            Tab::Upkeep => return self.upkeep_view(pass, world, area, actions),
            Tab::Cables => return self.cables_view(pass, world, area, actions),
        }
        // The circuit asked for decides the panel, if none is chosen.
        let of_circuit = self
            .power
            .circuit
            .and_then(|c| plant.link(c))
            .and_then(|l| match l.a {
                End::Breaker { panel, .. } => Some(panel),
                _ => None,
            });
        let panel = self
            .power
            .panel
            .or(of_circuit)
            .filter(|p| panels.contains(p))
            .or_else(|| panels.first().copied());
        let Some(panel) = panel else {
            let mut column = Column::new(Rect::new(area.x + 2, area.y + 2, area.w - 4, area.h - 4));
            column.text(pass, &self.strings.get("ui.power.no_panel"), theme::TEXT);
            return;
        };
        self.power.panel = Some(panel);
        if panels.len() > 1 {
            for (i, &other) in panels.iter().take(5).enumerate() {
                let rect = Rect::new(area.x + 316 + i as i32 * 62, tab_row, 60, BUTTON);
                let text = label_of(&self.strings, world.game, other);
                let id = WidgetId("power.panel", other);
                if pass.button(id, rect, &text, other == panel, "") {
                    self.power.panel = Some(other);
                    self.power.circuit = None;
                }
            }
        }
        let flow = world.game.power_flow(world.registry);
        let left = Rect::new(area.x, area.y, LEFT, area.h);
        self.panel_side(pass, world, left, panel, &flow, actions);
        let x = left.right() + 6;
        let right = Rect::new(x, area.y, area.right() - x, area.h);
        self.new_circuit(pass, world, right, panel, actions);
    }

    /// The main breaker, the phases and the circuits.
    fn panel_side(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        panel: u32,
        flow: &PowerFlow,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let (registry, plant) = (world.registry, world.game.plant());
        let Some(gear) = plant.item(panel) else {
            return;
        };
        let Kind::Panel(part) = &gear.kind else {
            return;
        };
        let region = registry.region.get(plant.region());
        let continuous = region.map_or(80, |r| r.spec.continuous_percent);
        let heading = pass.font().fit(name_of(registry, part), area.w - 118);
        pass.text(area.x + 2, area.y + 2, &heading, theme::HEADING);
        let rect = Rect::new(area.right() - 110, area.y + 1, 110, BUTTON);
        // Level with the panel's state, which is short.
        let why = Rect::new(rect.x - 56, area.y + 20, 53, BUTTON);
        let text = strings.get("ui.why.button");
        let tip = strings.get("ui.why.tip");
        let asked = pass.button(WidgetId("power.why", 0), why, &text, false, &tip);
        let text = strings.get("ui.move.panel");
        let tip = strings.get("ui.move.panel_tip");
        if pass.button(WidgetId("power.move", 0), rect, &text, false, &tip) {
            let tool = Tool::Move {
                gear: panel,
                wall: true,
            };
            actions.push(Action::PickTool(Some(tool)));
            actions.push(Action::Close(Screen::Power));
        }
        let volts = region.map_or_else(String::new, |r| {
            fill(
                strings,
                "ui.power.mains",
                &[
                    &r.name,
                    &r.spec.phase_volts.to_string(),
                    &r.spec.line_volts.to_string(),
                    &r.spec.hertz.to_string(),
                ],
            )
        });
        pass.text(area.x + 2, area.y + 12, &volts, theme::TEXT_SOFT);
        if asked {
            self.ask_why(panel, actions);
        }
        let strings = &self.strings;

        let load = flow.panel(panel).copied();
        let state = if !gear.installed {
            match plant.waits_for(world.game.campus(), Task::Install(panel)) {
                Some(wait) => wait_label(strings, wait),
                None => strings.get("ui.state.queued"),
            }
        } else if gear.main.tripped {
            strings.get("ui.power.main_tripped")
        } else if load.is_some_and(|l| l.live) {
            strings.get("ui.power.live")
        } else {
            strings.get("ui.power.no_utility")
        };
        let color = if gear.installed && load.is_some_and(|l| l.live) {
            theme::MONEY
        } else {
            theme::WARNING
        };
        pass.text(area.x + 2, area.y + 23, &state, color);
        if world.game.level_of(opendc_sim::Skill::Power) == Complexity::Expert
            && let Some(load) = load.filter(|l| l.live && l.unbalanced())
        {
            let percent = load.imbalance_percent().to_string();
            let text = strings.with("ui.power.unbalanced", &percent);
            let x = area.x + 10 + pass.font().width(&state);
            let room = area.right() - 170 - x;
            let text = pass.font().fit(&text, room.max(0));
            pass.text(x, area.y + 23, &text, theme::WARNING);
        }
        if gear.main.tripped {
            let rect = Rect::new(area.right() - 110, area.y + 19, 110, BUTTON);
            let text = strings.get("ui.power.reset_main");
            if pass.button(WidgetId("power.reset_main", 0), rect, &text, false, "") {
                actions.push(Action::Issue(Command::ResetMain { panel }));
            }
        }

        // One bar to a phase.
        let mut y = area.y + 37;
        if let Some(load) = load {
            for (i, &current) in load.phase_ma.iter().enumerate() {
                let name = strings.with("ui.power.phase", &(i + 1).to_string());
                pass.text(area.x + 2, y + 1, &name, theme::TEXT);
                let rect = Rect::new(area.x + 52, y, area.w - 150, 9);
                bar(pass, rect, current, load.rating_ma, continuous);
                let text = fill(
                    strings,
                    "ui.state.amps",
                    &[&amps(current), &amps(load.rating_ma)],
                );
                pass.text(rect.right() + 5, y + 1, &text, theme::TEXT);
                y += 11;
            }
        }
        y = area.y + 73;

        let expert = world.game.level_of(opendc_sim::Skill::Power) == Complexity::Expert;
        let circuits: Vec<Circuit> = plant
            .links()
            .filter_map(|(number, link)| {
                let (End::Breaker { panel: on, slot }, End::Input { pdu }) = (link.a, link.b)
                else {
                    return None;
                };
                if on != panel {
                    return None;
                }
                let breaker = link.breaker.as_ref()?;
                let poles = registry
                    .breaker
                    .get(breaker)
                    .map_or(1, |b| b.spec.item.poles);
                let first = u16::from(slot) + 1;
                let slots = if poles > 1 {
                    format!("{first}-{}", first + u16::from(poles) - 1)
                } else {
                    first.to_string()
                };
                let mut strip = label_of(strings, world.game, pdu);
                if let Some(rack) = plant.rack_of(pdu) {
                    strip = format!("{strip}, {}", label_of(strings, world.game, rack));
                }
                let title = format!("{slots}: {} > {strip}", name_of(registry, breaker));
                // A fan or unit has its circuit to itself, and no strip.
                let cooler = flow.coolers.get(&pdu).map(|c| CircuitLoad {
                    feed: c.feed,
                    live: c.live,
                    watts: c.watts,
                    phase_ma: [c.current_ma, 0, 0],
                    rating_ma: c.rating_ma,
                    strip_ma: c.rating_ma,
                    ..CircuitLoad::default()
                });
                let circuit = flow.circuits.get(&pdu).or(cooler.as_ref());
                let mut warn = false;
                let under = if !link.installed {
                    match plant.waits_for(world.game.campus(), Task::Cable(number)) {
                        Some(wait) => wait_label(strings, wait),
                        None => strings.get("ui.state.queued"),
                    }
                } else if !expert && link.fault.is_some() {
                    warn = true;
                    strings.get("ui.cables.failed")
                } else if link.trip.tripped {
                    warn = true;
                    strings.get("ui.state.tripped")
                } else if !link.on {
                    strings.get("ui.state.off")
                } else if plant.item(pdu).is_some_and(|g| g.main.tripped) {
                    warn = true;
                    strings.get("ui.state.strip_tripped")
                } else {
                    let current = circuit.map_or(0, |c| c.peak_ma());
                    let rating = circuit.map_or(1, |c| c.rating_ma.max(1));
                    let percent = u64::from(current) * 100 / u64::from(rating);
                    let strain = link
                        .trip
                        .strain
                        .max(plant.item(pdu).map_or(0, |g| g.main.strain));
                    if expert
                        && circuit.is_some_and(|c| c.live)
                        && (percent > LONG_PERCENT
                            || circuit.is_some_and(|c| {
                                u64::from(c.peak_ma()) * 100 > u64::from(c.strip_ma) * LONG_PERCENT
                            }))
                    {
                        warn = true;
                        let left = u64::from(STRAIN_MINUTES.saturating_sub(strain));
                        strings.with(
                            "ui.power.straining",
                            &crate::hud::servers::words::duration(strings, left),
                        )
                    } else if percent > 100 {
                        warn = true;
                        strings.get("ui.power.overloaded")
                    } else if percent > u64::from(continuous) {
                        warn = true;
                        strings.with("ui.power.over_continuous", &continuous.to_string())
                    } else if circuit.is_some_and(|c| c.live) {
                        strings.get("ui.state.on")
                    } else {
                        strings.get("ui.state.feed_dead")
                    }
                };
                let right = circuit
                    .filter(|_| link.installed)
                    .map_or_else(String::new, |c| {
                        fill(
                            strings,
                            "ui.state.amps",
                            &[&amps(c.peak_ma()), &amps(c.rating_ma)],
                        )
                    });
                Some(Circuit {
                    link: number,
                    title,
                    under,
                    right,
                    warn,
                })
            })
            .collect();

        let title = strings.with("ui.power.circuits", &circuits.len().to_string());
        pass.text(area.x + 2, y, &title, theme::HEADING);
        let list = Rect::new(area.x, y + 10, area.w, area.bottom() - y - 10 - BUTTON - 3);
        let chosen = self
            .power
            .circuit
            .and_then(|c| circuits.iter().position(|x| x.link == c));
        let clicked = pass.list(
            CIRCUITS,
            list,
            ROW,
            circuits.len(),
            Some(chosen.unwrap_or(usize::MAX)),
            |pass, i, row, _| {
                let circuit = &circuits[i];
                let mut colors = row_colors(chosen == Some(i));
                if circuit.warn && chosen != Some(i) {
                    colors[1] = theme::WARNING;
                }
                tall_row(
                    pass,
                    row,
                    colors,
                    [&circuit.title, &circuit.right],
                    &circuit.under,
                );
            },
        );
        if let Some(index) = clicked {
            self.power.circuit = Some(circuits[index].link);
        }
        let y = list.bottom() + 3;
        let Some(link) = self
            .power
            .circuit
            .and_then(|c| plant.link(c).map(|l| (c, l)))
        else {
            let text = tech_status(strings, world.game)
                .unwrap_or_else(|| strings.get("ui.power.pick_circuit"));
            let text = pass.font().fit(&text, area.w - 4);
            pass.text(area.x + 2, y + 4, &text, theme::TEXT_SOFT);
            return;
        };
        let (number, link) = link;
        // At the expert level the breaker can be moved to other places.
        let moves = if expert {
            neighbouring_slots(world, panel, number)
        } else {
            [None; 2]
        };
        let third = if expert { area.w / 5 } else { area.w / 3 };
        if expert {
            let keys = ["ui.power.move_up", "ui.power.move_down"];
            for (i, (slot, key)) in moves.into_iter().zip(keys).enumerate() {
                let rect = Rect::new(area.x + (3 + i as i32) * third, y, third - 2, BUTTON);
                let id = WidgetId("power.slot_move", i as u32);
                let tip = strings.get("ui.power.move_tip");
                if action_button(pass, id, rect, &strings.get(key), slot.is_some(), &tip)
                    && let Some(slot) = slot
                {
                    actions.push(Action::Issue(Command::MoveCircuit { link: number, slot }));
                }
            }
        }
        let place = |i: i32| Rect::new(area.x + i * third, y, third - 2, BUTTON);
        let key = if link.on {
            "ui.power.switch_off"
        } else {
            "ui.power.switch_on"
        };
        let command = Command::SwitchBreaker {
            link: number,
            on: !link.on,
        };
        if pass.button(
            WidgetId("power.switch", 0),
            place(0),
            &strings.get(key),
            false,
            "",
        ) {
            actions.push(Action::Issue(command));
        }
        // A strip with a breaker of its own may be what went.
        let strip = match link.b {
            End::Input { pdu } if plant.item(pdu).is_some_and(|g| g.main.tripped) => Some(pdu),
            _ => None,
        };
        let (key, command) = match strip {
            Some(panel) => ("ui.power.reset_strip", Command::ResetMain { panel }),
            None => ("ui.power.reset", Command::ResetBreaker { link: number }),
        };
        let text = strings.get(key);
        let id = WidgetId("power.reset", 0);
        let tripped = link.trip.tripped || strip.is_some();
        if action_button(pass, id, place(1), &text, tripped, "") {
            actions.push(Action::Issue(command));
        }
        let text = strings.get(if expert {
            "ui.power.remove_short"
        } else {
            "ui.power.remove"
        });
        if pass.button(WidgetId("power.remove", 0), place(2), &text, false, "") {
            actions.push(Action::Issue(Command::Disconnect {
                links: vec![number],
            }));
            self.power.circuit = None;
        }
    }

    /// Picking a breaker and a power strip for it to feed.
    fn new_circuit(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        panel: u32,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let (registry, plant) = (world.registry, world.game.plant());
        pass.text(
            area.x + 2,
            area.y + 2,
            &strings.get("ui.power.add"),
            theme::HEADING,
        );
        // Strips that stand somewhere and have no feed yet.
        let strips: Vec<(u32, &Id)> = plant
            .gear()
            .filter(|(id, g)| {
                g.place != Place::Store && plant.link_at(End::Input { pdu: *id }).is_none()
            })
            .filter_map(|(id, g)| match &g.kind {
                Kind::Pdu(part) => Some((id, part)),
                _ => None,
            })
            .collect();
        if strips.is_empty() {
            let mut column = Column::new(Rect::new(area.x, area.y + 14, area.w, area.h - 14));
            column.text(pass, &strings.get("ui.power.no_strips"), theme::TEXT_SOFT);
            return;
        }
        let strip = self
            .power
            .strip
            .and_then(|s| strips.iter().position(|x| x.0 == s))
            .unwrap_or(0);
        pass.text(
            area.x + 2,
            area.y + 13,
            &strings.get("ui.power.strip"),
            theme::TEXT,
        );
        let list = Rect::new(area.x, area.y + 23, area.w, 4 * 12 + 2);
        let clicked = pass.list(
            STRIPS,
            list,
            12,
            strips.len(),
            Some(strip),
            |pass, i, row, _| {
                let (id, part) = strips[i];
                let mut text = plant
                    .item(id)
                    .map_or_else(String::new, |g| label(strings, g));
                if let Some(rack) = plant.rack_of(id) {
                    text = format!("{text}, {}", label_of(strings, world.game, rack));
                }
                text = format!("{text}: {}", name_of(registry, part));
                let text = pass.font().fit(&text, row.w - 6);
                let color = row_colors(i == strip)[0];
                pass.text(row.x + 3, row.y + 3, &text, color);
            },
        );
        let strip = clicked.unwrap_or(strip);
        let (pdu, part) = strips[strip];
        self.power.strip = Some(pdu);

        // The breakers made for this region that suit the strip, largest
        // first.
        let spec = registry.pdu.get(part).map(|p| &p.spec.item);
        let mut breakers: Vec<(&Id, u16)> = registry
            .breaker
            .iter()
            .filter(|(_, b)| {
                let item = &b.spec.item;
                item.regions.contains(plant.region())
                    && spec.is_some_and(|s| item.poles == s.poles && item.amps <= s.amps)
            })
            .map(|(id, b)| (id, b.spec.item.amps))
            .collect();
        breakers.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        let top = list.bottom() + 4;
        pass.text(
            area.x + 2,
            top,
            &strings.get("ui.power.breaker"),
            theme::TEXT,
        );
        let list = Rect::new(area.x, top + 10, area.w, 3 * 12 + 2);
        let breaker = self
            .power
            .breaker
            .as_ref()
            .and_then(|b| breakers.iter().position(|x| x.0 == b))
            .unwrap_or(0);
        let clicked = pass.list(
            BREAKERS,
            list,
            12,
            breakers.len(),
            Some(breaker),
            |pass, i, row, _| {
                let id = breakers[i].0;
                let color = row_colors(i == breaker)[0];
                let price = registry.listing(id).map_or_else(String::new, |l| {
                    money(
                        world
                            .game
                            .shop()
                            .charged(opendc_sim::Money::from_units(l.price)),
                    )
                });
                let w = pass.font().width(&price);
                let name = pass.font().fit(name_of(registry, id), row.w - w - 12);
                pass.text(row.x + 3, row.y + 3, &name, color);
                pass.text(row.right() - w - 3, row.y + 3, &price, color);
            },
        );
        let breaker = clicked.unwrap_or(breaker);
        let Some(&(breaker, _)) = breakers.get(breaker) else {
            return;
        };
        self.power.breaker = Some(breaker.clone());

        let mut column = Column::new(Rect::new(
            area.x,
            list.bottom() + 4,
            area.w,
            area.bottom() - list.bottom() - 4,
        ));
        // Below the expert level the place that best balances the phases is
        // taken. At the expert level the player picks it.
        let Some(board) = plant.item(panel).and_then(|g| match &g.kind {
            Kind::Panel(part) => registry.panel.get(part).map(|p| &p.spec.item),
            _ => None,
        }) else {
            return;
        };
        let poles = registry
            .breaker
            .get(breaker)
            .map_or(1, |b| b.spec.item.poles);
        let slot = if world.game.level_of(opendc_sim::Skill::Power) == Complexity::Expert {
            let taken = plant.pole_spaces(registry, panel);
            let free: Vec<u8> = (0..board.slots.saturating_sub(poles - 1))
                .filter(|&s| (s..s + poles).all(|space| !taken.contains_key(&space)))
                .collect();
            let at = self
                .power
                .slot
                .and_then(|s| free.iter().position(|&f| f == s))
                .unwrap_or(0);
            match free.get(at) {
                Some(&slot) => {
                    let rect = column.rest(0);
                    let side = |x| Rect::new(x, rect.y, 18, BUTTON);
                    let before = side(rect.x);
                    let after = side(rect.right() - 18);
                    if pass.button(WidgetId("power.slot", 0), before, "<", false, "") {
                        self.power.slot = Some(free[(at + free.len() - 1) % free.len()]);
                    }
                    if pass.button(WidgetId("power.slot", 1), after, ">", false, "") {
                        self.power.slot = Some(free[(at + 1) % free.len()]);
                    }
                    let text = slot_name(strings, slot, poles);
                    let x = rect.x + (rect.w - pass.font().width(&text)) / 2;
                    pass.text(x, rect.y + 5, &text, theme::TEXT);
                    column.y += BUTTON + 2;
                    slot
                }
                None => board.slots,
            }
        } else {
            plant
                .balanced_slot(registry, panel, poles)
                .unwrap_or(board.slots)
        };
        let mut spec = LinkSpec::new(
            End::Breaker { panel, slot },
            End::Input { pdu },
            FEED.parse().expect("a valid ID"),
        );
        spec.breaker = Some(breaker.clone());
        let command = Command::Connect {
            links: vec![spec.clone()],
        };
        let quote = world.game.quote(registry, &command);
        let run = strings.with("ui.power.run", &money(quote.cost));
        let id = WidgetId("power.run", 0);
        if column.button(pass, id, &run, quote.error.is_none(), "") {
            actions.push(Action::Issue(command));
        }
        if let Some(error) = quote.error {
            column.text(pass, &strings.get(error.key()), theme::WARNING);
            let trouble =
                cabling::route_trouble(registry, strings, world.game, spec.a, spec.b, &[]);
            if let Some((text, _)) = trouble {
                column.text(pass, &text, theme::WARNING);
            }
        }
    }
}
