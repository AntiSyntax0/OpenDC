//! The power chain as a one-line diagram, with what feeds what, and the fuel.

use opendc_data::defs::{PowerUnit, Service, UnitRole};
use opendc_sim::plant::{End, Kind, LinkSpec, Place, Plant, PowerFlow, UnitLoad};
use opendc_sim::{Command, Complexity};
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::super::column::Column;
use super::super::rack::cabling;
use super::super::servers::{action_button, row_colors};
use super::super::words::{fill, name_of};
use super::super::{Action, Hud, Screen, World};
use super::{BAR_GOOD, BAR_HIGH, BAR_OVER};
use crate::catalog::money;
use crate::gear::{end_label, label_of, wait_label};
use crate::strings::Strings;
use crate::tools::Tool;

/// The width of the side with the diagram.
const DIAGRAM: i32 = 396;
const BOX: i32 = 26;
const GAP: i32 = 9;
const BUTTON: i32 = 16;
const FUEL_HEIGHT: i32 = 84;
const SOURCES: WidgetId = WidgetId("power.sources", 0);
const FEEDER: &str = "base:cable/feeder";
/// The litres of the smaller delivery on offer.
const SOME_FUEL: u32 = 500;
/// The levels an automatic top-up can be set to, in percent.
const TOP_UPS: [Option<u8>; 4] = [None, Some(25), Some(50), Some(75)];

const LIVE: opendc_render::Rgba = [70, 170, 70, 255];
const DEAD: opendc_render::Rgba = [90, 90, 96, 255];

/// One box of the diagram.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Node {
    /// A panel or a unit.
    Gear(u32),
    /// One power line.
    Line(u32),
    /// Whatever the power lines bring, for an input with no feeder.
    AllLines,
}

/// The role of a unit, or `None` for a panel.
fn role_of(world: &World<'_>, id: u32) -> Option<UnitRole> {
    let gear = world.game.plant().item(id)?;
    Plant::unit_of(world.registry, gear).map(|u| u.role)
}

fn spec_of<'a>(world: &'a World<'_>, id: u32) -> Option<&'a PowerUnit> {
    Plant::unit_of(world.registry, world.game.plant().item(id)?)
}

/// How many inputs a panel or a unit has.
fn inputs(role: Option<UnitRole>) -> u8 {
    match role {
        None | Some(UnitRole::Transformer) => 1,
        Some(UnitRole::TransferSwitch | UnitRole::Ups) => 2,
        Some(UnitRole::BatteryCabinet | UnitRole::Generator | UnitRole::FuelTank) => 0,
    }
}

/// Whether a source is the kind of thing an input takes. The simulation has
/// the last word.
fn fits(world: &World<'_>, target: u32, input: u8, source: End) -> bool {
    let role = role_of(world, target);
    let rank = |role| match role {
        Some(UnitRole::Transformer) => 0,
        Some(UnitRole::TransferSwitch) => 1,
        Some(UnitRole::Ups) => 2,
        _ => 3,
    };
    let batteries = role == Some(UnitRole::Ups) && input == 1;
    match source {
        End::Utility { .. } => !batteries,
        End::PowerOut { gear } if gear != target => match role_of(world, gear) {
            Some(UnitRole::BatteryCabinet) => batteries,
            Some(UnitRole::Generator) => role == Some(UnitRole::TransferSwitch),
            from @ Some(UnitRole::Transformer | UnitRole::TransferSwitch | UnitRole::Ups) => {
                !batteries && rank(from) < rank(role)
            }
            _ => false,
        },
        _ => false,
    }
}

/// What feeds a panel's or unit's main input, from the panel up.
fn spine(world: &World<'_>, panel: u32) -> Vec<Node> {
    let plant = world.game.plant();
    let mut found = vec![Node::Gear(panel)];
    let mut at = panel;
    while found.len() < 6 {
        match plant.link_at(End::PowerIn { gear: at, input: 0 }) {
            Some((_, link)) => match link.a {
                End::PowerOut { gear } => {
                    found.push(Node::Gear(gear));
                    at = gear;
                }
                End::Utility { hookup } => {
                    found.push(Node::Line(hookup));
                    break;
                }
                _ => break,
            },
            None => {
                found.push(Node::AllLines);
                break;
            }
        }
    }
    found
}

fn percent(part: u64, whole: u64) -> u64 {
    part * 100 / whole.max(1)
}

fn kilowatts(watts: u32) -> String {
    let tenths = (watts + 50) / 100;
    format!("{}.{}", tenths / 10, tenths % 10)
}

/// How a unit stands, in a few words.
pub fn unit_state(strings: &Strings, world: &World<'_>, id: u32, load: &UnitLoad) -> String {
    let plant = world.game.plant();
    let Some(gear) = plant.item(id) else {
        return String::new();
    };
    if gear.main.tripped {
        return strings.get("ui.unit.tripped");
    }
    let Some(role) = role_of(world, id) else {
        return String::new();
    };
    let carried = [kilowatts(load.watts), kilowatts(load.rating_w)];
    let carrying = |key: &str| fill(strings, key, &[&carried[0], &carried[1]]);
    match role {
        UnitRole::Transformer | UnitRole::TransferSwitch if !load.live => {
            strings.get("ui.unit.dead")
        }
        UnitRole::TransferSwitch if gear.energy.standby => carrying("ui.unit.on_standby"),
        UnitRole::Transformer | UnitRole::TransferSwitch => carrying("ui.unit.load"),
        UnitRole::Ups => {
            let charge = percent(load.charge, load.capacity).to_string();
            if load.on_battery {
                strings.with("ui.unit.on_battery", &charge)
            } else if load.live {
                fill(strings, "ui.unit.ups", &[&carried[0], &charge])
            } else {
                strings.get("ui.unit.dead")
            }
        }
        UnitRole::Generator => {
            use opendc_sim::plant::Engine;
            match gear.energy.engine {
                _ if plant.fuel().level_ml == 0 => strings.get("ui.unit.no_fuel"),
                Engine::Off => strings.get("ui.unit.standing_by"),
                Engine::Starting(_) => strings.get("ui.unit.starting"),
                Engine::Running(_) if load.watts > 0 => carrying("ui.unit.running"),
                Engine::Running(_) => strings.get("ui.unit.cooling"),
            }
        }
        UnitRole::BatteryCabinet => strings.get("ui.unit.cabinet"),
        UnitRole::FuelTank => strings.get("ui.unit.tank"),
    }
}

/// A node's second line, whether power comes out of it, and whether it wants
/// attention.
fn node_state(
    strings: &Strings,
    world: &World<'_>,
    flow: &PowerFlow,
    node: Node,
) -> (String, bool, bool) {
    let campus = world.game.campus();
    let plant = world.game.plant();
    match node {
        Node::AllLines => {
            let live = campus.capacity(Service::Power) > 0;
            let key = if live {
                "ui.chain.line_on"
            } else {
                "ui.chain.line_off"
            };
            (strings.get(key), live, !live)
        }
        Node::Line(number) => {
            let active = campus.hookup(number).is_some_and(|h| h.active.is_some());
            let key = if campus.line_down(number) {
                "ui.chain.outage"
            } else if active && !campus.suspended() {
                "ui.chain.line_on"
            } else {
                "ui.chain.line_off"
            };
            let live = key == "ui.chain.line_on";
            (strings.get(key), live, !live)
        }
        Node::Gear(id) => {
            let Some(gear) = plant.item(id) else {
                return (String::new(), false, false);
            };
            if !gear.installed {
                let wait = plant.waits_for(campus, opendc_sim::plant::Task::Install(id));
                let text = wait.map_or_else(
                    || strings.get("ui.state.queued"),
                    |w| wait_label(strings, w),
                );
                return (text, false, true);
            }
            if let Some(load) = flow.units.get(&id) {
                let text = unit_state(strings, world, id, load);
                let warn = gear.main.tripped || load.on_battery;
                return (text, load.live, warn);
            }
            let live = flow.panel(id).is_some_and(|p| p.live);
            let key = if gear.main.tripped {
                "ui.unit.tripped"
            } else if live {
                "ui.power.live"
            } else {
                "ui.unit.dead"
            };
            (strings.get(key), live, !live)
        }
    }
}

fn node_title(strings: &Strings, world: &World<'_>, node: Node) -> String {
    match node {
        Node::Gear(id) => label_of(strings, world.game, id),
        Node::Line(hookup) => end_label(strings, world.game, End::Utility { hookup }),
        Node::AllLines => strings.get("ui.chain.all_lines"),
    }
}

impl Hud {
    pub(super) fn chain_view(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        actions: &mut Vec<Action>,
    ) {
        let flow = world.game.power_flow(world.registry);
        let plant = world.game.plant();
        // What no longer stands anywhere cannot stay chosen.
        let standing = |id: u32| plant.item(id).is_some_and(|g| g.place != Place::Store);
        if self.power.unit.is_some_and(|id| !standing(id)) {
            self.power.unit = None;
            self.power.picking = None;
        }
        let left = Rect::new(area.x, area.y, DIAGRAM, area.h);
        self.diagram(pass, world, left, &flow);
        let x = left.right() + 6;
        let top = Rect::new(x, area.y, area.right() - x, area.h - FUEL_HEIGHT - 4);
        self.chosen_unit(pass, world, top, &flow, actions);
        let fuel = Rect::new(x, top.bottom() + 4, top.w, FUEL_HEIGHT);
        self.fuel_side(pass, world, fuel, actions);
    }

    /// A column to a panel, the source at the top, and underneath whatever is
    /// not wired into any of them.
    fn diagram(&mut self, pass: &mut Pass<'_>, world: &World<'_>, area: Rect, flow: &PowerFlow) {
        let plant = world.game.plant();
        let placed: Vec<u32> = plant
            .gear()
            .filter(|(_, g)| g.place != Place::Store)
            .filter(|(_, g)| matches!(g.kind, Kind::Panel(_) | Kind::Unit(_)))
            .map(|(id, _)| id)
            .collect();
        let panels: Vec<u32> = placed
            .iter()
            .copied()
            .filter(|&id| role_of(world, id).is_none())
            .collect();
        if placed.is_empty() {
            let mut column = Column::new(area.inset(2));
            let text = self.strings.get("ui.chain.empty");
            column.text(pass, &text, theme::TEXT);
            return;
        }
        // Two panels fit side by side; the chosen one's pair is shown.
        let chosen = self.power.unit;
        let holds =
            |panel: u32| chosen.is_some_and(|c| spine(world, panel).contains(&Node::Gear(c)));
        if panels.len() > 2 {
            let last = (panels.len() - 1) / 2;
            self.power.page = self.power.page.min(last);
        } else {
            self.power.page = 0;
        }
        let shown: Vec<u32> = panels
            .iter()
            .copied()
            .skip(self.power.page * 2)
            .take(2)
            .collect();
        let mut wired: Vec<u32> = Vec::new();
        for &panel in &panels {
            for node in spine(world, panel) {
                if let Node::Gear(id) = node {
                    wired.push(id);
                    for input in 1..inputs(role_of(world, id)) {
                        let end = End::PowerIn { gear: id, input };
                        if let Some((_, link)) = plant.link_at(end)
                            && let End::PowerOut { gear } = link.a
                        {
                            wired.push(gear);
                        }
                    }
                }
            }
        }
        let width = area.w / 2;
        let tallest = shown
            .iter()
            .map(|&p| spine(world, p).len() as i32)
            .max()
            .unwrap_or(0);
        let bottom = area.y + tallest * (BOX + GAP) - GAP;
        let mut clicked = None;
        for (column, &panel) in shown.iter().enumerate() {
            let x = area.x + column as i32 * width;
            let nodes = spine(world, panel);
            // Panels sit on one line at the bottom.
            let main = Rect::new(x + 2, 0, 112, BOX);
            for (i, &node) in nodes.iter().enumerate() {
                let rect = Rect::new(main.x, bottom - BOX - i as i32 * (BOX + GAP), main.w, BOX);
                if i + 1 < nodes.len() {
                    let (_, live, _) = node_state(&self.strings, world, flow, nodes[i + 1]);
                    let color = if live { LIVE } else { DEAD };
                    let line = Rect::new(rect.x + rect.w / 2 - 1, rect.y - GAP, 3, GAP);
                    pass.fill(line, color);
                }
                if self.node_box(pass, world, flow, rect, node) {
                    clicked = Some(node);
                }
                let Node::Gear(id) = node else {
                    continue;
                };
                if inputs(role_of(world, id)) < 2 {
                    continue;
                }
                // What hangs on the second input, to one side.
                let side = Rect::new(rect.right() + 8, rect.y, width - main.w - 14, BOX);
                let end = End::PowerIn { gear: id, input: 1 };
                if let Some((_, link)) = plant.link_at(end)
                    && let End::PowerOut { gear } = link.a
                {
                    let node = Node::Gear(gear);
                    let (_, live, _) = node_state(&self.strings, world, flow, node);
                    let color = if live { LIVE } else { DEAD };
                    pass.fill(Rect::new(rect.right(), rect.y + BOX / 2 - 1, 8, 3), color);
                    if self.node_box(pass, world, flow, side, node) {
                        clicked = Some(node);
                    }
                } else {
                    let key = if role_of(world, id) == Some(UnitRole::Ups) {
                        "ui.chain.no_cabinet"
                    } else {
                        "ui.chain.no_generator"
                    };
                    let text = pass.font().fit(&self.strings.get(key), side.w);
                    pass.text(side.x, side.y + 10, &text, theme::TEXT_SOFT);
                }
            }
        }
        let mut y = if panels.is_empty() {
            area.y
        } else {
            bottom + 8
        };
        if panels.len() > 2 {
            let rect = Rect::new(area.right() - 70, y, 68, BUTTON);
            let text = self.strings.get("ui.chain.more_panels");
            if pass.button(WidgetId("power.page", 0), rect, &text, false, "") {
                let pages = panels.len().div_ceil(2);
                self.power.page = (self.power.page + 1) % pages;
                // Whatever was chosen may be off the new page.
                if shown.iter().any(|&p| holds(p)) {
                    self.power.unit = None;
                }
            }
        }
        let loose: Vec<u32> = placed
            .iter()
            .copied()
            .filter(|id| !wired.contains(id) && role_of(world, *id).is_some())
            .filter(|&id| role_of(world, id) != Some(UnitRole::FuelTank))
            .collect();
        let tanks: Vec<u32> = placed
            .iter()
            .copied()
            .filter(|&id| role_of(world, id) == Some(UnitRole::FuelTank))
            .collect();
        for (key, list) in [("ui.chain.loose", loose), ("ui.chain.tanks", tanks)] {
            if list.is_empty() || y + 10 + BOX > area.bottom() {
                continue;
            }
            pass.text(area.x + 2, y + 1, &self.strings.get(key), theme::HEADING);
            y += 11;
            let each = area.w / 4;
            for (i, &id) in list.iter().enumerate() {
                let x = area.x + (i as i32 % 4) * each;
                let row = y + (i as i32 / 4) * (BOX + 3);
                if row + BOX > area.bottom() {
                    break;
                }
                let rect = Rect::new(x + 1, row, each - 3, BOX);
                if self.node_box(pass, world, flow, rect, Node::Gear(id)) {
                    clicked = Some(Node::Gear(id));
                }
            }
            y += (list.len() as i32 + 3) / 4 * (BOX + 3) + 2;
        }
        if let Some(Node::Gear(id)) = clicked {
            self.power.unit = Some(id);
            self.power.picking = None;
        }
    }

    /// A box of the diagram. Returns whether it was clicked.
    fn node_box(
        &self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        flow: &PowerFlow,
        rect: Rect,
        node: Node,
    ) -> bool {
        let (state, live, warn) = node_state(&self.strings, world, flow, node);
        let title = node_title(&self.strings, world, node);
        let on = matches!(node, Node::Gear(id) if self.power.unit == Some(id));
        let index = match node {
            Node::Gear(id) => id * 4,
            Node::Line(number) => number * 4 + 1,
            Node::AllLines => rect.x as u32 * 4 + 2,
        };
        let tip = format!("{title}: {state}");
        let clicked = pass.button(WidgetId("power.node", index), rect, "", on, &tip);
        let lamp = if warn {
            BAR_HIGH
        } else if live {
            LIVE
        } else {
            DEAD
        };
        pass.fill(Rect::new(rect.x + 3, rect.y + 4, 3, rect.h - 8), lamp);
        let shift = i32::from(on);
        let title = pass.font().fit(&title, rect.w - 12);
        pass.text(rect.x + 9 + shift, rect.y + 5 + shift, &title, theme::TEXT);
        let state = pass.font().fit(&state, rect.w - 12);
        let color = if warn {
            theme::WARNING
        } else {
            theme::TEXT_SOFT
        };
        pass.text(rect.x + 9 + shift, rect.y + 15 + shift, &state, color);
        clicked
    }

    /// The chosen panel or unit: how it stands and what feeds it.
    fn chosen_unit(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        flow: &PowerFlow,
        actions: &mut Vec<Action>,
    ) {
        let (registry, plant) = (world.registry, world.game.plant());
        let mut column = Column::new(area);
        let chosen = self.power.unit.and_then(|id| Some((id, plant.item(id)?)));
        let Some((id, gear)) = chosen else {
            let text = self.strings.get("ui.chain.pick");
            column.text(pass, &text, theme::TEXT_SOFT);
            return;
        };
        if let Some(input) = self.power.picking {
            self.pick_source(pass, world, area, id, input, actions);
            return;
        }
        let strings = &self.strings;
        let role = role_of(world, id);
        column.text(pass, &label_of(strings, world.game, id), theme::HEADING);
        if let Kind::Panel(part) | Kind::Unit(part) = &gear.kind {
            column.text(pass, name_of(registry, part), theme::TEXT_SOFT);
        }
        let (state, _, warn) = node_state(strings, world, flow, Node::Gear(id));
        let color = if warn { theme::WARNING } else { theme::TEXT };
        column.text(pass, &state, color);
        if let (Some(load), Some(spec)) = (flow.units.get(&id), spec_of(world, id)) {
            if load.capacity > 0 && load.watts > 0 {
                let minutes = load.charge / u64::from(load.watts);
                let left = crate::hud::servers::words::duration(strings, minutes);
                let text = strings.with("ui.chain.runtime", &left);
                column.text(pass, &text, theme::TEXT_SOFT);
            }
            if spec.role == UnitRole::Generator {
                let litres = (spec.full_ml_per_hour / 1000).to_string();
                let text = strings.with("ui.chain.burns", &litres);
                column.text(pass, &text, theme::TEXT_SOFT);
            }
        }
        column.gap();
        let half = (area.w - 2) / 2;
        if column.room() >= BUTTON {
            let why = Rect::new(area.x, column.y, half, BUTTON);
            let text = strings.get("ui.why.button");
            let tip = strings.get("ui.why.tip");
            let asked = pass.button(WidgetId("power.why_unit", 0), why, &text, false, &tip);
            let rect = Rect::new(why.right() + 2, column.y, half, BUTTON);
            let text = strings.get("ui.chain.move");
            if pass.button(WidgetId("power.move_unit", 0), rect, &text, false, "") {
                let tool = Tool::Move {
                    gear: id,
                    wall: role.is_none(),
                };
                actions.push(Action::PickTool(Some(tool)));
                actions.push(Action::Close(Screen::Power));
            }
            column.y += BUTTON + 2;
            if asked {
                self.ask_why(id, actions);
            }
        }
        let strings = &self.strings;
        if gear.main.tripped {
            let text = strings.get("ui.power.reset_main");
            let key = WidgetId("power.reset_unit", 0);
            if column.button(pass, key, &text, true, "") {
                actions.push(Action::Issue(Command::ResetMain { panel: id }));
            }
        }
        let by_hand = world.game.level_of(opendc_sim::Skill::Power) != Complexity::Technician;
        for input in 0..inputs(role) {
            column.gap();
            let key = match (role, input) {
                (Some(UnitRole::TransferSwitch), 0) => "ui.chain.input.first",
                (Some(UnitRole::TransferSwitch), _) => "ui.chain.input.standby",
                (Some(UnitRole::Ups), 1) => "ui.chain.input.batteries",
                _ => "ui.chain.input.only",
            };
            let link = plant.link_at(End::PowerIn { gear: id, input });
            let from = match link {
                Some((_, l)) => end_label(strings, world.game, l.a),
                None if input == 0 => strings.get("ui.chain.all_lines"),
                None => strings.get("ui.chain.nothing"),
            };
            let text = fill(strings, key, &[&from]);
            column.text(pass, &text, theme::TEXT);
            if let Some((number, l)) = link
                && !l.installed
            {
                let wait =
                    plant.waits_for(world.game.campus(), opendc_sim::plant::Task::Cable(number));
                let text = wait.map_or_else(
                    || strings.get("ui.state.queued"),
                    |w| wait_label(strings, w),
                );
                column.text(pass, &text, theme::WARNING);
            }
            if !by_hand {
                continue;
            }
            let index = u32::from(input);
            if let Some((number, _)) = link {
                let text = strings.get("ui.chain.remove");
                let key = WidgetId("power.unfeed", index);
                if column.button(pass, key, &text, true, "") {
                    actions.push(Action::Issue(Command::Disconnect {
                        links: vec![number],
                    }));
                }
            } else {
                let text = strings.get("ui.chain.choose");
                let key = WidgetId("power.choose", index);
                if column.button(pass, key, &text, true, "") {
                    self.power.picking = Some(input);
                    self.power.source = None;
                }
            }
        }
        if !by_hand && inputs(role) > 0 {
            column.gap();
            let text = strings.get("ui.chain.technician");
            column.text(pass, &text, theme::TEXT_SOFT);
        }
    }

    /// Picking what is to feed an input, and what the cable would cost.
    fn pick_source(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        id: u32,
        input: u8,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let (registry, plant) = (world.registry, world.game.plant());
        let mut column = Column::new(area);
        let text = strings.with("ui.chain.feed", &label_of(strings, world.game, id));
        column.text(pass, &text, theme::HEADING);
        let lines = world
            .game
            .campus()
            .hookups()
            .filter(|(_, h)| h.service() == Service::Power)
            .map(|(hookup, _)| End::Utility { hookup });
        let units = plant
            .gear()
            .filter(|(_, g)| g.place != Place::Store && matches!(g.kind, Kind::Unit(_)))
            .map(|(gear, _)| End::PowerOut { gear });
        let sources: Vec<End> = lines
            .chain(units)
            .filter(|&source| fits(world, id, input, source))
            .collect();
        let back = |pass: &mut Pass<'_>, column: &mut Column| {
            let text = strings.get("ui.chain.back");
            column.button(pass, WidgetId("power.back", 0), &text, true, "")
        };
        if sources.is_empty() {
            let text = strings.get("ui.chain.no_sources");
            column.text(pass, &text, theme::TEXT_SOFT);
            if back(pass, &mut column) {
                self.power.picking = None;
            }
            return;
        }
        let list = Rect::new(area.x, column.y + 2, area.w, 5 * 12 + 2);
        let chosen = self
            .power
            .source
            .and_then(|s| sources.iter().position(|&x| x == s));
        let clicked = pass.list(
            SOURCES,
            list,
            12,
            sources.len(),
            Some(chosen.unwrap_or(usize::MAX)),
            |pass, i, row, _| {
                let text = pass
                    .font()
                    .fit(&end_label(strings, world.game, sources[i]), row.w - 6);
                let color = row_colors(chosen == Some(i))[0];
                pass.text(row.x + 3, row.y + 3, &text, color);
            },
        );
        column.y = list.bottom() + 4;
        let source = clicked.or(chosen).map(|i| sources[i]);
        self.power.source = source;
        let mut done = false;
        if let Some(source) = source {
            let to = End::PowerIn { gear: id, input };
            let spec = LinkSpec::new(source, to, FEEDER.parse().expect("a valid ID"));
            let command = Command::Connect { links: vec![spec] };
            let quote = world.game.quote(registry, &command);
            let text = strings.with("ui.chain.run", &money(quote.cost));
            let key = WidgetId("power.feed", 0);
            let usable = quote.error.is_none();
            if column.room() >= BUTTON {
                let rect = Rect::new(area.x, column.y, area.w, BUTTON);
                column.y += BUTTON + 2;
                if action_button(pass, key, rect, &text, usable, "") {
                    actions.push(Action::Issue(command));
                    done = true;
                }
            }
            if let Some(error) = quote.error {
                column.text(pass, &strings.get(error.key()), theme::WARNING);
                let trouble =
                    cabling::route_trouble(registry, strings, world.game, source, to, &[]);
                if let Some((text, _)) = trouble {
                    column.text(pass, &text, theme::WARNING);
                }
            }
        }
        if back(pass, &mut column) || done {
            self.power.picking = None;
        }
    }

    /// What is in the tanks, and ordering more.
    fn fuel_side(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let (registry, plant) = (world.registry, world.game.plant());
        pass.fill(Rect::new(area.x, area.y - 2, area.w, 1), theme::OUTLINE);
        pass.text(
            area.x + 2,
            area.y + 1,
            &strings.get("ui.fuel.heading"),
            theme::HEADING,
        );
        let capacity = plant.fuel_capacity(registry);
        if capacity == 0 {
            let rest = Rect::new(area.x, area.y + 11, area.w, area.h - 11);
            let mut column = Column::new(rest);
            let text = strings.get("ui.fuel.no_tank");
            column.text(pass, &text, theme::TEXT_SOFT);
            return;
        }
        let fuel = plant.fuel();
        let held = fuel.level_ml / 1000;
        let text = fill(
            strings,
            "ui.fuel.level",
            &[&held.to_string(), &capacity.to_string()],
        );
        let w = pass.font().width(&text);
        pass.text(area.right() - w - 2, area.y + 1, &text, theme::TEXT);
        let bar = Rect::new(area.x, area.y + 11, area.w, 8);
        pass.bevel(bar, theme::WELL, false);
        let inner = bar.inset(1);
        let full = percent(held, capacity.into()).min(100);
        let color = match full {
            0..10 => BAR_OVER,
            10..25 => BAR_HIGH,
            _ => BAR_GOOD,
        };
        let width = inner.w * full as i32 / 100;
        pass.fill(Rect::new(inner.x, inner.y, width, inner.h), color);
        let rest = Rect::new(area.x, area.y + 22, area.w, area.h - 22);
        let mut column = Column::new(rest);
        if let Some(order) = fuel.order {
            let wait = order.arrives_tick.saturating_sub(world.game.tick());
            let wait = crate::hud::servers::words::duration(strings, wait);
            let text = fill(
                strings,
                "ui.fuel.coming",
                &[&order.litres.to_string(), &wait],
            );
            column.text(pass, &text, theme::TEXT);
            column.y = rest.y + 18;
        } else {
            let room = plant.fuel_room(registry);
            let half = (area.w - 2) / 2;
            // With little room, the one delivery is a fill.
            let (offers, width, label) = if room > SOME_FUEL {
                (vec![room, SOME_FUEL], half, "ui.fuel.order")
            } else {
                (vec![room], area.w, "ui.fuel.fill")
            };
            for (i, litres) in offers.into_iter().enumerate() {
                let command = Command::OrderFuel { litres };
                let quote = world.game.quote(registry, &command);
                let price = money(plant.fuel_price(registry, litres));
                let text = fill(strings, label, &[&litres.to_string(), &price]);
                let x = area.x + i as i32 * (half + 2);
                let rect = Rect::new(x, column.y, width, BUTTON);
                let id = WidgetId("power.fuel", i as u32);
                let tip = quote
                    .error
                    .map_or_else(String::new, |e| strings.get(e.key()));
                if action_button(pass, id, rect, &text, quote.error.is_none(), &tip) {
                    actions.push(Action::Issue(command));
                }
            }
            column.y += BUTTON + 2;
        }
        let at = TOP_UPS
            .iter()
            .position(|&t| t == fuel.top_up_below)
            .unwrap_or(0);
        let text = match fuel.top_up_below {
            Some(below) => strings.with("ui.fuel.top_up", &below.to_string()),
            None => strings.get("ui.fuel.top_up_off"),
        };
        let tip = strings.get("ui.fuel.top_up_tip");
        let key = WidgetId("power.top_up", 0);
        if column.button(pass, key, &text, true, &tip) {
            let below = TOP_UPS[(at + 1) % TOP_UPS.len()];
            actions.push(Action::Issue(Command::SetFuelTopUp { below }));
        }
        let price = strings.with("ui.fuel.price", &fuel.price_percent.to_string());
        column.text(pass, &price, theme::TEXT_SOFT);
    }
}
