//! The cooling window: how warm the site is, the fans and air conditioners,
//! and the racks they keep cool. Also the heat map over the world.

use std::collections::BTreeMap;

use opendc_data::Registry;
use opendc_data::defs::{CoolingRole, Service};
use opendc_data::geom::Tile;
use opendc_render::Rgba;
use opendc_sim::plant::{
    End, Gear, GearClimate, HARMLESS_DAMP, HeatStage, Kind, LinkSpec, Place, Plant, RoomClimate,
    RoomPreset, SET_HUMIDITIES, SET_TEMPERATURES, Setpoint, Task, UnitState, derate, room_of,
    rooms, wet_bulb,
};
use opendc_sim::{Command, Complexity, GameState, Skill};
use opendc_ui::{Font, Pass, Rect, WidgetId, theme};

use super::column::Column;
use super::servers::{TALL_ROW, row_colors, tall_row};
use super::words::{fill, name_of};
use super::{Action, Hud, Screen, World, utilities};
use crate::gear::{label, label_of, wait_label};
use crate::locale::{self, temperature, temperature_rise};
use crate::scene::Mark;
use crate::strings::Strings;
use crate::tools::Tool;
use opendc_sim::plant::{ONE_SIDED_PERCENT, RunMode, is_room_unit, may_stand_by};

const BUTTON: i32 = 16;
const LIST_WIDTH: i32 = 300;
const UNITS: WidgetId = WidgetId("cooling.units", 0);
const RACKS: WidgetId = WidgetId("cooling.racks", 0);
const ROOMS: WidgetId = WidgetId("cooling.rooms", 0);
/// The most panels and condensers offered at once.
const OFFERED: usize = 3;

/// The colors of the heat map: below each temperature, in thousandths of a
/// degree, and then above the last.
const BANDS: [(i32, [u8; 3]); 6] = [
    (20_000, [70, 130, 255]),
    (24_000, [70, 210, 220]),
    (27_000, [90, 210, 90]),
    (32_000, [240, 220, 60]),
    (37_000, [250, 150, 40]),
    (42_000, [235, 70, 40]),
];
const HOTTEST: [u8; 3] = [170, 30, 90];
/// How solid the heat map lies over the floor.
const HEAT_ALPHA: u8 = 110;
const ROOM_MARK: Rgba = [255, 255, 255, 50];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Units,
    Racks,
    Rooms,
    Water,
}

#[derive(Default)]
pub struct CoolingState {
    pub tab: Tab,
    unit: Option<u32>,
    /// Whether the unit chosen is shown with its upkeep, and not what it is
    /// joined to.
    upkeep: bool,
    rack: Option<u32>,
    /// The first tile of the room chosen.
    room: Option<Tile>,
    /// The name of the unit that came free with a game saved before there was
    /// cooling, until it has been put somewhere.
    pub arrived: Option<String>,
    /// Whether to tell a game saved before gear wore what is new.
    pub new_upkeep: bool,
    /// Whether to say what is new about how air gets about.
    pub new_airflow: bool,
}

impl CoolingState {
    /// The tiles of the room being looked at, to show on the map.
    pub fn room_marks(&self, registry: &Registry, game: &GameState) -> Vec<Mark> {
        match (self.tab, self.room) {
            (Tab::Rooms, Some(tile)) => room_of(registry, game.campus(), tile)
                .into_iter()
                .map(|t| Mark::Fill(t, ROOM_MARK))
                .collect(),
            _ => Vec::new(),
        }
    }

    pub fn show_unit(&mut self, unit: u32) {
        self.tab = Tab::Units;
        self.unit = Some(unit);
        self.upkeep = false;
    }

    /// Looks at the upkeep of a unit.
    pub fn show_upkeep(&mut self, unit: u32) {
        self.show_unit(unit);
        self.upkeep = true;
    }

    /// For tests: looks at a rack.
    #[cfg(test)]
    pub fn show_rack(&mut self, rack: u32) {
        self.rack = Some(rack);
    }
}

fn heat_color(milli: i32) -> Rgba {
    let [r, g, b] = BANDS
        .iter()
        .find(|(below, _)| milli < *below)
        .map_or(HOTTEST, |&(_, color)| color);
    [r, g, b, HEAT_ALPHA]
}

/// The air on every indoor tile, as colors over the floor.
pub fn heat_marks(game: &GameState) -> Vec<Mark> {
    let plant = game.plant();
    game.campus()
        .floors()
        .map(|(tile, _)| Mark::Fill(tile, heat_color(plant.air_at(tile))))
        .collect()
}

/// How a machine is getting on with the air it takes in, which fills the
/// blank.
pub fn stage_key(stage: HeatStage) -> &'static str {
    match stage {
        HeatStage::Fine => "ui.cooling.air.fine",
        HeatStage::Warm => "ui.cooling.air.warm",
        HeatStage::FastFans => "ui.cooling.air.fast_fans",
        HeatStage::Throttled => "ui.cooling.air.throttled",
        HeatStage::Off => "ui.cooling.air.off",
    }
}

pub fn stage_color(stage: HeatStage) -> Rgba {
    match stage {
        HeatStage::Fine => theme::TEXT_SOFT,
        HeatStage::Warm | HeatStage::FastFans => theme::HEADING,
        HeatStage::Throttled | HeatStage::Off => theme::WARNING,
    }
}

pub fn state_key(state: UnitState) -> &'static str {
    match state {
        UnitState::Idle => "ui.cooling.state.idle",
        UnitState::Working => "ui.cooling.state.working",
        UnitState::Full => "ui.cooling.state.full",
        UnitState::NoPower => "ui.cooling.state.no_power",
        UnitState::NoLines => "ui.cooling.state.no_lines",
        UnitState::NoFlow => "ui.cooling.state.no_flow",
        UnitState::NoWater => "ui.cooling.state.no_water",
        UnitState::Broken => "ui.cooling.state.broken",
        UnitState::Standby => "ui.cooling.state.standby",
        UnitState::Off => "ui.cooling.state.off",
    }
}

/// The same, for a unit of a role: what is on a water loop waits for pipes.
pub fn state_key_for(role: CoolingRole, state: UnitState) -> &'static str {
    match state {
        // A manifold waits for its coolant unit.
        UnitState::NoFlow if role == CoolingRole::Manifold => "ui.cooling.state.no_coolant",
        UnitState::NoLines if role.on_water_loop() => "ui.cooling.state.no_pipes",
        state => state_key(state),
    }
}

/// Watts as kilowatts, to a tenth.
fn kw(watts: u32) -> String {
    let tenths = (u64::from(watts) + 50) / 100;
    format!("{}.{}", tenths / 10, tenths % 10)
}

/// Hundredths as a figure with two places.
pub fn hundredths(value: u32) -> String {
    format!("{}.{:02}", value / 100, value % 100)
}

/// What an installed fan or unit is doing.
pub fn doing(strings: &Strings, role: CoolingRole, climate: GearClimate) -> String {
    let cooling = kw(climate.cooling_w);
    if moves_moisture(role) {
        return fill(
            strings,
            "ui.cooling.doing_damp",
            &[&climate.draw_w.to_string(), &climate.load.to_string()],
        );
    }
    if role == CoolingRole::Condenser {
        return strings.with("ui.cooling.gives_off", &cooling);
    }
    fill(
        strings,
        "ui.cooling.doing",
        &[
            &cooling,
            &climate.draw_w.to_string(),
            &climate.load.to_string(),
        ],
    )
}

/// Whether a unit only adds moisture to the air or takes it out.
fn moves_moisture(role: CoolingRole) -> bool {
    matches!(role, CoolingRole::Humidifier | CoolingRole::Dehumidifier)
}

/// Whether what a unit carries off counts as heat removed.
fn removes_heat(role: CoolingRole) -> bool {
    role.moves_air() || matches!(role, CoolingRole::Cdu | CoolingRole::RearDoor)
}

/// A room's humidity, in tenths of a percent.
fn room_damp(plant: &Plant, room: &[Tile]) -> u16 {
    let sum: u32 = room.iter().map(|&t| u32::from(plant.damp_at(t))).sum();
    (sum / room.len().max(1) as u32) as u16
}

/// What a unit is, where it is and whether it works, for lists.
fn unit_summary(
    registry: &Registry,
    strings: &Strings,
    game: &GameState,
    id: u32,
    gear: &Gear,
) -> (String, bool) {
    if gear.place == Place::Store {
        return (strings.get("ui.cooling.in_store"), false);
    }
    if !gear.installed {
        let text = match game.plant().waits_for(game.campus(), Task::Install(id)) {
            Some(wait) => wait_label(strings, wait),
            None => strings.get("ui.state.queued"),
        };
        return (text, false);
    }
    let role = Plant::cooler_of(registry, gear).map(|u| u.role);
    if role == Some(CoolingRole::WaterTank) {
        return (strings.get("ui.cooling.state.in_place"), false);
    }
    let bad = !matches!(
        gear.climate.state,
        UnitState::Idle
            | UnitState::Working
            | UnitState::Full
            | UnitState::Standby
            | UnitState::Off
    ) || gear.care.faulty && gear.care.known;
    let key = role.map_or_else(
        || state_key(gear.climate.state),
        |role| state_key_for(role, gear.climate.state),
    );
    (strings.get(key), bad)
}

impl Hud {
    /// The figures at the top: the weather, the air, the heat and what
    /// removing it costs.
    fn cooling_summary(&self, pass: &mut Pass<'_>, world: &World<'_>, area: Rect) {
        let strings = &self.strings;
        let (registry, game) = (world.registry, world.game);
        let plant = game.plant();
        let power = game.power_flow(registry);
        let outside = temperature(game.outside_temperature(registry));
        let warmest = plant
            .warmest_air()
            .map_or_else(|| "-".to_owned(), temperature);
        let text = fill(strings, "ui.cooling.weather", &[&outside, &warmest]);
        pass.text(area.x + 2, area.y + 2, &text, theme::TEXT);
        let removed = plant
            .gear()
            .filter(|(_, g)| {
                let unit = Plant::cooler_of(registry, g).or(Plant::water_unit(registry, g));
                g.installed && unit.is_some_and(|u| removes_heat(u.role))
            })
            .fold(0u32, |sum, (_, g)| sum.saturating_add(g.climate.cooling_w));
        let pue = power
            .pue_hundredths()
            .map_or_else(|| "-".to_owned(), hundredths);
        let text = fill(
            strings,
            "ui.cooling.balance",
            &[&kw(power.it_watts()), &kw(removed), &pue],
        );
        pass.text(area.x + 2, area.y + 2 + Font::LINE, &text, theme::TEXT);
    }

    /// What is said of a heat wave that has been forecast or is under way.
    fn heat_wave_line(&self, game: &GameState) -> Option<String> {
        let today = game.day_number();
        let wave = game.weather().forecast(today).next()?;
        let hottest = temperature_rise(wave.extra);
        Some(if wave.on(today) {
            let left = (wave.from_day + u64::from(wave.days) - today).to_string();
            fill(&self.strings, "ui.cooling.wave_now", &[&hottest, &left])
        } else {
            let away = (wave.from_day - today).to_string();
            let days = wave.days.to_string();
            fill(
                &self.strings,
                "ui.cooling.wave_coming",
                &[&away, &days, &hottest],
            )
        })
    }

    pub(super) fn cooling_window(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        heat: bool,
        actions: &mut Vec<Action>,
    ) {
        let title = self.strings.get("ui.window.cooling");
        let area = pass.window(Screen::Cooling.id(), &title, theme::TITLE_GREEN);
        self.cooling_summary(pass, world, area);
        let mut top = area.y + 2 + Font::LINE * 2 + 3;
        if let Some(text) = self.heat_wave_line(world.game) {
            let text = pass.font().fit(&text, area.w - 4);
            pass.text(area.x + 2, top - 1, &text, theme::WARNING);
            top += Font::LINE;
        }
        if let Some(name) = self.cooling.arrived.clone() {
            // Until it stands somewhere, there is news of the free unit.
            let waiting = world.game.plant().stored().any(|(_, g)| {
                matches!(g.kind, Kind::Cooler(_)) && crate::gear::model(world.registry, g) == name
            });
            if waiting {
                let text = self.strings.with("ui.cooling.arrived", &name);
                for line in pass.font().wrap(&text, area.w - 4) {
                    pass.text(area.x + 2, top, &line, theme::HEADING);
                    top += Font::LINE;
                }
                top += 2;
            } else {
                self.cooling.arrived = None;
            }
        }
        let news = [
            (self.cooling.new_upkeep, "ui.upkeep.new_text"),
            (self.cooling.new_airflow, "ui.cooling.new_airflow"),
        ];
        if news.iter().any(|&(new, _)| new) {
            for (_, key) in news.into_iter().filter(|&(new, _)| new) {
                for line in pass.font().wrap(&self.strings.get(key), area.w - 4) {
                    pass.text(area.x + 2, top, &line, theme::HEADING);
                    top += Font::LINE;
                }
            }
            let rect = Rect::new(area.x, top + 1, 80, BUTTON);
            let text = self.strings.get("ui.upkeep.new_close");
            if pass.button(WidgetId("cooling.got_it", 0), rect, &text, false, "") {
                self.cooling.new_upkeep = false;
                self.cooling.new_airflow = false;
            }
            top += BUTTON + 4;
        }
        for (i, (tab, key)) in [
            (Tab::Units, "ui.cooling.tab.units"),
            (Tab::Racks, "ui.cooling.tab.racks"),
            (Tab::Rooms, "ui.cooling.tab.rooms"),
            (Tab::Water, "ui.cooling.tab.water"),
        ]
        .into_iter()
        .enumerate()
        {
            let rect = Rect::new(area.x + i as i32 * 58, top, 56, BUTTON);
            let text = self.strings.get(key);
            let id = WidgetId("cooling.tab", i as u32);
            if pass.button(id, rect, &text, self.cooling.tab == tab, "") {
                self.cooling.tab = tab;
            }
        }
        let rect = Rect::new(area.right() - 110, top, 110, BUTTON);
        let text = self.strings.get("ui.cooling.heat_map");
        let tip = self.strings.get("ui.cooling.heat_map_tip");
        if pass.button(WidgetId("cooling.heat", 0), rect, &text, heat, &tip) {
            actions.push(Action::SetHeatMap(!heat));
        }
        let rect = Rect::new(area.right() - 222, top, 110, BUTTON);
        let text = self.strings.get("ui.cooling.order");
        if pass.button(WidgetId("cooling.order", 0), rect, &text, false, "") {
            self.servers.show_parts("cooling_unit");
            actions.push(Action::Open(Screen::Servers));
        }
        let below = top + BUTTON + 3;
        let list = Rect::new(area.x, below, LIST_WIDTH, area.bottom() - below);
        let x = list.right() + 6;
        let details = Rect::new(x, below, area.right() - x, list.h);
        match self.cooling.tab {
            Tab::Units => {
                let chosen = self.cooling_units(pass, world, list);
                if let Some(id) = chosen {
                    self.cooling_unit(pass, world, details, id, actions);
                }
            }
            Tab::Racks => {
                let chosen = self.cooling_racks(pass, world, list);
                if let Some(id) = chosen {
                    self.cooling_rack(pass, world, details, id, actions);
                }
            }
            Tab::Water => {
                let whole = Rect::new(area.x, below, area.w, list.h);
                self.cooling_water(pass, world, whole);
            }
            Tab::Rooms => {
                let chosen = self.cooling_rooms(pass, world, list);
                if let Some(room) = chosen {
                    self.cooling_room(pass, world, details, &room, actions);
                }
            }
        }
    }

    /// The list of fans and units. Returns the one chosen.
    fn cooling_units(&mut self, pass: &mut Pass<'_>, world: &World<'_>, area: Rect) -> Option<u32> {
        let strings = &self.strings;
        let plant = world.game.plant();
        let mut units: Vec<(u32, &Gear)> = plant
            .gear()
            .filter(|(_, g)| matches!(g.kind, Kind::Cooler(_)))
            .collect();
        units.sort_by_key(|(id, g)| (g.place == Place::Store, *id));
        if units.is_empty() {
            let mut column = Column::new(area.inset(2));
            column.text(pass, &strings.get("ui.cooling.none"), theme::TEXT_SOFT);
            return None;
        }
        let at = self
            .cooling
            .unit
            .and_then(|c| units.iter().position(|u| u.0 == c))
            .unwrap_or(0);
        let clicked = pass.list(
            UNITS,
            area,
            TALL_ROW,
            units.len(),
            Some(at),
            |pass, i, row, _| {
                let (id, gear) = units[i];
                let name = format!(
                    "{}: {}",
                    label(strings, gear),
                    crate::gear::model(world.registry, gear)
                );
                let (under, bad) = unit_summary(world.registry, strings, world.game, id, gear);
                let carries_none = Plant::cooler_of(world.registry, gear)
                    .is_some_and(|u| u.role == CoolingRole::WaterTank || moves_moisture(u.role));
                let right = if gear.installed && !carries_none {
                    strings.with("ui.cooling.kw", &kw(gear.climate.cooling_w))
                } else {
                    String::new()
                };
                let mut colors = row_colors(i == at);
                if bad && i != at {
                    colors[1] = theme::WARNING;
                }
                tall_row(pass, row, colors, [&name, &right], &under);
            },
        );
        let chosen = units[clicked.unwrap_or(at)].0;
        self.cooling.unit = Some(chosen);
        Some(chosen)
    }

    /// What there is to know about a fan or unit, and what can be done.
    fn cooling_unit(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        id: u32,
        actions: &mut Vec<Action>,
    ) {
        let (registry, game) = (world.registry, world.game);
        let plant = game.plant();
        let Some(gear) = plant.item(id) else {
            return;
        };
        let Some(unit) = Plant::cooler_of(registry, gear) else {
            return;
        };
        let strings = &self.strings;
        let mut column = Column::new(area);
        column.text(pass, &label(strings, gear), theme::HEADING);
        column.text(pass, crate::gear::model(registry, gear), theme::TEXT_SOFT);
        let (state, bad) = unit_summary(registry, strings, game, id, gear);
        let color = if bad { theme::WARNING } else { theme::TEXT };
        column.text(pass, &state, color);
        if unit.role == CoolingRole::WaterTank {
            let litres = unit.tank_litres.to_string();
            let text = strings.with("ui.cooling.tank_holds", &litres);
            column.text(pass, &text, theme::TEXT);
        } else if gear.installed {
            column.text(pass, &doing(strings, unit.role, gear.climate), theme::TEXT);
            if unit.role.moves_air() {
                let text = strings.with("ui.cooling.senses", &temperature(gear.climate.inlet));
                column.text(pass, &text, theme::TEXT);
            }
        }
        if gear.installed
            && is_room_unit(unit.role)
            && let Some(tile) = plant.tile_of(id)
        {
            let vents = plant.duct_vents(registry, game.campus(), tile);
            let key = if vents.supply.is_empty() && vents.returns.is_empty() {
                "ui.cooling.reach_room"
            } else {
                "ui.cooling.reach_ducts"
            };
            let counts = [vents.supply.len(), vents.returns.len()].map(|n| n.to_string());
            let text = fill(strings, key, &[&counts[0], &counts[1]]);
            for line in pass.font().wrap(&text, area.w) {
                column.text(pass, &line, theme::TEXT_SOFT);
            }
            if vents.one_sided > 0 {
                let percent = ONE_SIDED_PERCENT.to_string();
                let text = strings.with("ui.cooling.one_sided", &percent);
                for line in pass.font().wrap(&text, area.w) {
                    column.text(pass, &line, theme::WARNING);
                }
            }
        }
        column.gap();

        let wall = unit.role.hangs();
        if gear.place == Place::Store {
            let key = placing_key(unit.role, unit.roof);
            column.text(pass, &strings.get(key), theme::TEXT_SOFT);
            let text = strings.with("ui.servers.place", &label(strings, gear));
            if column.button(pass, WidgetId("cooling.place", 0), &text, true, "") {
                actions.push(Action::PickTool(Some(Tool::Place { gear: id, wall })));
                actions.push(Action::Close(Screen::Cooling));
            }
            return;
        }

        if unit.role.takes_power() {
            self.run_modes(pass, &mut column, (id, unit.role, gear.mode), actions);
        }
        let care = Plant::care_sort(registry, gear);
        if let Some(sort) = care {
            let strings = &self.strings;
            let key = if self.cooling.upkeep {
                "ui.cooling.show_connections"
            } else {
                "ui.cooling.show_upkeep"
            };
            let widget = WidgetId("cooling.upkeep", 0);
            if column.button(pass, widget, &strings.get(key), true, "") {
                self.cooling.upkeep = !self.cooling.upkeep;
            }
            if self.cooling.upkeep {
                let (state, warn) = super::power::care_state(strings, world, id);
                let color = if warn { theme::WARNING } else { theme::MONEY };
                column.text(pass, &state, color);
                super::power::care_controls(strings, pass, world, &mut column, (id, sort), actions);
                return;
            }
        }
        let strings = &self.strings;

        if unit.role.takes_power() {
            match plant.link_at(End::Input { pdu: id }) {
                Some((number, link)) => {
                    let from = crate::gear::end_label(strings, game, link.a);
                    let panel = match link.a {
                        End::Breaker { panel, .. } => label_of(strings, game, panel),
                        _ => String::new(),
                    };
                    let breaker = link.breaker.as_ref().map_or("?", |b| name_of(registry, b));
                    let key = if link.installed {
                        "ui.cooling.circuit"
                    } else {
                        "ui.cooling.circuit_waiting"
                    };
                    let text = fill(strings, key, &[&panel, &from, breaker]);
                    column.text(pass, &text, theme::TEXT);
                    if link.trip.tripped {
                        let text = strings.get("ui.state.tripped");
                        column.text(pass, &text, theme::WARNING);
                        let text = strings.get("ui.power.reset");
                        if column.button(pass, WidgetId("cooling.reset", 0), &text, true, "") {
                            actions.push(Action::Issue(Command::ResetBreaker { link: number }));
                        }
                    }
                    let text = strings.get("ui.cooling.remove_circuit");
                    if column.button(pass, WidgetId("cooling.unwire", 0), &text, true, "") {
                        actions.push(Action::Issue(Command::Disconnect {
                            links: vec![number],
                        }));
                    }
                }
                None => {
                    let text = strings.get("ui.cooling.no_circuit");
                    column.text(pass, &text, theme::WARNING);
                    let panels: Vec<(u32, LinkSpec)> = plant
                        .gear()
                        .filter(|(_, g)| {
                            matches!(g.kind, Kind::Panel(_)) && g.place != Place::Store
                        })
                        .filter_map(|(panel, _)| {
                            plant
                                .circuit_for(registry, game.campus(), id, panel, game.date())
                                .map(|spec| (panel, spec))
                        })
                        .take(OFFERED)
                        .collect();
                    if panels.is_empty() {
                        let text = strings.get("ui.cooling.no_place_on_panels");
                        column.text(pass, &text, theme::TEXT_SOFT);
                    }
                    for (i, (panel, spec)) in panels.into_iter().enumerate() {
                        let name = label_of(strings, game, panel);
                        let text = strings.with("ui.cooling.wire", &name);
                        let widget = WidgetId("cooling.wire", i as u32);
                        connect_button(
                            pass,
                            &mut column,
                            strings,
                            world,
                            widget,
                            text,
                            vec![spec],
                            actions,
                        );
                    }
                }
            }
        }

        if unit.role.needs_condenser() {
            column.gap();
            match plant.link_at(End::Coil { gear: id }) {
                Some((number, link)) => {
                    let to = crate::gear::end_label(strings, game, link.b);
                    let length = locale::metres(link.length_m.into());
                    let key = if link.installed {
                        "ui.cooling.lines"
                    } else {
                        "ui.cooling.lines_waiting"
                    };
                    let text = fill(strings, key, &[&to, &length]);
                    column.text(pass, &text, theme::TEXT);
                    let text = strings.get("ui.cooling.remove_lines");
                    if column.button(pass, WidgetId("cooling.unline", 0), &text, true, "") {
                        actions.push(Action::Issue(Command::Disconnect {
                            links: vec![number],
                        }));
                    }
                }
                None => {
                    let text = strings.get("ui.cooling.state.no_lines");
                    column.text(pass, &text, theme::WARNING);
                    if game.level_of(Skill::Cooling) != Complexity::Technician {
                        let text = strings.get("ui.cooling.lines_by_hand");
                        column.text(pass, &text, theme::TEXT_SOFT);
                    }
                    let offered = plant.plan_lines(registry, id);
                    if offered.is_empty() {
                        let text = strings.get("ui.cooling.no_condenser");
                        column.text(pass, &text, theme::TEXT_SOFT);
                    }
                    for (i, spec) in offered.into_iter().take(OFFERED).enumerate() {
                        let name = match spec.b {
                            End::Condenser { gear, .. } => label_of(strings, game, gear),
                            _ => String::new(),
                        };
                        let text = strings.with("ui.cooling.run_lines", &name);
                        let widget = WidgetId("cooling.lines", i as u32);
                        connect_button(
                            pass,
                            &mut column,
                            strings,
                            world,
                            widget,
                            text,
                            vec![spec],
                            actions,
                        );
                    }
                }
            }
        }

        if unit.role.on_water_loop() {
            column.gap();
            self.cooling_pipes(pass, world, &mut column, (id, unit.connections), actions);
        }
        let strings = &self.strings;
        if matches!(unit.role, CoolingRole::Tower | CoolingRole::Evaporative) {
            let text = strings.get("ui.cooling.uses_water");
            column.text(pass, &text, theme::TEXT_SOFT);
        }

        if unit.role == CoolingRole::Condenser {
            let served: Vec<String> = plant
                .links()
                .filter_map(|(_, l)| match (l.a, l.b) {
                    (End::Coil { gear }, End::Condenser { gear: to, .. }) if to == id => {
                        Some(label_of(strings, game, gear))
                    }
                    _ => None,
                })
                .collect();
            let counts = [served.len().to_string(), unit.circuits.to_string()];
            let text = fill(strings, "ui.cooling.served", &[&counts[0], &counts[1]]);
            column.text(pass, &text, theme::TEXT);
            for name in served {
                column.text(pass, &name, theme::TEXT_SOFT);
            }
        }

        column.gap();
        let text = strings.get("ui.cooling.move");
        if column.button(pass, WidgetId("cooling.move", 0), &text, true, "") {
            actions.push(Action::PickTool(Some(Tool::Move { gear: id, wall })));
            actions.push(Action::Close(Screen::Cooling));
        }
    }

    /// The buttons that have a unit run, stand by or stay off.
    fn run_modes(
        &self,
        pass: &mut Pass<'_>,
        column: &mut Column,
        (id, role, mode): (u32, CoolingRole, RunMode),
        actions: &mut Vec<Action>,
    ) {
        let modes: Vec<RunMode> = RunMode::ALL
            .into_iter()
            .filter(|&m| m != RunMode::Standby || may_stand_by(role))
            .collect();
        if column.room() < BUTTON {
            return;
        }
        let each = column.area.w / modes.len() as i32;
        for (i, to) in modes.into_iter().enumerate() {
            let (key, tip) = match to {
                RunMode::On => ("ui.cooling.mode.on", "ui.cooling.mode.on_tip"),
                RunMode::Standby => ("ui.cooling.mode.standby", "ui.cooling.mode.standby_tip"),
                RunMode::Off => ("ui.cooling.mode.off", "ui.cooling.mode.off_tip"),
            };
            let rect = Rect::new(column.area.x + i as i32 * each, column.y, each - 2, BUTTON);
            let widget = WidgetId("cooling.mode", i as u32);
            let (text, tip) = (self.strings.get(key), self.strings.get(tip));
            if pass.button(widget, rect, &text, mode == to, &tip) && mode != to {
                actions.push(Action::Issue(Command::SetRunMode { gear: id, mode: to }));
            }
        }
        column.y += BUTTON + 2;
    }

    /// The pipes of a unit on a chilled water loop, and those it could have.
    fn cooling_pipes(
        &self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        column: &mut Column,
        (id, connections): (u32, u8),
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let (registry, game) = (world.registry, world.game);
        let plant = game.plant();
        let (out, back) = plant.pipe_ports_used(id);
        let counts = [out.to_string(), back.to_string(), connections.to_string()];
        let text = fill(
            strings,
            "ui.cooling.pipes",
            &[&counts[0], &counts[1], &counts[2]],
        );
        column.text(pass, &text, theme::HEADING);
        // What it is joined to, with both pipes' numbers.
        let mut joined: BTreeMap<u32, Vec<(u32, bool, bool)>> = BTreeMap::new();
        for (number, link) in plant.links() {
            if let (End::Pipe { gear: a, back, .. }, End::Pipe { gear: b, .. }) = (link.a, link.b)
                && (a == id || b == id)
            {
                let other = if a == id { b } else { a };
                joined
                    .entry(other)
                    .or_default()
                    .push((number, back, link.works()));
            }
        }
        for (i, (&other, pipes)) in joined.iter().enumerate() {
            let name = label_of(strings, game, other);
            let both = [false, true]
                .iter()
                .all(|&side| pipes.iter().any(|p| p.1 == side));
            let sound = pipes.iter().all(|p| p.2);
            let key = match (both, sound) {
                (false, _) => "ui.cooling.pipe_one",
                (true, false) => "ui.cooling.pipe_waiting",
                (true, true) => "ui.cooling.pipe_both",
            };
            column.text(pass, &strings.with(key, &name), theme::TEXT);
            let text = strings.with("ui.cooling.remove_pipes", &name);
            let widget = WidgetId("cooling.unpipe", i as u32);
            if column.button(pass, widget, &text, true, "") {
                actions.push(Action::Issue(Command::Disconnect {
                    links: pipes.iter().map(|p| p.0).collect(),
                }));
            }
        }
        // By hand each pipe is run on its own.
        let by_hand = game.level_of(Skill::Cooling) != Complexity::Technician;
        let mut offered = 0;
        if by_hand {
            let joints = plant.pipe_joints(false);
            let half: Vec<u32> = joints
                .iter()
                .filter(|&(&(a, b), &pipes)| (a == id || b == id) && pipes != (true, true))
                .map(|(&(a, b), _)| if a == id { b } else { a })
                .collect();
            let partners = half.into_iter().chain(plant.pipe_partners(registry, id));
            let mut seen = Vec::new();
            for other in partners {
                if offered >= OFFERED * 2 || seen.contains(&other) {
                    continue;
                }
                seen.push(other);
                let has = joints
                    .get(&(id.min(other), id.max(other)))
                    .copied()
                    .unwrap_or_default();
                let name = label_of(strings, game, other);
                for (side, there, key) in [
                    (false, has.0, "ui.cooling.run_pipe_out"),
                    (true, has.1, "ui.cooling.run_pipe_back"),
                ] {
                    if there {
                        continue;
                    }
                    let Some(spec) = plant.pipe_to(registry, id, other, side) else {
                        continue;
                    };
                    let text = strings.with(key, &name);
                    let widget = WidgetId("cooling.pipe", offered as u32);
                    connect_button(
                        pass,
                        column,
                        strings,
                        world,
                        widget,
                        text,
                        vec![spec],
                        actions,
                    );
                    offered += 1;
                }
            }
        } else if joined.is_empty() {
            for other in plant.pipe_partners(registry, id) {
                let Some(pair) = plant.pipe_pair(registry, id, other) else {
                    continue;
                };
                let name = label_of(strings, game, other);
                let text = strings.with("ui.cooling.run_pipes", &name);
                let widget = WidgetId("cooling.pipe", offered as u32);
                connect_button(
                    pass,
                    column,
                    strings,
                    world,
                    widget,
                    text,
                    pair.to_vec(),
                    actions,
                );
                offered += 1;
                if offered >= OFFERED {
                    break;
                }
            }
        }
        if offered == 0 && joined.is_empty() {
            let text = strings.get("ui.cooling.no_pipe_partner");
            column.text(pass, &text, theme::TEXT_SOFT);
        }
    }

    /// The water: the line, the tanks, the weather ahead and each loop of
    /// chilled water.
    fn cooling_water(&mut self, pass: &mut Pass<'_>, world: &World<'_>, area: Rect) {
        let strings = &self.strings;
        let (registry, game) = (world.registry, world.game);
        let plant = game.plant();
        let mut lines: Vec<(String, Rgba)> = Vec::new();
        let supply = game.campus().capacity(Service::Water);
        if supply == 0 {
            lines.push((strings.get("ui.cooling.no_water_line"), theme::TEXT_SOFT));
        } else {
            let text = strings.with("ui.cooling.water_line", &supply.to_string());
            lines.push((text, theme::TEXT));
        }
        let water = plant.water();
        let held = (water.tank_ml / 1000).to_string();
        let room = plant.water_capacity(registry).to_string();
        let text = fill(strings, "ui.cooling.water_tanks", &[&held, &room]);
        lines.push((text, theme::TEXT));
        let hourly = (water.used_ml * 60 / 1000).to_string();
        let text = strings.with("ui.cooling.water_used", &hourly);
        lines.push((text, theme::TEXT));
        let outside = game.outside_temperature(registry);
        let wet = wet_bulb(registry, plant.region(), outside);
        let text = fill(
            strings,
            "ui.cooling.wet_bulb",
            &[&temperature(outside), &temperature(wet)],
        );
        lines.push((text, theme::TEXT_SOFT));
        let power = game.power_flow(registry);
        let loops = plant.water_loops(registry, &power, (outside, wet, derate(outside)));
        if loops.is_empty() {
            lines.push((strings.get("ui.cooling.no_loops"), theme::TEXT_SOFT));
        }
        for (i, found) in loops.iter().enumerate() {
            let count = [(i + 1).to_string(), found.members.len().to_string()];
            let text = fill(strings, "ui.cooling.loop", &[&count[0], &count[1]]);
            lines.push((text, theme::HEADING));
            let carried: u32 = found
                .members
                .iter()
                .filter_map(|&id| plant.item(id))
                .filter(|g| {
                    Plant::water_unit(registry, g).is_some_and(|u| u.role.uses_chilled_water())
                })
                .map(|g| g.climate.cooling_w)
                .sum();
            let small = |w: u64| kw(u32::try_from(w).unwrap_or(u32::MAX));
            let text = fill(
                strings,
                "ui.cooling.loop_load",
                &[&kw(carried), &small(found.capacity_w())],
            );
            let short = found.capacity_w() < found.asked_w;
            let color = if short { theme::WARNING } else { theme::TEXT };
            lines.push((text, color));
            let text = fill(
                strings,
                "ui.cooling.loop_parts",
                &[
                    &small(found.pump_w),
                    &small(found.air_chiller_w + found.water_chiller_w),
                    &small(found.free_w()),
                ],
            );
            lines.push((text, theme::TEXT_SOFT));
        }
        let mut column = Column::new(area.inset(2));
        for (text, color) in lines {
            column.text(pass, &text, color);
        }
    }

    /// The racks that stand, with the air they take in. Returns the one
    /// chosen.
    fn cooling_racks(&mut self, pass: &mut Pass<'_>, world: &World<'_>, area: Rect) -> Option<u32> {
        let strings = &self.strings;
        let (registry, game) = (world.registry, world.game);
        let plant = game.plant();
        let racks: Vec<(u32, &Gear)> = plant
            .gear()
            .filter(|(_, g)| {
                matches!(g.kind, Kind::Rack(_)) && matches!(g.place, Place::Floor { .. })
            })
            .collect();
        if racks.is_empty() {
            let mut column = Column::new(area.inset(2));
            column.text(pass, &strings.get("ui.cooling.no_racks"), theme::TEXT_SOFT);
            return None;
        }
        let at = self
            .cooling
            .rack
            .and_then(|c| racks.iter().position(|r| r.0 == c))
            .unwrap_or(0);
        let clicked = pass.list(
            RACKS,
            area,
            TALL_ROW,
            racks.len(),
            Some(at),
            |pass, i, row, _| {
                let (id, gear) = racks[i];
                let inlet = plant.rack_inlet(registry, game.campus(), id);
                let right = inlet.map_or_else(String::new, temperature);
                let (empty, of) = plant.empty_units(registry, id);
                let key = if gear.climate.blanked {
                    "ui.cooling.rack_blanked"
                } else {
                    "ui.cooling.rack_open"
                };
                let under = fill(strings, key, &[&empty.to_string(), &of.to_string()]);
                let colors = row_colors(i == at);
                tall_row(pass, row, colors, [&label(strings, gear), &right], &under);
            },
        );
        let chosen = racks[clicked.unwrap_or(at)].0;
        self.cooling.rack = Some(chosen);
        Some(chosen)
    }

    fn cooling_rack(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        id: u32,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let (registry, game) = (world.registry, world.game);
        let plant = game.plant();
        let Some(gear) = plant.item(id) else {
            return;
        };
        let mut column = Column::new(area);
        column.text(pass, &label(strings, gear), theme::HEADING);
        if let Some((front, back)) = plant.rack_air(game.campus(), id) {
            let text = fill(
                strings,
                "ui.cooling.rack_air",
                &[
                    &temperature(plant.air_at(front)),
                    &temperature(plant.air_at(back)),
                ],
            );
            column.text(pass, &text, theme::TEXT);
        }
        if let Some(inlet) = plant.rack_inlet(registry, game.campus(), id) {
            let text = strings.with("ui.cooling.rack_inlet", &temperature(inlet));
            column.text(pass, &text, theme::TEXT);
        }
        let framed = matches!(&gear.kind, Kind::Rack(part)
            if registry.rack.get(part).is_some_and(|r| !r.spec.item.enclosed));
        if framed {
            let text = strings.get("ui.cooling.open_frame");
            for line in pass.font().wrap(&text, area.w) {
                column.text(pass, &line, theme::TEXT_SOFT);
            }
        }
        column.gap();
        column.text(
            pass,
            &strings.get("ui.cooling.blanking_about"),
            theme::TEXT_SOFT,
        );
        let fitted = gear.climate.blanked;
        let command = Command::SetBlanking {
            rack: id,
            fitted: !fitted,
        };
        let quote = game.quote(registry, &command);
        let text = if fitted {
            strings.get("ui.cooling.blanking_remove")
        } else {
            let cost = utilities::charge(strings, quote.cost);
            strings.with("ui.cooling.blanking_fit", &cost)
        };
        let tip = quote
            .error
            .map_or_else(String::new, |e| strings.get(e.key()));
        let widget = WidgetId("cooling.blanking", 0);
        if column.button(pass, widget, &text, quote.error.is_none(), &tip) {
            actions.push(Action::Issue(command));
        }
        column.gap();
        let machines: Vec<(u32, &Gear)> = plant
            .mounted(id)
            .filter(|(_, g)| g.installed && g.kind.is_device())
            .collect();
        for (number, machine) in machines {
            let climate = machine.climate;
            let name = label_of(strings, game, number);
            if climate.dry_plate {
                let text = strings.with("ui.cooling.dry_plate", &name);
                column.text(pass, &text, theme::WARNING);
                continue;
            }
            let air = strings.with(stage_key(climate.stage), &temperature(climate.inlet));
            let text = format!("{name}: {air}");
            column.text(pass, &text, stage_color(climate.stage));
        }
        column.gap();
        self.rack_water(pass, world, &mut column, (id, gear), actions);
    }

    /// A rack's manifold or rear door, with its pipes, or those it could
    /// have.
    fn rack_water(
        &self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        column: &mut Column,
        (id, gear): (u32, &Gear),
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let (registry, game) = (world.registry, world.game);
        let fitted = gear.fitting.as_ref().and_then(|part| {
            let unit = &registry.cooling_unit.get(part)?.spec.item;
            Some((part, unit))
        });
        let Some((part, unit)) = fitted else {
            let text = strings.get("ui.cooling.rack_water_about");
            column.text(pass, &text, theme::TEXT_SOFT);
            let region = game.plant().region();
            let offered = registry
                .cooling_unit
                .iter()
                .filter(|(_, e)| {
                    e.spec.item.role.fits_a_rack() && e.spec.item.regions.contains(region)
                })
                .map(|(part, _)| part);
            for (i, part) in offered.enumerate() {
                let command = Command::SetRackWater {
                    rack: id,
                    part: Some(part.clone()),
                };
                let quote = game.quote(registry, &command);
                let cost = utilities::charge(strings, quote.cost);
                let name = name_of(registry, part);
                let text = fill(strings, "ui.cooling.fit", &[name, &cost]);
                let tip = quote
                    .error
                    .map_or_else(String::new, |e| strings.get(e.key()));
                let widget = WidgetId("cooling.fit", i as u32);
                if column.button(pass, widget, &text, quote.error.is_none(), &tip) {
                    actions.push(Action::Issue(command));
                }
            }
            return;
        };
        column.text(pass, name_of(registry, part), theme::HEADING);
        let state = gear.climate.state;
        let bad = !matches!(
            state,
            UnitState::Idle | UnitState::Working | UnitState::Full
        );
        let color = if bad { theme::WARNING } else { theme::TEXT };
        let text = strings.get(state_key_for(unit.role, state));
        column.text(pass, &text, color);
        if unit.role == CoolingRole::RearDoor {
            column.text(pass, &doing(strings, unit.role, gear.climate), theme::TEXT);
        }
        let command = Command::SetRackWater {
            rack: id,
            part: None,
        };
        let error = game.quote(registry, &command).error;
        let tip = error.map_or_else(String::new, |e| strings.get(e.key()));
        let text = strings.get("ui.cooling.unfit");
        let widget = WidgetId("cooling.unfit", 0);
        if column.button(pass, widget, &text, error.is_none(), &tip) {
            actions.push(Action::Issue(command));
        }
        self.cooling_pipes(pass, world, column, (id, unit.connections), actions);
    }
}

impl Hud {
    /// The list of walled rooms. Returns the tiles of the one chosen.
    fn cooling_rooms(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
    ) -> Option<Vec<Tile>> {
        let strings = &self.strings;
        let (registry, game) = (world.registry, world.game);
        let plant = game.plant();
        let rooms = rooms(registry, game.campus());
        if rooms.is_empty() {
            let mut column = Column::new(area.inset(2));
            column.text(pass, &strings.get("ui.cooling.no_rooms"), theme::TEXT_SOFT);
            return None;
        }
        let at = self
            .cooling
            .room
            .and_then(|c| rooms.iter().position(|r| r.contains(&c)))
            .unwrap_or(0);
        let level = game.level_of(Skill::Cooling);
        let clicked = pass.list(
            ROOMS,
            area,
            TALL_ROW,
            rooms.len(),
            Some(at),
            |pass, i, row, _| {
                let room = &rooms[i];
                let name = fill(
                    strings,
                    "ui.cooling.room",
                    &[&(i + 1).to_string(), &room.len().to_string()],
                );
                let air = room.iter().map(|&t| plant.air_at(t)).max();
                let right = air.map_or_else(String::new, temperature);
                let set = plant.setpoint(room, level);
                let under = held_at(strings, set);
                tall_row(pass, row, row_colors(i == at), [&name, &right], &under);
            },
        );
        let room = rooms.into_iter().nth(clicked.unwrap_or(at))?;
        self.cooling.room = room.first().copied();
        Some(room)
    }

    /// A room's air, what cools it, and what it is held to.
    fn cooling_room(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        room: &[Tile],
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let (registry, game) = (world.registry, world.game);
        let plant = game.plant();
        let Some(&first) = room.first() else {
            return;
        };
        let mut column = Column::new(area);
        let sum: i64 = room.iter().map(|&t| i64::from(plant.air_at(t))).sum();
        let mean = (sum / room.len().max(1) as i64) as i32;
        let warmest = room.iter().map(|&t| plant.air_at(t)).max().unwrap_or(mean);
        let text = fill(
            strings,
            "ui.cooling.room_air",
            &[&temperature(mean), &temperature(warmest)],
        );
        column.text(pass, &text, theme::TEXT);
        let damp = room_damp(plant, room);
        let key = if damp < *HARMLESS_DAMP.start() {
            "ui.cooling.room_dry"
        } else if damp > *HARMLESS_DAMP.end() {
            "ui.cooling.room_damp"
        } else {
            "ui.cooling.room_humidity"
        };
        let color = if HARMLESS_DAMP.contains(&damp) {
            theme::TEXT
        } else {
            theme::WARNING
        };
        let text = strings.with(key, &((damp + 5) / 10).to_string());
        column.text(pass, &text, color);
        let mut holds_damp = false;
        let cooling: Vec<String> = plant
            .gear()
            .filter(|(id, g)| g.installed && plant.tile_of(*id).is_some_and(|t| room.contains(&t)))
            .filter(|(_, g)| {
                Plant::cooler_of(registry, g).is_some_and(|u| {
                    holds_damp |= u.humidity_points > 0;
                    u.role.moves_air() || u.humidity_points > 0
                })
            })
            .map(|(_, g)| label(strings, g))
            .collect();
        if cooling.is_empty() {
            let text = strings.get("ui.cooling.room_uncooled");
            column.text(pass, &text, theme::WARNING);
        } else {
            let text = strings.with("ui.cooling.room_cooled_by", &cooling.join(", "));
            column.text(pass, &text, theme::TEXT_SOFT);
        }
        column.gap();

        let level = game.level_of(Skill::Cooling);
        let set = plant.setpoint(room, level);
        column.text(pass, &held_at(strings, set), theme::HEADING);
        if level == Complexity::Technician {
            let text = strings.get("ui.cooling.set_automatic");
            column.text(pass, &text, theme::TEXT_SOFT);
            return;
        }
        let key = if holds_damp {
            "ui.cooling.set_about"
        } else {
            "ui.cooling.nothing_holds_damp"
        };
        column.text(pass, &strings.get(key), theme::TEXT_SOFT);
        if level == Complexity::Expert {
            let rotates = plant.rotates(room);
            let text = strings.get("ui.cooling.take_turns");
            let tip = strings.get("ui.cooling.take_turns_tip");
            if column.button(pass, WidgetId("cooling.turns", 0), &text, true, &tip) {
                actions.push(Action::Issue(Command::SetRotation {
                    tile: first,
                    on: !rotates,
                }));
            }
            if rotates {
                let text = strings.get("ui.cooling.taking_turns");
                column.text(pass, &text, theme::MONEY);
            }
        }
        let chosen = plant.room_climate(room);
        let mut choose = |climate: RoomClimate| {
            actions.push(Action::Issue(Command::SetRoomClimate {
                tile: first,
                climate,
            }));
        };
        for (i, preset) in RoomPreset::ALL.into_iter().enumerate() {
            let on = match (level, chosen) {
                (Complexity::Engineer, Some(c)) => c.nearest_preset() == preset,
                (_, Some(c)) => c == RoomClimate::Preset(preset),
                (_, None) => false,
            };
            let to = preset.setpoint();
            let at = temperature(to.temperature);
            let text = fill(
                strings,
                preset_key(preset),
                &[&at, &to.humidity.to_string()],
            );
            let widget = WidgetId("cooling.preset", i as u32);
            if column.toggle(pass, widget, &text, on) && !on {
                choose(RoomClimate::Preset(preset));
            }
        }
        if level != Complexity::Expert {
            return;
        }
        let steps = [
            ("ui.cooling.set_colder", -1_000, 0),
            ("ui.cooling.set_warmer", 1_000, 0),
            ("ui.cooling.set_drier", 0, -5),
            ("ui.cooling.set_damper", 0, 5),
        ];
        for (i, (key, warmer, damper)) in steps.into_iter().enumerate() {
            let to = Setpoint {
                temperature: set.temperature + warmer,
                humidity: set.humidity.saturating_add_signed(damper),
            };
            let widget = WidgetId("cooling.step", i as u32);
            let allowed =
                SET_TEMPERATURES.contains(&to.temperature) && SET_HUMIDITIES.contains(&to.humidity);
            if column.button(pass, widget, &strings.get(key), allowed, "") {
                choose(RoomClimate::Exact(to));
            }
        }
    }
}

/// What a room is held to.
fn held_at(strings: &Strings, set: Setpoint) -> String {
    let at = temperature(set.temperature);
    fill(
        strings,
        "ui.cooling.held_at",
        &[&at, &set.humidity.to_string()],
    )
}

fn preset_key(preset: RoomPreset) -> &'static str {
    match preset {
        RoomPreset::Cold => "ui.cooling.preset.cold",
        RoomPreset::Colder => "ui.cooling.preset.colder",
        RoomPreset::Coldest => "ui.cooling.preset.coldest",
    }
}

/// What to say about where a stored fan or unit goes.
fn placing_key(role: CoolingRole, roof: bool) -> &'static str {
    match role {
        CoolingRole::ExhaustFan => "ui.cooling.goes.exhaust_fan",
        CoolingRole::WallUnit => "ui.cooling.goes.wall_unit",
        CoolingRole::IndoorUnit => "ui.cooling.goes.indoor_unit",
        CoolingRole::Crac => "ui.cooling.goes.crac",
        CoolingRole::Condenser if roof => "ui.cooling.goes.roof",
        CoolingRole::Condenser => "ui.cooling.goes.condenser",
        CoolingRole::Rooftop => "ui.cooling.goes.roof",
        CoolingRole::Evaporative => "ui.cooling.goes.exhaust_fan",
        CoolingRole::Chiller | CoolingRole::Tower | CoolingRole::DryCooler if roof => {
            "ui.cooling.goes.roof"
        }
        CoolingRole::Chiller | CoolingRole::Tower | CoolingRole::DryCooler => {
            "ui.cooling.goes.yard"
        }
        CoolingRole::WaterTank => "ui.cooling.goes.yard",
        CoolingRole::Pump => "ui.cooling.goes.pump",
        CoolingRole::WaterChiller | CoolingRole::Crah => "ui.cooling.goes.crac",
        CoolingRole::InRow | CoolingRole::InRowWater => "ui.cooling.goes.in_row",
        CoolingRole::Cdu | CoolingRole::Humidifier | CoolingRole::Dehumidifier => {
            "ui.cooling.goes.floor"
        }
        CoolingRole::Manifold | CoolingRole::RearDoor => "ui.cooling.goes.rack",
    }
}

/// A button that runs a cable, saying its price, or why it cannot be run.
#[allow(clippy::too_many_arguments)]
fn connect_button(
    pass: &mut Pass<'_>,
    column: &mut Column,
    strings: &Strings,
    world: &World<'_>,
    id: WidgetId,
    text: String,
    links: Vec<LinkSpec>,
    actions: &mut Vec<Action>,
) {
    let command = Command::Connect { links };
    let quote = world.game.quote(world.registry, &command);
    let (text, tip) = match quote.error {
        None => (
            format!("{text}: {}", utilities::charge(strings, quote.cost)),
            String::new(),
        ),
        Some(error) => (text, strings.get(error.key())),
    };
    if column.button(pass, id, &text, quote.error.is_none(), &tip) {
        actions.push(Action::Issue(command));
    } else if quote.error.is_some() {
        column.text(pass, &tip, theme::WARNING);
    }
}

/// The name of the unit that came with an older save.
pub fn arrived_unit(registry: &Registry, game: &GameState) -> Option<String> {
    game.plant()
        .stored()
        .find(|(_, g)| Plant::cooler_of(registry, g).is_some_and(|u| u.starter))
        .map(|(_, g)| crate::gear::model(registry, g).to_owned())
}
