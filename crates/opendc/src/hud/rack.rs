//! The rack window: a rack seen from the front or the back, with its
//! equipment and ports, and what can be done with whatever is picked.

pub mod cabling;
pub mod context;
pub mod vlans;

use opendc_data::defs::Inlet;
use opendc_data::geom::Tile;
use opendc_sim::plant::{
    DeviceState, End, Gear, Kind, Network, Place, PowerFlow, ROUTER, card_ports, device_inlets,
    device_outlets, device_ports,
};
use opendc_sim::{Command, GameState};
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::words::{fill, name_of};
use super::{Action, Hud, Info, Screen, World};
use crate::catalog::{bandwidth, quantity};
use crate::gear::{cable_color, cage_color, end_label, label, medium_of, model};

/// The part of the window that shows the rack, with names at their least.
const VIEW_WIDTH: i32 = 404;
const UNIT_ROW: i32 = 13;
const BUTTON: i32 = 16;
/// Where names and ports start on a row, after the unit number.
const NAME_AT: i32 = 18;
/// The least the column of names is given, and the most.
const NAME_WIDTH: i32 = 72;
const MOST_NAME_WIDTH: i32 = 260;
/// What a row has besides its name and its ports, with room for a scrollbar.
const BESIDE_NAME: i32 = NAME_AT + 4 + 14;
/// The ports always keep this much: enough for a switch full of them.
const LEAST_PORTS: i32 = 200;
const DIVIDER: WidgetId = WidgetId("rack.divider", 0);
const PORT_PITCH: i32 = 6;
/// The face of a unit that a plan would fill, and the mark of what it touches.
const PLANNED_FACE: opendc_render::Rgba = [150, 196, 240, 150];
const PLAN_MARK: opendc_render::Rgba = [90, 170, 255, 255];
const PICK_BOX: WidgetId = WidgetId("rack.pick_box", 0);
const PICK_MARK: opendc_render::Rgba = [80, 210, 255, 255];
const UNIT_LIST: WidgetId = WidgetId("rack.units", 0);

const LIT: opendc_render::Rgba = [90, 240, 90, 255];
const PICKED: opendc_render::Rgba = [250, 220, 70, 255];
const LED_GOOD: opendc_render::Rgba = [70, 220, 90, 255];
const LED_BAD: opendc_render::Rgba = [230, 60, 40, 255];
const LED_WAIT: opendc_render::Rgba = [230, 170, 40, 255];
const LED_OFF: opendc_render::Rgba = [90, 90, 90, 255];
const EMPTY_UNIT: opendc_render::Rgba = [150, 142, 124, 255];
const RENTED: opendc_render::Rgba = [128, 108, 84, 255];
const TARGET: opendc_render::Rgba = [96, 150, 74, 255];
const NO_TARGET: opendc_render::Rgba = [168, 72, 58, 255];

/// What has been clicked on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Selection {
    #[default]
    Rack,
    /// An empty unit, counted from 1.
    Unit(u8),
    /// An empty place beside the rails.
    Side(u8),
    Gear(u32),
    Link(u32),
}

#[derive(Default)]
pub struct RackState {
    pub rack: Option<u32>,
    pub front: bool,
    pub selection: Selection,
    /// The first of two ports being joined. It stays while looking at other
    /// racks.
    pub first: Option<End>,
    pub second: Option<End>,
    /// Equipment that is being moved to another place in a rack.
    pub moving: Option<u32>,
    /// Tiles the cable being planned must run through, in order.
    pub via: Vec<Tile>,
    /// The chosen way of joining the two ports.
    option: usize,
    /// What is being typed as a rack's name.
    renaming: Option<(u32, String)>,
    /// What is being typed as a VLAN's name.
    vlan_name: Option<(u16, String)>,
    /// The rack whose list has been scrolled to its equipment.
    scrolled: Option<u32>,
    cache: Option<context::Cache>,
    /// The divider being pulled: where the pointer took hold of it, the width
    /// the names had then, and the width they have now.
    pulling: Option<(i32, i32, i32)>,
}

impl RackState {
    /// Forgets the ports being joined.
    pub fn cancel_cable(&mut self) {
        self.first = None;
        self.second = None;
        self.via.clear();
        self.option = 0;
    }

    /// A port was clicked.
    fn click_port(&mut self, world: &World<'_>, end: End) {
        if let Some((link, _)) = world.game.plant().link_at(end) {
            self.cancel_cable();
            self.selection = Selection::Link(link);
            return;
        }
        match self.first {
            Some(first) if first == end => self.cancel_cable(),
            Some(first) if cabling::could_join(world.registry, world.game, first, end) => {
                self.second = Some(end);
                self.via.clear();
                self.option = 0;
            }
            _ => {
                self.cancel_cable();
                self.first = Some(end);
            }
        }
    }
}

/// The racks that stand somewhere, in order of their numbers.
pub fn standing_racks(game: &GameState) -> Vec<u32> {
    let mut racks: Vec<(u32, u32)> = game
        .plant()
        .gear()
        .filter(|(_, g)| matches!((&g.kind, g.place), (Kind::Rack(_), Place::Floor { .. })))
        .map(|(id, g)| (g.number, id))
        .collect();
    racks.sort_unstable();
    racks.into_iter().map(|(_, id)| id).collect()
}

/// Where on a row the ports start, beside names this wide.
fn ports_at(names: i32) -> i32 {
    NAME_AT + names + 4
}

/// What the window knows about the state of things this moment.
struct Live {
    power: PowerFlow,
    network: Network,
}

/// How a port is to be drawn.
#[derive(Clone, Copy)]
struct PortLook {
    face: opendc_render::Rgba,
    /// The cable's color, if one is plugged in, and whether it is in yet.
    cable: Option<(opendc_render::Rgba, bool)>,
}

impl RackState {
    /// Picks out a piece of equipment in the rack that is shown.
    pub fn select_gear(&mut self, gear: u32) {
        self.cancel_cable();
        self.selection = Selection::Gear(gear);
    }
}

impl Hud {
    /// Shows a rack in the rack window.
    pub fn show_rack(&mut self, rack: u32) {
        if self.racks.rack != Some(rack) {
            self.racks.selection = Selection::Rack;
        }
        self.racks.rack = Some(rack);
    }

    /// How wide the column of names should be in a rack: as the player has
    /// pulled it, or else wide enough for the longest name there.
    fn names_wanted(
        &self,
        pass: &Pass<'_>,
        world: &World<'_>,
        chosen: Option<u16>,
        rack: u32,
    ) -> (i32, i32) {
        let longest = world
            .game
            .plant()
            .mounted(rack)
            .map(|(_, gear)| pass.font().width(&label(&self.strings, gear)) + 2)
            .max()
            .unwrap_or(0);
        let fitted = longest.clamp(NAME_WIDTH, MOST_NAME_WIDTH);
        let wanted = match self.racks.pulling {
            Some((.., now)) => now,
            None => chosen.map_or(fitted, i32::from),
        };
        (wanted.clamp(NAME_WIDTH / 2, MOST_NAME_WIDTH), fitted)
    }

    pub(super) fn rack_window(
        &mut self,
        pass: &mut Pass<'_>,
        info: &Info,
        world: &World<'_>,
        actions: &mut Vec<Action>,
    ) {
        let title = self.strings.get("ui.window.rack");
        let racks = standing_racks(world.game);
        // The window grows to make room for long names.
        let base = Screen::Rack.size().0;
        let shown = self
            .racks
            .rack
            .filter(|r| racks.contains(r))
            .or(racks.first().copied());
        let (names, fitted) = shown.map_or((NAME_WIDTH, NAME_WIDTH), |rack| {
            self.names_wanted(pass, world, info.rack_names, rack)
        });
        let wider = (names - NAME_WIDTH).max(0);
        pass.set_window_width(Screen::Rack.id(), base + wider);
        let area = pass.window(Screen::Rack.id(), &title, theme::TITLE_BLUE);
        let Some(&first) = racks.first() else {
            let text = self.strings.get("ui.rack.none");
            for (i, line) in pass.font().wrap(&text, area.w - 8).iter().enumerate() {
                let y = area.y + 4 + i as i32 * 10;
                pass.text(area.x + 4, y, line, theme::TEXT);
            }
            return;
        };
        let chosen = self
            .racks
            .rack
            .filter(|r| racks.contains(r))
            .unwrap_or(first);
        self.racks.rack = Some(chosen);
        self.forget_missing(world);
        let live = Live {
            power: world.game.power_flow(world.registry),
            network: world.game.network(world.registry),
        };
        self.rack_bar(pass, world, area, &racks, chosen, actions);
        // The bar may have turned to another rack.
        let chosen = self.racks.rack.unwrap_or(chosen);
        // On a screen too narrow to grow into, the names give way to the
        // ports.
        let side_width = base - 8 - VIEW_WIDTH - 4;
        let view_width = area.w - side_width - 4;
        let most = view_width - BESIDE_NAME - LEAST_PORTS;
        let names = names.min(most).max(NAME_WIDTH / 2);
        let view = Rect::new(area.x, area.y + BUTTON + 3, view_width, area.h - BUTTON - 3);
        self.rack_view(pass, world, view, chosen, &live, names, info.picking);
        // The line between names and ports can be pulled.
        let x = view.x + ports_at(names) - 2;
        let grip = Rect::new(x - 1, view.y + 1, 4, view.h - 2);
        let tip = self.strings.get("ui.rack.divider");
        let (over, at, let_go) = pass.handle(DIVIDER, grip, &tip);
        if over || at.is_some() {
            pass.fill(Rect::new(x, grip.y, 1, grip.h), theme::SELECTED);
        }
        if let Some(at) = at {
            let (from, was, _) = self.racks.pulling.unwrap_or((at, names, names));
            let now = (was + at - from).clamp(NAME_WIDTH / 2, MOST_NAME_WIDTH.min(most.max(was)));
            self.racks.pulling = Some((from, was, now));
        }
        if let_go && let Some((_, was, now)) = self.racks.pulling.take() {
            if now != was {
                // Put back where the longest name ends, it follows the names
                // again.
                let kept = ((now - fitted).abs() > 4).then_some(now as u16);
                actions.push(Action::SetRackNames(kept));
            }
        } else if at.is_none() {
            self.racks.pulling = None;
        }
        let x = view.right() + 4;
        let side = Rect::new(x, view.y, area.right() - x, view.h);
        self.rack_context(pass, world, side, chosen, &live, actions);
    }

    /// Drops picks of things that have gone.
    fn forget_missing(&mut self, world: &World<'_>) {
        let plant = world.game.plant();
        let state = &mut self.racks;
        let gone = match state.selection {
            Selection::Gear(id) => plant.item(id).is_none_or(|g| g.place == Place::Store),
            Selection::Link(id) => plant.link(id).is_none(),
            _ => false,
        };
        if gone {
            state.selection = Selection::Rack;
        }
        if state
            .moving
            .is_some_and(|id| plant.item(id).is_none_or(|g| g.place == Place::Store))
        {
            state.moving = None;
        }
        let usable = |end: End| {
            let there = match end {
                End::Uplink { .. } => plant
                    .port_at(world.registry, world.game.campus(), end)
                    .is_some(),
                _ => end
                    .gear()
                    .and_then(|id| plant.item(id))
                    .is_some_and(|g| g.place != Place::Store),
            };
            there && plant.port_free(end)
        };
        if state.first.is_some_and(|e| !usable(e)) {
            state.cancel_cable();
        }
        if state.second.is_some_and(|e| !usable(e)) {
            state.second = None;
            state.via.clear();
        }
    }

    /// The line along the top: which rack, which side, and jobs for the whole
    /// rack.
    fn rack_bar(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        racks: &[u32],
        chosen: u32,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let at = racks.iter().position(|&r| r == chosen).unwrap_or(0);
        let step = |by: usize| racks[(at + by) % racks.len()];
        let back = Rect::new(area.x, area.y, 16, BUTTON);
        let name = Rect::new(area.x + 17, area.y, 100, BUTTON);
        let forward = Rect::new(area.x + 118, area.y, 16, BUTTON);
        let mut turn = None;
        let tip = strings.get("ui.rack.previous");
        if pass.button(WidgetId("rack.back", 0), back, "<", false, &tip) {
            turn = Some(step(racks.len() - 1));
        }
        let full = crate::gear::label_of(strings, world.game, chosen);
        let text = pass.font().fit(&full, name.w - 2);
        if text != full {
            pass.region(WidgetId("rack.title", 0), name, &full);
        }
        let x = name.x + (name.w - pass.font().width(&text)) / 2;
        pass.text(x, name.y + 4, &text, theme::HEADING);
        let tip = strings.get("ui.rack.next");
        if pass.button(WidgetId("rack.forward", 0), forward, ">", false, &tip) {
            turn = Some(step(1));
        }
        for (i, (front, key)) in [(true, "ui.rack.front"), (false, "ui.rack.rear")]
            .into_iter()
            .enumerate()
        {
            let rect = Rect::new(area.x + 142 + 62 * i as i32, area.y, 60, BUTTON);
            let on = self.racks.front == front;
            if pass.button(
                WidgetId("rack.side", i as u32),
                rect,
                &strings.get(key),
                on,
                "",
            ) {
                self.racks.front = front;
            }
        }

        let plan = world
            .game
            .plant()
            .plan_rack_power(world.registry, world.game.campus(), chosen);
        let mut rect = Rect::new(area.x + 272, area.y, VIEW_WIDTH - 272, BUTTON);
        // A rack that a plan has something for says so.
        let planned = self
            .plans
            .faint
            .then(|| super::Hud::plan_for_rack(world, chosen))
            .flatten();
        let mut open_plan = None;
        if let Some(plan) = planned {
            let button = Rect::new(rect.right() - 62, rect.y, 62, BUTTON);
            rect.w -= 64;
            let tip = strings.get("ui.plans.tag_help");
            let text = strings.get("ui.rack.plan");
            if pass.button(WidgetId("rack.plan", 0), button, &text, false, &tip) {
                open_plan = Some(plan);
            }
        }

        let keep = Rect::new(rect.right() - 62, rect.y, 62, BUTTON);
        rect.w -= 64;
        let tip = strings.get("ui.rack.blueprint.help");
        let text = strings.get("ui.rack.blueprint");
        // The demo keeps nothing, and the workbench saves all that is on it.
        let usable = !self.demo && !self.on_bench();
        let id = WidgetId("rack.blueprint", 0);
        let keeping = super::servers::action_button(pass, id, keep, &text, usable, &tip);

        let count = plan.len().to_string();
        let text = strings.with("ui.rack.plug_in", &count);
        let command = Command::Connect { links: plan };
        let quote = world.game.quote(world.registry, &command);
        let empty = matches!(&command, Command::Connect { links } if links.is_empty());
        let (enabled, tip) = if empty {
            (false, strings.get("ui.rack.plug_in_none"))
        } else {
            let price = crate::catalog::money(quote.cost);
            match quote.error {
                None => (true, strings.with("ui.rack.plug_in_tip", &price)),
                Some(error) => (false, strings.get(error.key())),
            }
        };
        let id = WidgetId("rack.plug_in", 0);
        if super::servers::action_button(pass, id, rect, &text, enabled, &tip) {
            actions.push(Action::Issue(command));
        }
        if let Some(rack) = turn {
            self.show_rack(rack);
        }
        if keeping {
            self.save_as_blueprint(&[chosen]);
            actions.push(Action::Open(Screen::Blueprints));
        }
        if let Some(plan) = open_plan {
            self.choose_plan(plan);
            actions.push(Action::Open(Screen::Plans));
        }
    }

    #[expect(clippy::too_many_arguments, reason = "all of them differ")]
    fn rack_view(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        rack: u32,
        live: &Live,
        names: i32,
        picking: bool,
    ) {
        let ports_from = ports_at(names);
        let ports_width = area.w - BESIDE_NAME - names;
        let plant = world.game.plant();
        let Some(Kind::Rack(part)) = plant.item(rack).map(|g| &g.kind) else {
            return;
        };
        let Some(spec) = world.registry.rack.get(part).map(|r| &r.spec.item) else {
            return;
        };
        let (units, side_slots) = (spec.units, i32::from(spec.side_slots));
        let side_height = side_slots * UNIT_ROW + if side_slots > 0 { 4 } else { 0 };
        let list = Rect::new(area.x, area.y, area.w, area.h - side_height);

        // Which gear is in each unit, lowest first.
        let mut filled: Vec<Option<(u32, &Gear, u8)>> = vec![None; usize::from(units) + 1];
        let mut highest = 0;
        for (id, gear) in plant.mounted(rack) {
            if let Place::Rack { unit, .. } = gear.place {
                let height = plant.height_of(world.registry, gear).max(1);
                for u in unit..unit.saturating_add(height).min(units + 1) {
                    filled[usize::from(u)] = Some((id, gear, height));
                    highest = highest.max(u);
                }
            }
        }
        // The list opens on the lowest units, where equipment goes first, and
        // follows the selection to a rack the first time.
        if self.racks.scrolled != Some(rack) {
            self.racks.scrolled = Some(rack);
            let visible = ((list.h - 2) / UNIT_ROW).max(1) as usize;
            let top = usize::from(highest).max(visible.min(usize::from(units)));
            pass.scroll_to(UNIT_LIST, usize::from(units) - top);
        }

        // The units kept for clients, and which row of each carries the name.
        let rented: Vec<Option<&str>> = (0..=units)
            .map(|unit| context::rented_by(world.game, rack, unit))
            .collect();

        // Where the thing being moved would go, and whether it could.
        let target = self.racks.moving.and_then(|id| {
            let Selection::Unit(unit) = self.racks.selection else {
                return None;
            };
            let height = plant.height_of(world.registry, plant.item(id)?).max(1);
            let command = Command::Move {
                gear: id,
                place: Place::Rack { rack, unit },
            };
            let fits = world.game.quote(world.registry, &command).error.is_none();
            Some((unit, unit.saturating_add(height), fits))
        });

        // What plans would put here shows faintly, and what they touch is
        // marked.
        let faint = if self.plans.faint {
            super::Hud::planned_in_rack(&self.strings, world, rack)
        } else {
            Default::default()
        };
        let planning = !std::ptr::eq(world.game, world.real);
        let touched = if self.plans.faint || planning {
            super::Hud::planned_changes(world, self.current_plan(world.real))
        } else {
            Default::default()
        };

        let selection = self.racks.selection;
        let selected_row = match selection {
            Selection::Unit(unit) if unit <= units => Some(usize::from(units - unit)),
            _ => None,
        };
        let mut clicked_port = None;
        let mut clicked_gear = None;
        // Where each piece of equipment shows, for picking several.
        let mut places: Vec<(u32, Rect)> = Vec::new();
        let picked = &self.bulk.picked;
        let state = &self.racks;
        let strings = &self.strings;
        let clicked = pass.list(
            UNIT_LIST,
            list,
            UNIT_ROW,
            usize::from(units),
            Some(selected_row.unwrap_or(usize::MAX)),
            |pass, i, row, _| {
                let unit = units - i as u8;
                let number = unit.to_string();
                let x = row.x + 14 - pass.font().width(&number);
                pass.text(x, row.y + 3, &number, theme::TEXT_SOFT);
                let slab = Rect::new(row.x + NAME_AT - 2, row.y, row.w - NAME_AT + 2, row.h);
                let Some((id, gear, height)) = filled[usize::from(unit)] else {
                    if let Some((low, end, fits)) = target
                        && (low..end).contains(&unit)
                    {
                        let face = if fits { TARGET } else { NO_TARGET };
                        pass.fill(Rect::new(slab.x, row.y, slab.w, row.h - 1), face);
                        return;
                    }
                    let ghost = faint.iter().find(|(low, (_, height))| {
                        (**low..low.saturating_add(*height)).contains(&unit)
                    });
                    if let Some((&low, (text, height))) = ghost {
                        let top = unit == low.saturating_add(*height - 1).min(units);
                        let trim = i32::from(unit == low);
                        pass.fill(Rect::new(slab.x, row.y, slab.w, row.h - trim), PLANNED_FACE);
                        if top {
                            let text = pass.font().fit(text, slab.w - 8);
                            pass.text(row.x + NAME_AT, row.y + 3, &text, theme::TEXT_SOFT);
                        }
                        return;
                    }
                    let Some(name) = rented[usize::from(unit)] else {
                        pass.fill(Rect::new(slab.x, row.bottom() - 1, slab.w, 1), EMPTY_UNIT);
                        return;
                    };
                    let chosen = selection == Selection::Unit(unit);
                    let face = if chosen { theme::SELECTED } else { RENTED };
                    pass.fill(Rect::new(slab.x, row.y, slab.w, row.h - 1), face);
                    // The name goes on the highest empty unit of the space.
                    let above = usize::from(unit) + 1;
                    let named = above > usize::from(units)
                        || rented[above] != Some(name)
                        || filled[above].is_some();
                    if named {
                        let text = strings.with("ui.rack.rented_to", name);
                        let text = pass.font().fit(&text, slab.w - 8);
                        pass.text(row.x + NAME_AT, row.y + 3, &text, theme::TEXT_LIGHT);
                    }
                    return;
                };
                let Place::Rack { unit: lowest, .. } = gear.place else {
                    return;
                };
                let top = lowest + height - 1;
                places.push((id, slab));
                let chosen = selection == Selection::Gear(id);
                let face = if chosen {
                    theme::SELECTED
                } else {
                    face_color(gear)
                };
                // A line between one device and the next.
                let trim = i32::from(unit == lowest);
                pass.fill(Rect::new(slab.x, row.y, slab.w, row.h - trim), face);
                if picked.contains(&id) {
                    pass.fill(Rect::new(slab.x, row.y, 2, row.h - trim), PICK_MARK);
                }
                if touched.contains(&id) {
                    let x = slab.right() - 2;
                    pass.fill(Rect::new(x, row.y, 2, row.h - trim), PLAN_MARK);
                }
                if unit != top {
                    // The lower rows of a modular device show its cards.
                    if let Kind::Chassis(build) = &gear.kind {
                        let line = top - unit;
                        if state.front {
                            let slot = usize::from(line - 1);
                            if let Some(card) = build.card(slot) {
                                let name = name_of(world.registry, card);
                                let name = pass.font().fit(name, slab.w - 8);
                                pass.text(row.x + NAME_AT + 6, row.y + 3, &name, theme::WELL);
                            }
                        } else {
                            let ports =
                                Rect::new(row.x + ports_from, row.y + 1, ports_width, row.h - 3);
                            if let Some(end) =
                                ports_of(pass, world, state, strings, ports, (id, gear), Some(line))
                            {
                                clicked_port = Some(end);
                            }
                        }
                    }
                    return;
                }
                let name = pass.font().fit(&label(strings, gear), names);
                let ink = if gear.installed {
                    theme::TEXT_LIGHT
                } else {
                    theme::WELL
                };
                pass.text(row.x + NAME_AT, row.y + 3, &name, ink);
                if state.front {
                    let led = led_color(live, id, gear);
                    pass.fill(Rect::new(row.right() - 8, row.y + 4, 4, 4), led);
                    let watts = live.power.devices.get(&id).map_or(0, |d| d.watts);
                    let watts = if gear.installed && watts > 0 {
                        quantity("watts", i64::from(watts))
                    } else if gear.installed {
                        String::new()
                    } else {
                        strings.get("ui.rack.not_yet")
                    };
                    let w = pass.font().width(&watts);
                    pass.text(row.right() - 12 - w, row.y + 3, &watts, ink);
                    let text = pass
                        .font()
                        .fit(model(world.registry, gear), row.w - ports_from - w - 20);
                    pass.text(row.x + ports_from, row.y + 3, &text, ink);
                } else {
                    let ports = Rect::new(row.x + ports_from, row.y + 1, ports_width, row.h - 3);
                    if let Some(end) =
                        ports_of(pass, world, state, strings, ports, (id, gear), Some(0))
                    {
                        clicked_port = Some(end);
                    }
                }
                let name_area = Rect::new(row.x, row.y, ports_from - 2, row.h);
                let tip = format!("{}: {}", label(strings, gear), model(world.registry, gear));
                let key = WidgetId("rack.name", id);
                if pass.region(key, name_area, &tip).1 {
                    clicked_gear = Some(id);
                }
            },
        );
        let clicked_unit = clicked.map(|i| {
            let unit = units - i as u8;
            filled[usize::from(unit)].map_or(Selection::Unit(unit), |(id, ..)| Selection::Gear(id))
        });

        // Power strips beside the rails.
        let mut clicked_side = None;
        for slot in 0..side_slots {
            let y = list.bottom() + 4 + slot * UNIT_ROW;
            let row = Rect::new(area.x, y, area.w, UNIT_ROW - 1);
            let held = plant.mounted(rack).find(
                |(_, g)| matches!(g.place, Place::Side { slot: s, .. } if i32::from(s) == slot),
            );
            let chosen = match held {
                Some((id, _)) => selection == Selection::Gear(id),
                None => selection == Selection::Side(slot as u8),
            };
            pass.fill(row, if chosen { theme::SELECTED } else { theme::WELL });
            let name_area = Rect::new(row.x, row.y, ports_from - 2, row.h);
            match held {
                Some((id, gear)) => {
                    pass.fill(
                        name_area,
                        if chosen {
                            theme::SELECTED
                        } else {
                            face_color(gear)
                        },
                    );
                    places.push((id, row));
                    if self.bulk.picked.contains(&id) {
                        pass.fill(Rect::new(row.x, row.y, 2, row.h), PICK_MARK);
                    }
                    let name = pass.font().fit(&label(strings, gear), name_area.w - 6);
                    pass.text(row.x + 3, row.y + 2, &name, theme::TEXT_LIGHT);
                    if pass.region(WidgetId("rack.name", id), name_area, "").1 {
                        clicked_gear = Some(id);
                    }
                    if !self.racks.front {
                        let ports =
                            Rect::new(row.x + ports_from, row.y + 1, ports_width, row.h - 2);
                        let state = &self.racks;
                        if let Some(end) =
                            ports_of(pass, world, state, strings, ports, (id, gear), None)
                        {
                            clicked_port = Some(end);
                        }
                    }
                }
                None => {
                    let number = (slot + 1).to_string();
                    let text = strings.with("ui.rack.side_empty", &number);
                    let ink = if chosen {
                        theme::TEXT_LIGHT
                    } else {
                        theme::TEXT_SOFT
                    };
                    pass.text(row.x + 3, row.y + 2, &text, ink);
                    if pass
                        .region(WidgetId("rack.side_slot", slot as u32), row, "")
                        .1
                    {
                        clicked_side = Some(Selection::Side(slot as u8));
                    }
                }
            }
        }

        // With the picking key held, a click picks and a pulled box picks all
        // it touches.
        if picking || self.bulk.boxing.is_some() {
            if let Some((rect, let_go)) = pass.drag_box(PICK_BOX, area, &mut self.bulk.boxing) {
                for edge in [
                    Rect::new(rect.x, rect.y, rect.w, 1),
                    Rect::new(rect.x, rect.bottom() - 1, rect.w, 1),
                    Rect::new(rect.x, rect.y, 1, rect.h),
                    Rect::new(rect.right() - 1, rect.y, 1, rect.h),
                ] {
                    pass.fill(edge, PICK_MARK);
                }
                if let_go {
                    let touched: Vec<u32> = places
                        .iter()
                        .filter(|(_, place)| touches(rect, *place))
                        .map(|&(id, _)| id)
                        .collect();
                    if rect.w <= 3 && rect.h <= 3 {
                        if let Some(&id) = touched.first() {
                            self.bulk.toggle(id);
                        }
                    } else {
                        self.bulk.picked.extend(touched);
                    }
                }
                return;
            }
            if picking {
                return;
            }
        }

        if let Some(end) = clicked_port {
            self.racks.click_port(world, end);
        } else if let Some(selection) = clicked_gear
            .map(Selection::Gear)
            .or(clicked_unit)
            .or(clicked_side)
        {
            self.racks.cancel_cable();
            self.racks.selection = selection;
        }
    }
}

/// Whether two areas overlap.
fn touches(a: Rect, b: Rect) -> bool {
    a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
}

fn face_color(gear: &Gear) -> opendc_render::Rgba {
    match gear.kind {
        Kind::Switch(_) | Kind::Chassis(_) if gear.name == ROUTER => [86, 54, 92, 255],
        Kind::Switch(_) | Kind::Chassis(_) => [44, 76, 92, 255],
        Kind::Pdu(_) => [44, 44, 48, 255],
        Kind::Client(_) => [96, 74, 58, 255],
        _ => [70, 72, 80, 255],
    }
}

fn led_color(live: &Live, id: u32, gear: &Gear) -> opendc_render::Rgba {
    if !gear.installed {
        return LED_OFF;
    }
    if gear.health.hung {
        return LED_BAD;
    }
    if let Some(device) = live.power.devices.get(&id) {
        return match device.state {
            DeviceState::Running => LED_GOOD,
            DeviceState::Booting => LED_WAIT,
            DeviceState::SupplyOverload | DeviceState::Overheated => LED_BAD,
            DeviceState::NoPower | DeviceState::Shed | DeviceState::SwitchedOff => LED_OFF,
        };
    }
    match live.power.circuits.get(&id) {
        Some(circuit) if circuit.live => LED_GOOD,
        _ => LED_OFF,
    }
}

fn inlet_name(inlet: Inlet) -> &'static str {
    match inlet {
        Inlet::C14 => "C14",
        Inlet::C20 => "C20",
    }
}

/// The outlet a cord with this plug goes into.
fn outlet_name(takes: Inlet) -> &'static str {
    match takes {
        Inlet::C14 => "C13",
        Inlet::C20 => "C19",
    }
}

/// The face of a port that only leads to a management controller.
const MANAGEMENT_PORT: opendc_render::Rgba = [96, 52, 104, 255];

/// What a port is, for its tooltip.
fn port_text(world: &World<'_>, strings: &crate::strings::Strings, end: End) -> String {
    let plant = world.game.plant();
    let mut text = end_label(strings, world.game, end);
    let what = match end {
        End::Net { .. } | End::Uplink { .. } => plant
            .port_at(world.registry, world.game.campus(), end)
            .map(|p| {
                let shape = strings.value(shape_name(p.port));
                format!("{shape} {}", bandwidth(p.speed_mbps.into()))
            }),
        End::Inlet { gear, inlet } => plant.item(gear).and_then(|g| {
            device_inlets(world.registry, &g.kind)
                .get(usize::from(inlet))
                .map(|i| inlet_name(i.inlet).to_owned())
        }),
        End::Outlet { pdu, outlet } => match plant.item(pdu).map(|g| &g.kind) {
            Some(Kind::Pdu(part)) => device_outlets(world.registry, plant.region(), part)
                .get(usize::from(outlet))
                .map(|o| format!("{} {} V", outlet_name(o.takes), o.volts)),
            _ => None,
        },
        End::Input { .. }
        | End::Coil { .. }
        | End::Condenser { .. }
        | End::Pipe { .. }
        | End::Breaker { .. }
        | End::Utility { .. }
        | End::PowerOut { .. }
        | End::PowerIn { .. } => None,
    };
    if let Some(what) = what {
        text = format!("{text}: {what}");
    }
    if let End::Net { gear, port } = end
        && let Some(item) = plant.item(gear)
        && opendc_sim::plant::management_port(world.registry, &item.kind) == Some(port)
    {
        let key = if plant.management_only(world.registry, end) {
            "ui.port.ipmi"
        } else {
            "ui.port.ipmi_shared"
        };
        text = format!("{text}. {}", strings.get(key));
    }
    if let Some((_, link)) = plant.link_at(end) {
        let other = if link.a == end { link.b } else { link.a };
        let cable = format!(
            "{} {}",
            name_of(world.registry, &link.cable),
            crate::locale::metres(link.length_m.into())
        );
        let other = end_label(strings, world.game, other);
        text = format!("{text}. {}", fill(strings, "ui.port.to", &[&cable, &other]));
        if !link.installed {
            text = format!("{text} {}", strings.get("ui.port.pending"));
        }
    }
    if let Some((_, waiting)) = plant.staged_at(end) {
        let new = &waiting.link;
        let other = if new.a == end { new.b } else { new.a };
        let other = end_label(strings, world.game, other);
        text = format!("{text}. {}", strings.with("ui.port.kept", &other));
    }
    text
}

fn shape_name(port: opendc_data::defs::PortType) -> &'static str {
    use opendc_data::defs::PortType;
    match port {
        PortType::Rj45 => "rj45",
        PortType::SfpPlus => "sfp_plus",
        PortType::Sfp28 => "sfp28",
        PortType::Qsfp28 => "qsfp28",
        PortType::Qsfp56 => "qsfp56",
        PortType::Qsfp112 => "qsfp112",
    }
}

/// The ports on the back of a piece of gear, in a strip. Returns the one that
/// was clicked.
fn ports_of(
    pass: &mut Pass<'_>,
    world: &World<'_>,
    state: &RackState,
    strings: &crate::strings::Strings,
    area: Rect,
    (id, gear): (u32, &Gear),
    line: Option<u8>,
) -> Option<End> {
    let (registry, plant) = (world.registry, world.game.plant());
    let look = |end: End, face| PortLook {
        face,
        cable: plant
            .link_at(end)
            .map(|(_, l)| (l, l.installed))
            .or_else(|| plant.staged_at(end).map(|(_, s)| (&s.link, false)))
            .map(|(l, installed)| (cable_color(medium_of(registry, &l.cable)), installed)),
    };
    let mut ports: Vec<(&'static str, End, PortLook)> = Vec::new();
    // Where the network ports start, after a gap.
    let mut gap_after = 0;
    match &gear.kind {
        Kind::Server { .. } | Kind::Switch(_) | Kind::Chassis(_) | Kind::Client(_) => {
            for (i, _) in device_inlets(registry, &gear.kind).iter().enumerate() {
                let end = End::Inlet {
                    gear: id,
                    inlet: i as u8,
                };
                ports.push(("rack.inlet", end, look(end, [40, 34, 30, 255])));
            }
            gap_after = ports.len();
            for (i, port) in device_ports(registry, &gear.kind).iter().enumerate() {
                let end = End::Net {
                    gear: id,
                    port: i as u16,
                };
                let face = if port.management {
                    MANAGEMENT_PORT
                } else {
                    cage_color(port.port)
                };
                ports.push(("rack.net", end, look(end, face)));
            }
        }
        Kind::Pdu(part) => {
            for (i, outlet) in device_outlets(registry, plant.region(), part)
                .iter()
                .enumerate()
            {
                let end = End::Outlet {
                    pdu: id,
                    outlet: i as u16,
                };
                let face = if outlet.takes == Inlet::C20 {
                    [64, 44, 30, 255]
                } else {
                    [40, 34, 30, 255]
                };
                ports.push(("rack.outlet", end, look(end, face)));
            }
        }
        Kind::Rack(_) | Kind::Panel(_) | Kind::Unit(_) | Kind::Cooler(_) => {}
    }
    // A modular device has a row for each line card, under one for power.
    if let (Kind::Chassis(build), Some(line)) = (&gear.kind, line) {
        let (first, count) = match line.checked_sub(1) {
            Some(slot) => card_ports(registry, build, slot.into()),
            None => (0, 0),
        };
        ports.retain(|(_, end, _)| match *end {
            End::Net { port, .. } => (first..first + count).contains(&port),
            _ => line == 0,
        });
        gap_after = if line == 0 { ports.len() } else { 0 };
    }
    let gap = if gap_after > 0 { 6 } else { 0 };
    let count = (ports.len() as i32).max(1);
    let pitch = ((area.w - gap) / count).clamp(3, PORT_PITCH);
    let mut clicked = None;
    for (i, (kind, end, look)) in ports.into_iter().enumerate() {
        let shift = if i >= gap_after { gap } else { 0 };
        let rect = Rect::new(area.x + i as i32 * pitch + shift, area.y, pitch - 1, area.h);
        if rect.right() > area.right() {
            break;
        }
        let lit = state
            .first
            .is_some_and(|first| cabling::could_join(registry, world.game, first, end));
        let edge = if state.first == Some(end) || state.second == Some(end) {
            PICKED
        } else if lit && state.second.is_none() {
            LIT
        } else if matches!(state.selection, Selection::Link(l)
            if plant.link_at(end).is_some_and(|(on, _)| on == l))
        {
            theme::TEXT_LIGHT
        } else {
            theme::OUTLINE
        };
        pass.fill(rect, edge);
        let inside = rect.inset(1);
        match look.cable {
            Some((color, true)) => pass.fill(inside, color),
            // Waiting for the technician: only the top of the plug.
            Some((color, false)) => {
                pass.fill(inside, look.face);
                pass.fill(Rect::new(inside.x, inside.y, inside.w, 3), color);
            }
            None => pass.fill(inside, look.face),
        }
        // One ID per port: no device has this many.
        let key = WidgetId(kind, id * 128 + u32::from(index_of(end)));
        let (hovered, pressed) = pass.region(key, rect, "");
        if hovered {
            pass.hint(&port_text(world, strings, end));
        }
        if pressed {
            clicked = Some(end);
        }
    }
    clicked
}

/// Which of its kind on a device a port is.
fn index_of(end: End) -> u16 {
    match end {
        End::Net { port, .. } | End::Uplink { port, .. } => port,
        End::Outlet { outlet, .. } => outlet,
        End::Inlet { inlet, .. } => inlet.into(),
        End::Breaker { slot, .. } => slot.into(),
        End::Condenser { port, .. } | End::Pipe { port, .. } => port.into(),
        End::Input { .. }
        | End::Coil { .. }
        | End::Utility { .. }
        | End::PowerOut { .. }
        | End::PowerIn { .. } => 0,
    }
}
