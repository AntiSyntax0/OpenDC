//! The panel beside the rack: what is picked and what can be done with it.

use opendc_data::defs::{PortType, SpanningTree};
use opendc_data::geom::Tile;
use opendc_sim::business::everyday_kpps;
use opendc_sim::plant::{DeviceState, End, Gear, Kind, Link, LinkClass, Place, Placement, Task};
use opendc_sim::plant::{HeatStage, MAX_GROUP};
use opendc_sim::{Command, CommandError, Complexity, GameState, Money, Skill};
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::cabling::{self, Choices};
use super::{Live, Selection};
use crate::catalog::{bandwidth, money, quantity};
use crate::gear::{end_label, label, model, tech_status, wait_label};
use crate::hud::column::Column;
use crate::hud::words::{fill, name_of};
use crate::hud::{Action, Hud, Screen, World};
use crate::tools::Tool;

const CHOICE_ROW: i32 = 22;
const SMALL_ROW: i32 = 14;
const STORED: WidgetId = WidgetId("rack.stored", 0);
const CHOICES: WidgetId = WidgetId("rack.choices", 0);
const CABLES: WidgetId = WidgetId("rack.cables", 0);

/// What the choices depend on. They are worked out again when any of it
/// changes.
#[derive(Clone, PartialEq, Eq)]
struct Key {
    ends: (End, End),
    via: Vec<Tile>,
    tick: u64,
    cash: Money,
    links: usize,
    spares: u32,
}

pub struct Cache {
    key: Key,
    choices: Choices,
}

/// The name of the client a unit is kept for.
pub(super) fn rented_by(game: &GameState, rack: u32, unit: u8) -> Option<&str> {
    let business = game.business();
    let (client, _) = business.spans_in(rack).find(|(_, span)| {
        unit >= span.unit && u16::from(unit) < u16::from(span.unit) + u16::from(span.units)
    })?;
    business.client(client).map(|c| c.name.as_str())
}

/// A wrapped list of buttons, one to a row.
fn button_list(pass: &mut Pass<'_>, id: WidgetId, rect: Rect, labels: &[String]) -> Option<usize> {
    pass.list(
        id,
        rect,
        SMALL_ROW,
        labels.len(),
        Some(usize::MAX),
        |pass, i, row, _| {
            let text = pass.font().fit(&labels[i], row.w - 6);
            pass.text(row.x + 3, row.y + 4, &text, theme::TEXT);
        },
    )
}

impl Hud {
    pub(super) fn rack_context(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        rack: u32,
        live: &Live,
        actions: &mut Vec<Action>,
    ) {
        let mut column = Column::new(area);
        if !self.bulk.picked.is_empty() {
            let count = self.bulk.picked.len().to_string();
            let text = self.strings.with("ui.rack.cable_picked", &count);
            let tip = self.strings.get("ui.rack.cable_picked_tip");
            let id = WidgetId("rack.cable_picked", 0);
            if column.button(pass, id, &text, true, &tip) {
                actions.push(Action::Open(Screen::Cabling));
            }
        }
        if let Some(id) = self.racks.moving {
            self.moving_gear(pass, world, &mut column, rack, id, actions);
            return;
        }
        match (self.racks.first, self.racks.second) {
            (Some(a), Some(b)) => self.cable_choices(pass, world, &mut column, a, b, actions),
            (Some(a), None) => self.first_end(pass, world, &mut column, a),
            _ => match self.racks.selection {
                Selection::Rack => self.about_rack(pass, world, &mut column, rack, live, actions),
                Selection::Unit(unit) if rented_by(world.game, rack, unit).is_some() => {
                    let heading = self.strings.with("ui.rack.unit", &unit.to_string());
                    column.text(pass, &heading, theme::HEADING);
                    if let Some(name) = rented_by(world.game, rack, unit) {
                        let text = self.strings.with("ui.rack.rented_to", name);
                        column.text(pass, &text, theme::TEXT);
                    }
                }
                Selection::Unit(unit) => {
                    let places = [Place::Rack { rack, unit }];
                    let heading = self.strings.with("ui.rack.unit", &unit.to_string());
                    self.empty_place(pass, world, &mut column, &heading, &places, actions);
                }
                Selection::Side(slot) => {
                    let number = (slot + 1).to_string();
                    let heading = self.strings.with("ui.rack.side_slot", &number);
                    let places = [Place::Side { rack, slot }];
                    self.empty_place(pass, world, &mut column, &heading, &places, actions);
                }
                Selection::Gear(id) => {
                    self.about_gear(pass, world, &mut column, id, live, actions);
                }
                Selection::Link(id) => {
                    self.about_link(pass, world, &mut column, id, live, actions);
                }
            },
        }
    }

    /// Choosing where in a rack to move something, and what that would do.
    fn moving_gear(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        column: &mut Column,
        rack: u32,
        id: u32,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let Some(gear) = world.game.plant().item(id) else {
            return;
        };
        let heading = strings.with("ui.move.heading", &label(strings, gear));
        column.text(pass, &heading, theme::HEADING);
        column.text(pass, model(world.registry, gear), theme::TEXT_SOFT);
        column.gap();
        let place = match self.racks.selection {
            Selection::Unit(unit) => Some(Place::Rack { rack, unit }),
            Selection::Side(slot) => Some(Place::Side { rack, slot }),
            _ => None,
        };
        let mut done = false;
        if let Some(place) = place {
            let command = Command::Move { gear: id, place };
            let quote = world.game.quote(world.registry, &command);
            let report = world
                .game
                .move_report(world.registry, Placement { gear: id, place });
            let text = strings.with("ui.move.here", &money(quote.cost));
            let key = WidgetId("rack.move_here", 0);
            if column.button(pass, key, &text, quote.error.is_none(), "") {
                actions.push(Action::Issue(command));
                done = true;
            }
            match (quote.error, report) {
                (Some(error), _) => {
                    column.text(pass, &strings.get(error.key()), theme::WARNING);
                }
                (None, Some(report)) => {
                    for line in crate::hud::cable_lines(strings, report) {
                        let color = if report.dropped > 0 {
                            theme::WARNING
                        } else {
                            theme::TEXT
                        };
                        column.text(pass, &line, color);
                    }
                }
                (None, None) => {}
            }
        } else {
            column.text(pass, &strings.get("ui.move.pick_unit"), theme::TEXT);
        }
        column.gap();
        let text = strings.get("ui.move.cancel");
        let cancel = column.button(pass, WidgetId("rack.move_cancel", 0), &text, true, "");
        if done || cancel {
            self.racks.moving = None;
            self.racks.selection = Selection::Gear(id);
        }
    }

    fn about_rack(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        column: &mut Column,
        rack: u32,
        live: &Live,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let (registry, plant) = (world.registry, world.game.plant());
        let Some(gear) = plant.item(rack) else {
            return;
        };
        // What is typed is kept until the field is left.
        let shown = label(strings, gear);
        let renaming = &mut self.racks.renaming;
        if renaming.as_ref().is_none_or(|(n, _)| *n != rack) {
            *renaming = Some((rack, shown.clone()));
        }
        if let Some((_, name)) = renaming {
            let tip = strings.get("ui.rack.rename");
            let id = WidgetId("rack.name", rack);
            if !column.field(pass, id, name, &tip) && *name != shown {
                let mut typed = name.trim().to_owned();
                // The number is not a name of its own.
                if typed == strings.with("ui.gear.rack", &gear.number.to_string()) {
                    typed.clear();
                }
                let unchanged = typed == gear.name;
                let command = Command::RenameRack { rack, name: typed };
                if !unchanged && world.game.quote(registry, &command).error.is_none() {
                    actions.push(Action::Issue(command));
                    *renaming = None;
                } else {
                    name.clone_from(&shown);
                }
            }
        }
        // A color to tell the rack by, on its frame in the room.
        let tag = world.game.style().tag(rack).cloned().unwrap_or_default();
        let at = column.y;
        let label = strings.get("ui.rack.tag");
        pass.text(column.area.x, at + 2, &label, theme::TEXT_SOFT);
        let left = column.area.x + (pass.font().width(&label) + 6).max(34);
        // The swatches shrink to fit a narrow panel or a long label.
        let colors = i32::from(opendc_sim::style::PALETTE_SIZE);
        let step = ((column.area.right() - left - 13) / colors).clamp(6, 11);
        let usual = Rect::new(left, at, 10, 10);
        let (over, clicked) = pass.region(
            WidgetId("rack.tag", 99),
            usual,
            &strings.get("ui.rack.tag_none"),
        );
        pass.fill(
            usual.inset(-1),
            if tag.color.is_none() || over {
                theme::TEXT
            } else {
                theme::DARK
            },
        );
        pass.fill(usual, theme::WELL);
        if clicked && tag.color.is_some() {
            let tag = opendc_sim::style::Tag {
                color: None,
                ..tag.clone()
            };
            actions.push(Action::Issue(Command::Style(
                opendc_sim::style::StyleChange::Gear { gear: rack, tag },
            )));
        }
        for c in 0..opendc_sim::style::PALETTE_SIZE {
            let rect = Rect::new(left + 13 + i32::from(c) * step, at, step - 1, 10);
            let (over, clicked) = pass.region(WidgetId("rack.tag", u32::from(c)), rect, "");
            if tag.color == Some(c) || over {
                pass.fill(rect.inset(-1), theme::TEXT);
            }
            pass.fill(rect, crate::palette::color(c));
            if clicked && tag.color != Some(c) {
                let tag = opendc_sim::style::Tag {
                    color: Some(c),
                    ..tag.clone()
                };
                actions.push(Action::Issue(Command::Style(
                    opendc_sim::style::StyleChange::Gear { gear: rack, tag },
                )));
            }
        }
        column.y += 14;
        column.text(pass, model(registry, gear), theme::HEADING);
        column_from(pass, column, registry, strings, gear);
        let used: u32 = plant
            .mounted(rack)
            .filter(|(_, g)| matches!(g.place, Place::Rack { .. }))
            .map(|(_, g)| u32::from(plant.height_of(registry, g)))
            .sum();
        let units = match &gear.kind {
            Kind::Rack(part) => registry.rack.get(part).map_or(0, |r| r.spec.item.units),
            _ => 0,
        };
        let text = fill(
            strings,
            "ui.rack.used",
            &[&used.to_string(), &units.to_string()],
        );
        column.text(pass, &text, theme::TEXT);
        let watts: u32 = plant
            .mounted(rack)
            .filter_map(|(id, _)| live.power.devices.get(&id))
            .map(|d| d.watts)
            .sum();
        let text = strings.with("ui.rack.draws", &quantity("watts", watts.into()));
        column.text(pass, &text, theme::TEXT);
        if !gear.installed {
            let text = self.gear_state(world, rack, gear, live);
            column.text(pass, &text, theme::WARNING);
        }
        column.gap();
        let text = self.strings.get("ui.rack.cable_rack");
        let tip = self.strings.get("ui.rack.cable_rack_tip");
        let id = WidgetId("rack.cable_rack", 0);
        let any = plant.mounted(rack).next().is_some();
        if column.button(pass, id, &text, any, &tip) {
            actions.push(self.cable_rack(world, rack));
        }
        let strings = &self.strings;
        let business = world.game.business();
        let renting = business.rents_out(rack);
        let command = Command::SetColoRack { rack, on: !renting };
        let error = world.game.quote(registry, &command).error;
        let text = strings.get("ui.rack.colo");
        if column.toggle(pass, WidgetId("rack.colo", 0), &text, renting) && error.is_none() {
            actions.push(Action::Issue(command));
        }
        if renting {
            let sold: u32 = business
                .spans_in(rack)
                .map(|(_, span)| u32::from(span.units))
                .sum();
            let text = strings.with("ui.rack.colo_sold", &sold.to_string());
            column.text(pass, &text, theme::TEXT_SOFT);
        }
        column.gap();
        if let Some(status) = tech_status(strings, world.game) {
            column.text(pass, &status, theme::HEADING);
            column.gap();
        }

        let stored: Vec<u32> = plant
            .stored()
            .filter(|(_, g)| !matches!(g.kind, Kind::Rack(_) | Kind::Panel(_) | Kind::Client(_)))
            .map(|(id, _)| id)
            .collect();
        let rented: Vec<(u8, u8)> = world
            .game
            .business()
            .spans_in(rack)
            .map(|(_, span)| (span.unit, span.units))
            .collect();
        let items = plant.plan_mount(registry, world.game.campus(), rack, &stored, &rented);
        let count = items.len().to_string();
        let text = strings.with("ui.rack.mount_all", &count);
        let tip = strings.get("ui.rack.mount_all_tip");
        let id = WidgetId("rack.mount_all", 0);
        if column.button(pass, id, &text, !items.is_empty(), &tip) {
            actions.push(Action::Issue(Command::Install { items }));
        }
        // The whole rack flat out, or back to idle.
        let testing = plant.mounted(rack).any(|(_, g)| g.load_test);
        let busy = plant
            .mounted(rack)
            .any(|(_, g)| matches!(g.kind, Kind::Server { .. }) || g.kind.is_switch());
        let key = if testing {
            "ui.rack.stop_test"
        } else {
            "ui.rack.test_all"
        };
        let id = WidgetId("rack.test", 0);
        let tip = strings.get("ui.rack.test_tip");
        if column.button(pass, id, &strings.get(key), busy, &tip) {
            actions.push(Action::Issue(Command::SetLoadTest {
                gear: rack,
                on: !testing,
            }));
        }
        // Offered wherever it stands, unless clients are in it.
        let rented = world.game.business().spans_in(rack).next().is_some();
        let tip = if rented {
            strings.get(CommandError::RackRented.key())
        } else {
            strings.get("ui.move.rack_tip")
        };
        let text = strings.get("ui.move.rack");
        if column.button(pass, WidgetId("rack.move", 0), &text, !rented, &tip) {
            let tool = Tool::Move {
                gear: rack,
                wall: false,
            };
            actions.push(Action::PickTool(Some(tool)));
            actions.push(Action::Close(Screen::Rack));
        }
        let id = WidgetId("rack.remove", 0);
        let command = Command::Remove { gear: vec![rack] };
        let error = world.game.quote(registry, &command).error;
        let tip = error.map_or_else(String::new, |e| strings.get(e.key()));
        if column.button(
            pass,
            id,
            &strings.get("ui.rack.remove_rack"),
            error.is_none(),
            &tip,
        ) {
            actions.push(Action::Issue(command));
        }
        column.gap();
        column.text(pass, &strings.get("ui.rack.how"), theme::TEXT_SOFT);
    }

    /// Offers what in the store would fit an empty place.
    fn empty_place(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        column: &mut Column,
        heading: &str,
        places: &[Place],
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let (registry, plant) = (world.registry, world.game.plant());
        column.text(pass, heading, theme::HEADING);
        let mut fits: Vec<(String, Placement)> = Vec::new();
        // Tower cases that would fit but for a rack shelf to stand on.
        let mut no_shelf: Vec<String> = Vec::new();
        for (gear, item) in plant.stored() {
            let mut shelf_short = false;
            for &place in places {
                let placement = Placement { gear, place };
                match plant.check_place(registry, world.game.campus(), placement) {
                    Ok(()) => {
                        let text = format!("{}: {}", label(strings, item), model(registry, item));
                        fits.push((text, placement));
                        shelf_short = false;
                        break;
                    }
                    Err(CommandError::NeedsRackShelf) => shelf_short = true,
                    Err(_) => {}
                }
            }
            if shelf_short {
                no_shelf.push(label(strings, item));
            }
        }
        if !no_shelf.is_empty() {
            no_shelf.dedup();
            let text = strings.with("ui.rack.tower_needs_shelf", &no_shelf.join(", "));
            column.text(pass, &text, theme::WARNING);
        }
        if fits.is_empty() {
            column.text(pass, &strings.get("ui.rack.nothing_fits"), theme::TEXT_SOFT);
            return;
        }
        column.text(pass, &strings.get("ui.rack.put_here"), theme::TEXT);
        let labels: Vec<String> = fits.iter().map(|f| f.0.clone()).collect();
        let rect = column.rest(0);
        if let Some(index) = button_list(pass, STORED, rect, &labels) {
            actions.push(Action::Issue(Command::Install {
                items: vec![fits[index].1],
            }));
        }
    }

    /// How a piece of gear is getting on.
    fn gear_state(&self, world: &World<'_>, id: u32, gear: &Gear, live: &Live) -> String {
        let strings = &self.strings;
        if !gear.installed {
            return match world
                .game
                .plant()
                .waits_for(world.game.campus(), Task::Install(id))
            {
                Some(wait) => wait_label(strings, wait),
                None => strings.get("ui.state.queued"),
            };
        }
        if gear.health.hung {
            return strings.get("ui.state.hung");
        }
        if world
            .game
            .plant()
            .down_for_work(world.registry, world.game.campus())
            == Some(id)
        {
            return strings.get("ui.state.repairs");
        }
        if let Some(device) = live.power.devices.get(&id) {
            return strings.get(match device.state {
                DeviceState::Running => "ui.state.running",
                DeviceState::Booting => "ui.state.booting",
                DeviceState::NoPower => "ui.state.no_power",
                DeviceState::SupplyOverload => "ui.state.supply_overload",
                DeviceState::Shed => "ui.state.shed",
                DeviceState::Overheated => "ui.state.overheated",
                DeviceState::SwitchedOff => "ui.state.switched_off",
            });
        }
        if let Some(circuit) = live.power.circuits.get(&id) {
            if gear.main.tripped {
                return strings.get("ui.state.strip_tripped");
            }
            if !circuit.live {
                return strings.get(if circuit.feed.is_some() {
                    "ui.state.feed_dead"
                } else {
                    "ui.state.no_feed"
                });
            }
            let load = fill(
                strings,
                "ui.state.amps",
                &[&amps(circuit.peak_ma()), &amps(circuit.rating_ma)],
            );
            if circuit.battery_capacity == 0 {
                return load;
            }
            let charge = circuit.battery_charge * 100 / circuit.battery_capacity;
            let key = if circuit.on_battery {
                "ui.state.on_battery"
            } else {
                "ui.state.battery"
            };
            return fill(strings, key, &[&load, &charge.to_string()]);
        }
        strings.get("ui.state.installed")
    }

    fn about_gear(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        column: &mut Column,
        id: u32,
        live: &Live,
        actions: &mut Vec<Action>,
    ) {
        let (registry, plant) = (world.registry, world.game.plant());
        let Some(gear) = plant.item(id) else {
            return;
        };
        let state = self.gear_state(world, id, gear, live);
        let strings = &self.strings;
        column.text(pass, &label(strings, gear), theme::HEADING);
        column.text(pass, model(registry, gear), theme::TEXT_SOFT);
        column_from(pass, column, registry, strings, gear);
        column.text(pass, &state, theme::TEXT);
        if gear.installed && live.power.devices.contains_key(&id) {
            let climate = gear.climate;
            let air = crate::locale::temperature(climate.inlet);
            let key = crate::hud::cooling::stage_key(climate.stage);
            let text = fill(strings, key, &[&air]);
            // A server that cannot be read still shows when it is hot.
            if crate::hud::health::readable(gear) || climate.stage > HeatStage::Warm {
                column.text(pass, &text, crate::hud::cooling::stage_color(climate.stage));
            } else {
                let text = strings.get("ui.health.no_readings");
                column.text(pass, &text, theme::TEXT_SOFT);
            }
        }
        if matches!(gear.kind, Kind::Server { .. }) {
            crate::hud::health::about(pass, strings, world, column, (id, gear), actions);
        }
        let text = strings.get("ui.why.button");
        let tip = strings.get("ui.why.tip");
        if column.button(pass, WidgetId("rack.why", 0), &text, true, &tip) {
            self.ask_why(id, actions);
        }
        let strings = &self.strings;
        if matches!(gear.kind, Kind::Pdu(_)) && gear.main.tripped {
            let text = strings.get("ui.power.reset_strip");
            if column.button(pass, WidgetId("rack.reset_strip", 0), &text, true, "") {
                actions.push(Action::Issue(Command::ResetMain { panel: id }));
            }
        }
        let is_device = gear.kind.is_device();
        let own = !matches!(gear.kind, Kind::Client(_));
        if is_device && gear.installed {
            let watts = live.power.devices.get(&id).map_or(0, |d| d.watts);
            let text = strings.with("ui.rack.draws", &quantity("watts", watts.into()));
            column.text(pass, &text, theme::TEXT);
            match live.network.online.get(&id) {
                Some(&speed) => {
                    let text = strings.with("ui.state.online", &bandwidth(speed.into()));
                    column.text(pass, &text, theme::MONEY);
                }
                None => column.text(pass, &strings.get("ui.state.offline"), theme::TEXT_SOFT),
            }
        }
        about_network(pass, strings, world, column, id, actions);
        if opendc_sim::plant::platform_of(registry, &gear.kind).is_some() && own {
            let modular = matches!(gear.kind, Kind::Chassis(_));
            let key = if modular {
                "ui.net.modules"
            } else {
                "ui.net.system"
            };
            let tip = strings.get(if modular {
                "ui.net.modules_tip"
            } else {
                "ui.net.system_tip"
            });
            let widget = WidgetId("rack.modules", 0);
            if column.button(pass, widget, &strings.get(key), true, &tip) {
                self.netbuild.show(Some(id));
                actions.push(Action::Open(Screen::NetBuild));
            }
        }
        column.gap();
        if is_device && own {
            let id_widget = WidgetId("rack.load", 0);
            let text = strings.get("ui.rack.load_test");
            if column.toggle(pass, id_widget, &text, gear.load_test) {
                actions.push(Action::Issue(Command::SetLoadTest {
                    gear: id,
                    on: !gear.load_test,
                }));
            }
        }
        if matches!(gear.kind, Kind::Server { .. }) {
            let text = strings.get("ui.arrays.button");
            let tip = strings.get("ui.arrays.button_tip");
            if column.button(pass, WidgetId("rack.arrays", 0), &text, true, &tip) {
                actions.push(Action::ShowArrays(Some(id)));
            }
        }
        if own {
            let text = strings.get("ui.move.gear");
            let tip = strings.get("ui.move.gear_tip");
            if column.button(pass, WidgetId("rack.move", 1), &text, true, &tip) {
                self.racks.moving = Some(id);
                // Nothing is picked as the new place yet.
                self.racks.cancel_cable();
                self.racks.selection = Selection::Rack;
            }
        }
        let strings = &self.strings;
        let command = Command::Remove { gear: vec![id] };
        let error = world.game.quote(registry, &command).error;
        let tip = match error {
            Some(error) => strings.get(error.key()),
            None => strings.get("ui.rack.remove_tip"),
        };
        let text = strings.get("ui.rack.remove");
        if column.button(
            pass,
            WidgetId("rack.remove", 1),
            &text,
            error.is_none(),
            &tip,
        ) {
            actions.push(Action::Issue(command));
        }

        let links: Vec<(u32, String)> = plant
            .links()
            .filter(|(_, l)| l.a.gear() == Some(id) || l.b.gear() == Some(id))
            .map(|(number, l)| {
                let (here, there) = if l.a.gear() == Some(id) {
                    (l.a, l.b)
                } else {
                    (l.b, l.a)
                };
                let text = format!(
                    "{} > {}",
                    short_port(strings, here),
                    end_label(strings, world.game, there)
                );
                (number, text)
            })
            .collect();
        if links.is_empty() {
            return;
        }
        let text = strings.with("ui.rack.cables", &links.len().to_string());
        column.text(pass, &text, theme::HEADING);
        let labels: Vec<String> = links.iter().map(|l| l.1.clone()).collect();
        let rect = column.rest(0);
        if let Some(index) = button_list(pass, CABLES, rect, &labels) {
            self.racks.selection = Selection::Link(links[index].0);
        }
    }

    fn link_state(&self, world: &World<'_>, id: u32, link: &Link, live: &Live) -> String {
        let strings = &self.strings;
        if !link.installed {
            return match world
                .game
                .plant()
                .waits_for(world.game.campus(), Task::Cable(id))
            {
                Some(wait) => wait_label(strings, wait),
                None => strings.get("ui.state.queued"),
            };
        }
        let expert =
            world.game.level_of(opendc_sim::Skill::Cabling) == opendc_sim::Complexity::Expert;
        if world.game.plant().replacing_cable(id) {
            return strings.get("ui.cables.replacing");
        }
        if !expert && link.fault.is_some() {
            return crate::hud::power::cable_state(strings, world, id, link).0;
        }
        if link.breaker.is_some() {
            return strings.get(if link.trip.tripped {
                "ui.state.tripped"
            } else if link.on {
                "ui.state.on"
            } else {
                "ui.state.off"
            });
        }
        // At the expert level nothing may give away which cable is the dead
        // one, so beside a failed cable none says how its link is.
        let suspect = expert
            && world.game.plant().failed_cables().any(|(_, l)| {
                [l.a.gear(), l.b.gear()]
                    .into_iter()
                    .flatten()
                    .any(|g| link.a.gear() == Some(g) || link.b.gear() == Some(g))
            });
        if suspect {
            return strings.get("ui.state.plugged_in");
        }
        if let Some(&speed) = live.network.links.get(&id) {
            let key = if live.network.standby.contains(&id) {
                "ui.state.standby"
            } else {
                "ui.state.link_up"
            };
            return strings.with(key, &bandwidth(speed.into()));
        }
        match LinkClass::of(crate::gear::medium_of(world.registry, &link.cable)) {
            LinkClass::Data => strings.get("ui.state.link_down"),
            _ => strings.get("ui.state.plugged_in"),
        }
    }

    fn about_link(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        column: &mut Column,
        id: u32,
        live: &Live,
        actions: &mut Vec<Action>,
    ) {
        let (registry, plant) = (world.registry, world.game.plant());
        let Some(link) = plant.link(id) else {
            return;
        };
        let state = self.link_state(world, id, link, live);
        let strings = &self.strings;
        let length = crate::locale::metres(link.length_m.into());
        let title = format!("{}, {length}", name_of(registry, &link.cable));
        column.text(pass, &title, theme::HEADING);
        let from = strings.with("ui.rack.from", &end_label(strings, world.game, link.a));
        column.text(pass, &from, theme::TEXT);
        let to = strings.with("ui.rack.to", &end_label(strings, world.game, link.b));
        column.text(pass, &to, theme::TEXT);
        for module in &link.modules {
            column.text(pass, name_of(registry, module), theme::TEXT_SOFT);
        }
        column.text(pass, &state, theme::TEXT);
        let together = live.network.bundles.values().find(|b| b.contains(&id));
        if let Some(together) = together {
            let text = strings.with("ui.net.together", &together.len().to_string());
            column.text(pass, &text, theme::TEXT);
        }
        column.gap();
        about_group(pass, strings, world, column, id, actions);
        super::vlans::about_cable(
            pass,
            strings,
            world,
            column,
            id,
            &mut self.racks.vlan_name,
            actions,
        );
        if !link.route.is_empty() {
            let tiles = link.route.len().to_string();
            let text = strings.with("ui.rack.show_route", &tiles);
            let tip = strings.get("ui.rack.show_route_tip");
            if column.button(pass, WidgetId("rack.show", 0), &text, true, &tip) {
                self.shown_link = Some(id);
                actions.push(Action::Close(Screen::Rack));
            }
        }
        let text = self.strings.get("ui.rack.test_replace");
        if column.button(
            pass,
            WidgetId("rack.cable_care", 0),
            &text,
            link.installed,
            "",
        ) {
            self.power.show_cables(link.a.gear(), Some(id));
            actions.push(Action::Open(crate::hud::Screen::Power));
        }
        let strings = &self.strings;
        let command = Command::Disconnect { links: vec![id] };
        let error = world.game.quote(registry, &command).error;
        let tip = match error {
            Some(error) => strings.get(error.key()),
            None => strings.get("ui.rack.disconnect_tip"),
        };
        let text = strings.get("ui.rack.disconnect");
        let widget = WidgetId("rack.disconnect", 0);
        if column.button(pass, widget, &text, error.is_none(), &tip) {
            actions.push(Action::Issue(command));
            self.racks.selection = Selection::Rack;
        }
    }

    /// One port is picked: says how to go on, and offers the internet ports,
    /// which are not in any rack.
    fn first_end(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        column: &mut Column,
        first: End,
    ) {
        let strings = &self.strings;
        let from = strings.with("ui.rack.from", &end_label(strings, world.game, first));
        column.text(pass, &from, theme::HEADING);
        let hint = match cabling::class_of(first, first) {
            LinkClass::Cord => "ui.rack.pick_power",
            _ => "ui.rack.pick_port",
        };
        column.text(pass, &strings.get(hint), theme::TEXT);
        column.gap();
        let cancel = strings.get("ui.rack.cancel");
        if column.button(pass, WidgetId("rack.cancel", 0), &cancel, true, "") {
            self.racks.cancel_cable();
            return;
        }
        if !matches!(first, End::Net { .. }) {
            return;
        }
        let campus = world.game.campus();
        let mut uplinks: Vec<(End, String)> = Vec::new();
        for (hookup, _) in campus.hookups() {
            let Some((count, port)) = campus.handoff(world.registry, hookup) else {
                continue;
            };
            for number in 0..count {
                let end = End::Uplink {
                    hookup,
                    port: number,
                };
                if cabling::could_join(world.registry, world.game, first, end) {
                    let speed = bandwidth(port.speed_mbps.into());
                    let shape = strings.value(shape(port.port));
                    let name = end_label(strings, world.game, end);
                    uplinks.push((end, format!("{name}: {shape} {speed}")));
                }
            }
        }
        if uplinks.is_empty() {
            return;
        }
        column.gap();
        column.text(pass, &strings.get("ui.rack.or_internet"), theme::TEXT);
        let labels: Vec<String> = uplinks.iter().map(|u| u.1.clone()).collect();
        let rect = column.rest(0);
        if let Some(index) = button_list(pass, STORED, rect, &labels) {
            self.racks.second = Some(uplinks[index].0);
            self.racks.via.clear();
            self.racks.option = 0;
        }
    }

    /// Both ports are picked: the cables that would do.
    fn cable_choices(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        column: &mut Column,
        a: End,
        b: End,
        actions: &mut Vec<Action>,
    ) {
        let plant = world.game.plant();
        let key = Key {
            ends: (a, b),
            via: self.racks.via.clone(),
            tick: world.game.tick(),
            cash: world.game.company().cash,
            links: plant.links().count(),
            spares: plant.spares().map(|s| s.1).sum(),
        };
        let cache = match self.racks.cache.take() {
            Some(cache) if cache.key == key => cache,
            _ => Cache {
                choices: cabling::choices(world.registry, world.game, a, b, &key.via),
                key,
            },
        };
        let strings = &self.strings;
        let from = strings.with("ui.rack.from", &end_label(strings, world.game, a));
        column.text(pass, &from, theme::HEADING);
        let to = strings.with("ui.rack.to", &end_label(strings, world.game, b));
        column.text(pass, &to, theme::HEADING);
        if !self.racks.via.is_empty() {
            let count = self.racks.via.len().to_string();
            let text = strings.with("ui.rack.via", &count);
            column.text(pass, &text, theme::TEXT_SOFT);
        }
        column.gap();

        let options = &cache.choices.options;
        let chosen = self.racks.option.min(options.len().saturating_sub(1));
        let routed = options
            .get(chosen)
            .is_some_and(|o| !o.link.route.is_empty());
        let can_route = routed
            || !self.racks.via.is_empty()
            || a.gear().and_then(|g| plant.tile_of(g)) != b.gear().and_then(|g| plant.tile_of(g));
        // Room for the buttons under the list.
        let below = 4 * 18 + 22;
        if options.is_empty() {
            column.text(pass, &strings.get("ui.rack.no_cable"), theme::WARNING);
            let trouble =
                cabling::route_trouble(world.registry, strings, world.game, a, b, &self.racks.via);
            match trouble {
                Some((text, _)) => column.text(pass, &text, theme::WARNING),
                None => {
                    for (cable, error) in cache.choices.refused.iter().take(5) {
                        let line = format!(
                            "{}: {}",
                            name_of(world.registry, cable),
                            strings.get(error.key())
                        );
                        column.text(pass, &line, theme::TEXT);
                    }
                }
            }
            column.gap();
        } else {
            let rect = column.rest(below);
            let clicked = pass.list(
                CHOICES,
                rect,
                CHOICE_ROW,
                options.len(),
                Some(chosen),
                |pass, i, row, _| {
                    let option = &options[i];
                    let colors = crate::hud::servers::row_colors(i == chosen);
                    let name = name_of(world.registry, &option.link.cable);
                    let price = money(option.cost);
                    let speed = option.speed_mbps.map(|s| bandwidth(s.into()));
                    let mut under = crate::locale::metres(option.link.length_m.into());
                    if let Some(speed) = speed {
                        under = format!("{speed}, {under}");
                    }
                    if let Some(module) = option.link.modules.first() {
                        under = format!("{under}, {}", name_of(world.registry, module));
                    }
                    // The cable's color beside its name.
                    let medium = crate::gear::medium_of(world.registry, &option.link.cable);
                    let swatch = Rect::new(row.x + 2, row.y + 3, 4, 7);
                    pass.fill(swatch, crate::gear::cable_color(medium));
                    let inner = Rect::new(row.x + 6, row.y, row.w - 6, row.h);
                    crate::hud::servers::tall_row(pass, inner, colors, [name, &price], &under);
                },
            );
            if let Some(index) = clicked {
                self.racks.option = index;
            }
            column.y = rect.bottom() + 3;
        }

        if let Some(option) = options.get(chosen) {
            let spec = option.spec.clone();
            let run = strings.get("ui.rack.run");
            let tip = strings.with("ui.rack.run_tip", &money(option.cost));
            if column.button(pass, WidgetId("rack.run", 0), &run, true, &tip) {
                actions.push(Action::Issue(Command::Connect {
                    links: vec![spec.clone()],
                }));
                self.racks.cancel_cable();
                return;
            }
            let rest = plant.plan_repeat(world.registry, world.game.campus(), &spec);
            let count = rest.len().to_string();
            let text = strings.with("ui.rack.repeat", &count);
            let mut links = vec![spec];
            links.extend(rest);
            let command = Command::Connect { links };
            let quote = world.game.quote(world.registry, &command);
            let tip = match quote.error {
                Some(error) => strings.get(error.key()),
                None => strings.with("ui.rack.repeat_tip", &money(quote.cost)),
            };
            let enabled = count != "0" && quote.error.is_none();
            if column.button(pass, WidgetId("rack.repeat", 0), &text, enabled, &tip) {
                actions.push(Action::Issue(command));
                self.racks.cancel_cable();
                return;
            }
        }
        if can_route && cabling::class_of(a, b) == LinkClass::Data {
            let text = strings.get("ui.rack.choose_way");
            let tip = strings.get("ui.rack.choose_way_tip");
            if column.button(pass, WidgetId("rack.way", 0), &text, true, &tip) {
                actions.push(Action::PickTool(Some(Tool::Via)));
                actions.push(Action::Close(Screen::Rack));
            }
        }
        if !self.racks.via.is_empty() {
            let text = strings.get("ui.rack.shortest");
            if column.button(pass, WidgetId("rack.shortest", 0), &text, true, "") {
                self.racks.via.clear();
            }
        }
        let cancel = strings.get("ui.rack.cancel");
        if column.button(pass, WidgetId("rack.cancel", 0), &cancel, true, "") {
            self.racks.cancel_cable();
            return;
        }
        self.racks.cache = Some(cache);
    }
}

/// Milliamps as amps, to a tenth.
pub fn amps(milliamps: u32) -> String {
    let tenths = (milliamps + 50) / 100;
    format!("{}.{}", tenths / 10, tenths % 10)
}

/// A port without the name of its device.
fn short_port(strings: &crate::strings::Strings, end: End) -> String {
    let (key, number) = match end {
        End::Net { port, .. } | End::Uplink { port, .. } => ("ui.port.net", u32::from(port)),
        End::Outlet { outlet, .. } => ("ui.port.outlet", outlet.into()),
        End::Inlet { inlet, .. } => ("ui.port.power", inlet.into()),
        End::Breaker { slot, .. } => ("ui.port.net", slot.into()),
        End::Input { .. } | End::Utility { .. } | End::PowerOut { .. } | End::PowerIn { .. } => {
            return strings.get("ui.port.feed");
        }
        End::Coil { .. } | End::Condenser { .. } | End::Pipe { .. } => {
            return strings.get("ui.port.lines");
        }
    };
    strings.with(key, &(number + 1).to_string())
}

fn shape(port: PortType) -> &'static str {
    super::shape_name(port)
}

/// What a switch or router can carry and does, and whether the rules for
/// routers pass it by.
fn about_network(
    pass: &mut Pass<'_>,
    strings: &crate::strings::Strings,
    world: &World<'_>,
    column: &mut Column,
    id: u32,
    actions: &mut Vec<Action>,
) {
    let (registry, game) = (world.registry, world.game);
    let plant = game.plant();
    let Some(item) = plant.item(id) else {
        return;
    };
    if let Some(spec) = plant.switch_spec(registry, id) {
        let expert = game.level_of(Skill::Network) == Complexity::Expert;
        let capacity = bandwidth(u64::from(spec.switching_gbps()) * 1000);
        let load = game.business().traffic().devices.get(&id).copied();
        let kbps = load.map_or(0, |l| l.kbps);
        let carried = bandwidth(kbps / 1000);
        let text = fill(strings, "ui.net.capacity", &[&carried, &capacity]);
        column.text(pass, &text, theme::TEXT);
        if expert {
            let now = format!("{}", everyday_kpps(kbps));
            let most = format!("{}", spec.forwarding_kpps() / 1000);
            let text = fill(strings, "ui.net.packets", &[&now, &most]);
            column.text(pass, &text, theme::TEXT);
        }
        let limited = plant.capacity_limit(registry, id).is_some();
        if limited && load.is_some_and(|l| l.percent() > 100) {
            column.text(pass, &strings.get("ui.net.overloaded"), theme::WARNING);
        }
        if opendc_sim::plant::platform_of(registry, &item.kind).is_some() {
            let os = match &item.net_os {
                Some(os) => name_of(registry, os).to_owned(),
                None => strings.get("ui.netbuild.makers"),
            };
            let text = strings.with("ui.net.runs", &os);
            column.text(pass, &text, theme::TEXT_SOFT);
        }
        if item.restart > 0 {
            let text = strings.with("ui.net.restarting", &item.restart.to_string());
            column.text(pass, &text, theme::WARNING);
        }
        if plant.refit_of(id).is_some() {
            let text = strings.get("ui.net.refit_waiting");
            column.text(pass, &text, theme::TEXT);
        }
    }
    about_tree(pass, strings, world, column, id, actions);
    about_pair(pass, strings, world, column, id, actions);
    super::vlans::about_security(pass, strings, world, column, id, actions);
    let unrouted = item.exempt && plant.router_rule();
    // Older equipment that is no switch has nothing to be excused from here.
    let untreed = item.before_trees && item.kind.is_switch();
    if !(item.kind.is_device() && (unrouted || untreed)) {
        return;
    }
    let key = if unrouted {
        "ui.net.exempt"
    } else {
        "ui.net.before_trees"
    };
    column.text(pass, &strings.get(key), theme::TEXT_SOFT);
    // Offered on the equipment it concerns, for all of it at once.
    let command = Command::AdoptNetworkRules;
    let error = game.quote(registry, &command).error;
    let tip = match error {
        Some(error) => strings.get(error.key()),
        None => strings.get("ui.net.adopt_tip"),
    };
    let text = strings.get("ui.net.adopt");
    let widget = WidgetId("rack.adopt", 0);
    if column.button(pass, widget, &text, error.is_none(), &tip) {
        actions.push(Action::Issue(command));
    }
}

/// At the expert level, putting a cable and those like it into a group.
fn about_group(
    pass: &mut Pass<'_>,
    strings: &crate::strings::Strings,
    world: &World<'_>,
    column: &mut Column,
    id: u32,
    actions: &mut Vec<Action>,
) {
    let (registry, game) = (world.registry, world.game);
    if game.level_of(Skill::Network) != Complexity::Expert {
        return;
    }
    let plant = game.plant();
    let Some(link) = plant.link(id) else {
        return;
    };
    let joins = |l: &Link| plant.group_ends(registry, l);
    let Some(ends) = joins(link) else {
        return;
    };
    let (command, text, tip) = if let Some(group) = link.group {
        let links: Vec<u32> = plant
            .links()
            .filter(|(_, l)| l.group == Some(group))
            .map(|(number, _)| number)
            .collect();
        let count = strings.with("ui.net.grouped", &links.len().to_string());
        column.text(pass, &count, theme::TEXT);
        let command = Command::UngroupCables { links };
        (command, strings.get("ui.net.ungroup"), "ui.net.ungroup_tip")
    } else {
        let speed = plant.link_speed(registry, game.campus(), link);
        let like = plant.links().filter(|&(number, l)| {
            number != id
                && l.group.is_none()
                && joins(l) == Some(ends)
                && plant.link_speed(registry, game.campus(), l) == speed
        });
        let links: Vec<u32> = std::iter::once(id)
            .chain(like.map(|(number, _)| number))
            .take(MAX_GROUP)
            .collect();
        if links.len() < 2 {
            return;
        }
        let text = strings.with("ui.net.group", &links.len().to_string());
        (Command::GroupCables { links }, text, "ui.net.group_tip")
    };
    let error = game.quote(registry, &command).error;
    let tip = match error {
        Some(error) => strings.get(error.key()),
        None => strings.get(tip),
    };
    let widget = WidgetId("rack.group", 0);
    if column.button(pass, widget, &text, error.is_none(), &tip) {
        actions.push(Action::Issue(command));
    }
}

/// A switch's spanning tree, and what the player has set of it.
fn about_tree(
    pass: &mut Pass<'_>,
    strings: &crate::strings::Strings,
    world: &World<'_>,
    column: &mut Column,
    id: u32,
    actions: &mut Vec<Action>,
) {
    let (registry, game) = (world.registry, world.game);
    let level = game.level_of(Skill::Network);
    let plant = game.plant();
    let (Some(item), Some(tree)) = (plant.item(id), plant.spanning_tree(registry, id)) else {
        return;
    };
    if level == Complexity::Technician {
        return;
    }
    let key = match tree {
        SpanningTree::None => "ui.net.tree_none",
        SpanningTree::Classic => "ui.net.tree_classic",
        SpanningTree::Rapid => "ui.net.tree_rapid",
    };
    column.text(pass, &strings.get(key), theme::TEXT_SOFT);
    if level != Complexity::Expert || tree == SpanningTree::None {
        return;
    }
    let on = !item.tree_off;
    let text = strings.get("ui.net.tree_on");
    if column.toggle(pass, WidgetId("rack.tree", 0), &text, on) {
        actions.push(Action::Issue(Command::SetSpanningTree {
            gear: id,
            on: !on,
        }));
    }
    if on {
        let root = item.tree_root;
        let text = strings.get("ui.net.tree_root");
        if column.toggle(pass, WidgetId("rack.tree", 1), &text, root) {
            actions.push(Action::Issue(Command::SetRootSwitch {
                gear: id,
                root: !root,
            }));
        }
    }
}

/// A switch or router that can work as one of a pair: who it is paired with,
/// or who it could be.
fn about_pair(
    pass: &mut Pass<'_>,
    strings: &crate::strings::Strings,
    world: &World<'_>,
    column: &mut Column,
    id: u32,
    actions: &mut Vec<Action>,
) {
    let (registry, game) = (world.registry, world.game);
    let plant = game.plant();
    let Some(item) = plant.item(id) else {
        return;
    };
    let level = game.level_of(Skill::Network);
    if plant.is_router(registry, id) {
        let minutes = plant.takeover_minutes(registry, id).to_string();
        column.text(
            pass,
            &strings.with("ui.net.takeover", &minutes),
            theme::TEXT_SOFT,
        );
    }
    if level != Complexity::Expert || !item.kind.is_switch() {
        return;
    }
    if let Some(other) = item.paired.and_then(|n| plant.item(n)) {
        let text = strings.with("ui.net.paired", &label(strings, other));
        column.text(pass, &text, theme::TEXT);
        let button = strings.get("ui.net.unpair");
        let tip = strings.get("ui.net.unpair_tip");
        if column.button(pass, WidgetId("rack.pair", 0), &button, true, &tip) {
            actions.push(Action::Issue(Command::UnpairDevice { gear: id }));
        }
        return;
    }
    let fits: Vec<(u32, &Gear)> = plant
        .gear()
        .filter(|&(other, _)| other != id && plant.check_pair(registry, id, other).is_ok())
        .take(4)
        .collect();
    for (i, (other, gear)) in fits.into_iter().enumerate() {
        let text = strings.with("ui.net.pair_with", &label(strings, gear));
        let tip = strings.get("ui.net.pair_tip");
        if column.button(pass, WidgetId("rack.pair", 1 + i as u32), &text, true, &tip) {
            actions.push(Action::Issue(Command::PairDevices { a: id, b: other }));
        }
    }
}

/// Says which mod a piece of bought equipment comes from. For a server that
/// is its case.
fn column_from(
    pass: &mut Pass<'_>,
    column: &mut Column,
    registry: &opendc_data::Registry,
    strings: &crate::strings::Strings,
    gear: &Gear,
) {
    let id = match &gear.kind {
        Kind::Server { design, .. } => &design.chassis,
        Kind::Rack(part)
        | Kind::Switch(part)
        | Kind::Pdu(part)
        | Kind::Panel(part)
        | Kind::Unit(part)
        | Kind::Cooler(part) => part,
        Kind::Chassis(build) => &build.chassis,
        Kind::Client(_) => return,
    };
    let from = strings.with("ui.from_mod", registry.mod_of(id));
    column.text(pass, &from, theme::TEXT_SOFT);
}
