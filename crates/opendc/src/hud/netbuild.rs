//! The window where modular switches and routers are put together, ordered
//! and changed, and where a router's operating system is chosen.

use opendc_data::defs::NetRole;
use opendc_data::{Id, Registry};
use opendc_sim::plant::{
    Kind, NetBuild, NetDesign, NetReport, module_fits, needs_restart, net_report, platform_of,
    restart_minutes, starter_build,
};
use opendc_sim::server::{MAX_ORDER_COUNT, net_price, trusted_with, unavailable};
use opendc_sim::{Command, Complexity, MAX_NAME_CHARS, Money, Skill};
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::column::Column;
use super::servers::words::{fill, name_of, say, summary};
use super::servers::{TALL_ROW, action_button, row_colors, tall_row};
use super::{Action, Hud, Screen, World, text_area, wrapped};
use crate::catalog::{bandwidth, money, quantity};
use crate::gear::label;
use crate::strings::Strings;

const SLOTS: WidgetId = WidgetId("netbuild.slots", 0);
const CHOICES: WidgetId = WidgetId("netbuild.choices", 0);
const ABOUT: WidgetId = WidgetId("netbuild.about", 0);
const SLOT_WIDTH: i32 = 196;
const CHOICE_WIDTH: i32 = 212;
const BUTTON: i32 = 16;
const SLOT_ROW: i32 = 22;

#[derive(Default)]
pub struct NetBuildState {
    /// The delivered device being looked at, or none while designing.
    pub(super) gear: Option<u32>,
    /// What is being put together, once anything has been changed.
    pub(super) draft: Option<NetDesign>,
    /// The saved design that the draft came from.
    number: Option<u32>,
    name: String,
    /// The chosen line of the list on the left, once one has been.
    pub(super) row: Option<usize>,
    /// How many to order, less one.
    extra: u8,
}

impl NetBuildState {
    /// Turns to a delivered device, or to designing.
    pub fn show(&mut self, gear: Option<u32>) {
        *self = Self {
            gear,
            ..Self::default()
        };
    }
}

/// A line of the list on the left.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Line {
    Saved,
    Chassis,
    System,
    /// A slot for a module: what goes in it and which of its sort it is.
    Slot(NetRole, usize),
}

/// What a line on the right-hand list would do.
enum Choice {
    Load(u32),
    Chassis(Id),
    System(Option<Id>),
    Module(Option<Id>),
}

struct Offer {
    choice: Choice,
    name: String,
    right: String,
    under: String,
    /// Whether it is what the line has now.
    current: bool,
    /// Why it cannot be had, if it cannot.
    barred: Option<String>,
}

fn role_key(role: NetRole) -> &'static str {
    match role {
        NetRole::Supervisor => "ui.netbuild.supervisor",
        NetRole::Fabric => "ui.netbuild.fabric",
        NetRole::LineCard => "ui.netbuild.card",
        NetRole::PowerSupply => "ui.netbuild.supply",
        NetRole::FanTray => "ui.netbuild.fan",
    }
}

fn list_of(build: &NetBuild, role: NetRole) -> Option<&Vec<Id>> {
    match role {
        NetRole::Supervisor => Some(&build.supervisors),
        NetRole::Fabric => Some(&build.fabrics),
        NetRole::PowerSupply => Some(&build.supplies),
        NetRole::FanTray => Some(&build.fans),
        NetRole::LineCard => None,
    }
}

fn in_slot(build: &NetBuild, role: NetRole, slot: usize) -> Option<&Id> {
    match list_of(build, role) {
        Some(list) => list.get(slot),
        None => build.card(slot),
    }
}

/// Puts a module in a slot, or takes out what is there. Spare supervisors,
/// fabric modules and power supplies have to match, so choosing another for
/// one of them changes them all.
pub fn fit(build: &mut NetBuild, role: NetRole, slot: usize, module: Option<Id>) {
    let list = match role {
        NetRole::Supervisor => &mut build.supervisors,
        NetRole::Fabric => &mut build.fabrics,
        NetRole::PowerSupply => &mut build.supplies,
        NetRole::FanTray => &mut build.fans,
        NetRole::LineCard => {
            build.set_card(slot, module);
            return;
        }
    };
    match module {
        None => {
            if slot < list.len() {
                list.remove(slot);
            }
        }
        Some(module) => {
            if slot < list.len() {
                list[slot] = module.clone();
            } else {
                list.push(module.clone());
            }
            if role != NetRole::FanTray {
                list.iter_mut().for_each(|m| m.clone_from(&module));
            }
        }
    }
}

/// Whether the company can buy a part today, and if not, why not.
fn barred(strings: &Strings, world: &World<'_>, part: &Id) -> Option<String> {
    if let Some(reason) = unavailable(world.registry, part, world.game.date()) {
        return Some(say(strings, &reason));
    }
    let reputation = world.game.business().unlock_reputation();
    if trusted_with(world.registry, part, reputation) {
        return None;
    }
    let needed = world.registry.listing(part).map_or(0, |l| l.reputation);
    Some(fill(
        strings,
        "ui.servers.needs_reputation",
        &[
            &crate::strings::standing(strings, needed),
            &crate::strings::standing(strings, reputation),
        ],
    ))
}

fn price_of(world: &World<'_>, part: &Id) -> String {
    world.registry.listing(part).map_or_else(String::new, |l| {
        money(world.game.shop().charged(Money::from_units(l.price)))
    })
}

fn may_buy(world: &World<'_>, part: &Id) -> bool {
    unavailable(world.registry, part, world.game.date()).is_none()
        && trusted_with(
            world.registry,
            part,
            world.game.business().unlock_reputation(),
        )
}

/// The cases there are, cheapest first.
fn cases(registry: &Registry) -> Vec<Id> {
    let mut found: Vec<(i64, Id)> = registry
        .net_chassis
        .iter()
        .map(|(id, e)| (e.spec.listing.price, id.clone()))
        .collect();
    found.sort();
    found.into_iter().map(|f| f.1).collect()
}

/// The design the window starts from: the device it is about, as it is or as
/// it is about to be, or else the cheapest case with the least that works.
fn start(world: &World<'_>, gear: Option<u32>) -> Option<NetDesign> {
    let plant = world.game.plant();
    match gear {
        Some(id) => {
            let item = plant.item(id)?;
            let build = match (plant.refit_of(id), &item.kind) {
                (Some(refit), _) => refit.build.clone(),
                (None, Kind::Chassis(build)) => (**build).clone(),
                // A fixed router has only its system to choose.
                (None, kind) => NetBuild::empty(kind.part()?.clone()),
            };
            Some(NetDesign {
                build,
                os: item.net_os.clone(),
            })
        }
        None => {
            let case = cases(world.registry).into_iter().next()?;
            let may = |part: &Id| may_buy(world, part);
            Some(NetDesign {
                build: starter_build(world.registry, &case, may),
                os: None,
            })
        }
    }
}

/// The lines of the list on the left.
fn lines(world: &World<'_>, gear: Option<u32>, design: &NetDesign) -> Vec<Line> {
    let mut lines = Vec::new();
    if gear.is_none() {
        lines.extend([Line::Saved, Line::Chassis]);
    }
    lines.push(Line::System);
    let modular = gear.is_none_or(|id| world.game.plant().build_of(id).is_some());
    let case = world.registry.net_chassis.get(&design.build.chassis);
    if let Some(case) = case.filter(|_| modular) {
        let case = &case.spec.item;
        for (role, slots) in [
            (NetRole::Supervisor, case.supervisor_slots),
            (NetRole::Fabric, case.fabric_slots),
            (NetRole::LineCard, case.card_slots),
            (NetRole::PowerSupply, case.supply_slots),
            (NetRole::FanTray, case.fan_slots),
        ] {
            lines.extend((0..usize::from(slots)).map(|s| Line::Slot(role, s)));
        }
    }
    lines
}

fn system_name(strings: &Strings, registry: &Registry, os: Option<&Id>) -> String {
    match os {
        Some(os) => name_of(registry, os).to_owned(),
        None => strings.get("ui.netbuild.makers"),
    }
}

/// What a system costs and does, in a line.
fn system_line(strings: &Strings, world: &World<'_>, os: Option<&Id>) -> String {
    let entry = os.and_then(|os| world.registry.net_os.get(os));
    let fee = Money::from_cents(entry.map_or(0, |e| e.spec.fee_cents));
    let minutes = restart_minutes(world.registry, os).to_string();
    if world.game.level_of(Skill::Network) == Complexity::Expert {
        let percent = entry.map_or(100, |e| e.spec.forwarding_percent).to_string();
        fill(
            strings,
            "ui.netbuild.system_expert",
            &[&money(fee), &minutes, &percent],
        )
    } else {
        fill(strings, "ui.netbuild.system", &[&money(fee), &minutes])
    }
}

/// What can go on the chosen line.
fn offers(strings: &Strings, world: &World<'_>, design: &NetDesign, line: Line) -> Vec<Offer> {
    let registry = world.registry;
    match line {
        Line::Saved => world
            .game
            .shop()
            .net_designs()
            .iter()
            .map(|saved| Offer {
                choice: Choice::Load(saved.number),
                name: saved.name.clone(),
                right: net_price(registry, &saved.design.build)
                    .map_or_else(String::new, |p| money(world.game.shop().charged(p))),
                under: name_of(registry, &saved.design.build.chassis).to_owned(),
                current: saved.design == *design,
                barred: None,
            })
            .collect(),
        Line::Chassis => cases(registry)
            .into_iter()
            .map(|id| Offer {
                name: name_of(registry, &id).to_owned(),
                right: price_of(world, &id),
                under: summary(registry, strings, &id).0,
                current: id == design.build.chassis,
                barred: barred(strings, world, &id),
                choice: Choice::Chassis(id),
            })
            .collect(),
        Line::System => {
            let kind = Kind::Chassis(Box::new(design.build.clone()));
            let kind = match registry.net_chassis.contains_key(&design.build.chassis) {
                true => kind,
                false => Kind::Switch(design.build.chassis.clone()),
            };
            let platform = platform_of(registry, &kind);
            let others = registry
                .net_os
                .iter()
                .filter(|(_, e)| platform.is_some_and(|p| e.spec.runs_on.contains(&p)))
                .map(|(id, _)| Some(id.clone()));
            std::iter::once(None)
                .chain(others)
                .map(|os| Offer {
                    name: system_name(strings, registry, os.as_ref()),
                    right: String::new(),
                    under: system_line(strings, world, os.as_ref()),
                    current: os == design.os,
                    barred: None,
                    choice: Choice::System(os),
                })
                .collect()
        }
        Line::Slot(role, slot) => {
            let Some(case) = registry.net_chassis.get(&design.build.chassis) else {
                return Vec::new();
            };
            let family = case.spec.item.family;
            let now = in_slot(&design.build, role, slot);
            let mut found: Vec<(i64, Id)> = registry
                .net_module
                .iter()
                .filter(|(_, e)| e.spec.item.role == role && module_fits(&e.spec.item, family))
                .map(|(id, e)| (e.spec.listing.price, id.clone()))
                .collect();
            found.sort();
            let empty = Offer {
                choice: Choice::Module(None),
                name: strings.get("ui.netbuild.empty"),
                right: String::new(),
                under: strings.get("ui.netbuild.empty_help"),
                current: now.is_none(),
                barred: None,
            };
            let modules = found.into_iter().map(|(_, id)| Offer {
                name: name_of(registry, &id).to_owned(),
                right: price_of(world, &id),
                under: summary(registry, strings, &id).0,
                current: now == Some(&id),
                barred: barred(strings, world, &id),
                choice: Choice::Module(Some(id)),
            });
            std::iter::once(empty).chain(modules).collect()
        }
    }
}

/// What a build comes to, and what is wrong or worth knowing about it.
fn report_rows(
    pass: &Pass<'_>,
    strings: &Strings,
    world: &World<'_>,
    area: Rect,
    design: &NetDesign,
    report: &NetReport,
) -> Vec<(String, opendc_render::Rgba)> {
    let mut rows = Vec::new();
    let mut say_in = |text: String, color| wrapped(pass, area, &text, color, &mut rows);
    for problem in &report.problems {
        say_in(say(strings, problem), theme::WARNING);
    }
    let figures = report.figures;
    let gbps = |g: u32| bandwidth(u64::from(g) * 1000);
    if let Some(price) = net_price(world.registry, &design.build) {
        let price = money(world.game.shop().charged(price));
        say_in(strings.with("ui.netbuild.price", &price), theme::MONEY);
    }
    let case = world.registry.net_chassis.get(&design.build.chassis);
    let height = case.map_or(0, |c| c.spec.item.rack_units).to_string();
    let ports = figures.ports.to_string();
    say_in(
        fill(strings, "ui.netbuild.size", &[&height, &ports]),
        theme::TEXT,
    );
    say_in(
        fill(
            strings,
            "ui.netbuild.switching",
            &[&gbps(figures.capacity_gbps), &gbps(figures.port_gbps)],
        ),
        theme::TEXT,
    );
    if world.game.level_of(Skill::Network) == Complexity::Expert {
        let million = (figures.kpps / 1000).to_string();
        say_in(strings.with("ui.netbuild.packets", &million), theme::TEXT);
    }
    let watts = |w: u32| quantity("watts", w.into());
    say_in(
        fill(
            strings,
            "ui.netbuild.draws",
            &[&watts(figures.idle_w), &watts(figures.max_w)],
        ),
        theme::TEXT,
    );
    say_in(
        strings.with("ui.netbuild.supplies", &watts(figures.supply_w)),
        theme::TEXT,
    );
    for warning in &report.warnings {
        say_in(say(strings, warning), theme::TEXT_SOFT);
    }
    rows
}

impl Hud {
    pub(super) fn netbuild_window(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        actions: &mut Vec<Action>,
    ) {
        let key = match self.netbuild.gear {
            Some(_) => "ui.window.netdevice",
            None => "ui.window.netbuild",
        };
        let title = self.strings.get(key);
        let area = pass.window(Screen::NetBuild.id(), &title, theme::TITLE_BROWN);
        let strings = &self.strings;
        let state = &mut self.netbuild;
        let plant = world.game.plant();

        // A device that is gone leaves the window to say so.
        if state.gear.is_some_and(|id| plant.item(id).is_none()) {
            pass.text(
                area.x + 3,
                area.y + 6,
                &strings.get("ui.netbuild.gone"),
                theme::TEXT,
            );
            return;
        }
        let Some(mut design) = state.draft.clone().or_else(|| start(world, state.gear)) else {
            let text = strings.get("ui.netbuild.nothing");
            pass.text(area.x + 3, area.y + 6, &text, theme::TEXT);
            return;
        };
        let before = design.clone();

        let top = match state.gear {
            Some(id) => plant.item(id).map_or_else(String::new, |g| {
                format!(
                    "{}: {}",
                    label(strings, g),
                    name_of(world.registry, &design.build.chassis)
                )
            }),
            None => strings.get("ui.netbuild.help"),
        };
        let top = pass.font().fit(&top, area.w - 6);
        pass.text(area.x + 3, area.y + 2, &top, theme::HEADING);

        let all = lines(world, state.gear, &design);
        // To begin with, the case or the device's system is shown.
        let first = all.iter().position(|&l| l == Line::Chassis).unwrap_or(0);
        let chosen = state.row.unwrap_or(first).min(all.len().saturating_sub(1));
        let list = Rect::new(area.x, area.y + 13, SLOT_WIDTH, area.h - 13);
        let clicked = pass.list(
            SLOTS,
            list,
            SLOT_ROW,
            all.len(),
            Some(chosen),
            |pass, i, row, _| {
                let colors = row_colors(i == chosen);
                let (top, under) = match all[i] {
                    Line::Saved => (
                        strings.get("ui.netbuild.saved"),
                        strings.with(
                            "ui.netbuild.saved_count",
                            &world.game.shop().net_designs().len().to_string(),
                        ),
                    ),
                    Line::Chassis => (
                        strings.get("ui.netbuild.chassis"),
                        name_of(world.registry, &design.build.chassis).to_owned(),
                    ),
                    Line::System => (
                        strings.get("ui.netbuild.os"),
                        system_name(strings, world.registry, design.os.as_ref()),
                    ),
                    Line::Slot(role, slot) => (
                        strings.with(role_key(role), &(slot + 1).to_string()),
                        in_slot(&design.build, role, slot).map_or_else(
                            || strings.get("ui.netbuild.empty"),
                            |id| name_of(world.registry, id).to_owned(),
                        ),
                    ),
                };
                tall_row(pass, row, colors, [&top, ""], &under);
            },
        );
        if let Some(row) = clicked
            && row != chosen
        {
            state.row = Some(row);
            pass.scroll_to_top(CHOICES);
        }

        let x = list.right() + 4;
        let middle = Rect::new(x, list.y, CHOICE_WIDTH, list.h);
        let line = all.get(chosen).copied();
        let found = line.map_or_else(Vec::new, |l| offers(strings, world, &design, l));
        let marked = found.iter().position(|o| o.current);
        let picked = pass.list(
            CHOICES,
            middle,
            TALL_ROW,
            found.len(),
            Some(marked.unwrap_or(usize::MAX)),
            |pass, i, row, hovered| {
                let offer = &found[i];
                let mut colors = row_colors(Some(i) == marked);
                if offer.barred.is_some() && Some(i) != marked {
                    colors = [theme::TEXT_SOFT; 2];
                }
                tall_row(pass, row, colors, [&offer.name, &offer.right], &offer.under);
                if hovered {
                    let tip = match &offer.barred {
                        Some(why) => format!("{}: {why}", offer.name),
                        None => format!("{}: {}", offer.name, offer.under),
                    };
                    pass.hint(&tip);
                }
            },
        );
        if found.is_empty() && line == Some(Line::Saved) {
            let text = strings.get("ui.netbuild.none_saved");
            for (i, line) in pass.font().wrap(&text, middle.w - 8).iter().enumerate() {
                pass.text(
                    middle.x + 4,
                    middle.y + 4 + 10 * i as i32,
                    line,
                    theme::TEXT,
                );
            }
        }
        if let Some(offer) = picked.and_then(|i| found.get(i)) {
            match &offer.choice {
                Choice::Load(number) => {
                    let saved = world
                        .game
                        .shop()
                        .net_designs()
                        .iter()
                        .find(|d| d.number == *number);
                    if let Some(saved) = saved {
                        design = saved.design.clone();
                        state.number = Some(saved.number);
                        state.name.clone_from(&saved.name);
                    }
                }
                Choice::Chassis(id) if id != &design.build.chassis => {
                    let may = |part: &Id| may_buy(world, part);
                    design.build = starter_build(world.registry, id, may);
                    // A system that does not run on the new one is left off.
                    let kind = Kind::Chassis(Box::new(design.build.clone()));
                    if design
                        .os
                        .as_ref()
                        .is_some_and(|os| !opendc_sim::plant::os_runs_on(world.registry, os, &kind))
                    {
                        design.os = None;
                    }
                }
                Choice::Chassis(_) => {}
                Choice::System(os) => design.os.clone_from(os),
                Choice::Module(module) => {
                    if let Some(Line::Slot(role, slot)) = line {
                        fit(&mut design.build, role, slot, module.clone());
                    }
                }
            }
        }

        let x = middle.right() + 6;
        let right = Rect::new(x, list.y, area.right() - x, list.h);
        let command = match state.gear {
            Some(id) => self.device_panel(pass, world, right, id, &design),
            None => self.design_panel(pass, world, right, &design),
        };
        if let Some(command) = command {
            if matches!(command, Command::DeleteNetDesign { .. }) {
                self.netbuild.number = None;
            }
            if let Command::SaveNetDesign { number: None, .. } = command {
                // The one that is about to be saved gets the next number.
                self.netbuild.number = None;
            }
            actions.push(Action::Issue(command));
        }
        if design != before {
            self.netbuild.draft = Some(design);
        }
    }

    /// The side of the window for a design: its figures, and saving and
    /// ordering it.
    fn design_panel(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        design: &NetDesign,
    ) -> Option<Command> {
        let strings = &self.strings;
        let state = &mut self.netbuild;
        let report = net_report(world.registry, design);
        // A saved design that has gone is no longer the one being changed.
        let saved = state.number.and_then(|n| {
            world
                .game
                .shop()
                .net_designs()
                .iter()
                .find(|d| d.number == n)
        });
        if state.number.is_none() {
            // What was just saved is taken up as the one being worked on.
            if let Some(just) = world
                .game
                .shop()
                .net_designs()
                .iter()
                .find(|d| d.name == state.name && d.design == *design)
            {
                state.number = Some(just.number);
            }
        }
        let below = 4 * (BUTTON + 2) + 12;
        let about = Rect::new(area.x, area.y, area.w, area.h - below);
        let rows = report_rows(pass, strings, world, about, design, &report);
        text_area(pass, ABOUT, about, &rows);

        let mut command = None;
        let mut column = Column::new(Rect::new(area.x, about.bottom() + 3, area.w, below - 3));
        let tip = strings.get("ui.netbuild.name_help");
        column.field(pass, WidgetId("netbuild.name", 0), &mut state.name, &tip);
        let name = match state.name.trim() {
            "" => name_of(world.registry, &design.build.chassis)
                .chars()
                .take(MAX_NAME_CHARS)
                .collect(),
            typed => typed.to_owned(),
        };
        let save = Command::SaveNetDesign {
            number: saved.map(|s| s.number),
            name: name.clone(),
            design: Box::new(design.clone()),
        };
        let changed = saved.is_none_or(|s| s.design != *design || s.name != name);
        let text = strings.get("ui.netbuild.save");
        if column.button(pass, WidgetId("netbuild.save", 0), &text, changed, "") {
            if saved.is_none() {
                state.name.clone_from(&name);
            }
            command = Some(save);
        }

        // How many, and what they come to.
        let count = state.extra + 1;
        let order = Command::OrderChassis {
            design: Box::new(design.clone()),
            count,
        };
        let quote = world.game.quote(world.registry, &order);
        let y = column.y;
        let less = Rect::new(area.x, y, 18, BUTTON);
        if action_button(
            pass,
            WidgetId("netbuild.fewer", 0),
            less,
            "-",
            count > 1,
            "",
        ) {
            state.extra -= 1;
        }
        let more = Rect::new(area.x + 20, y, 18, BUTTON);
        let room = count < MAX_ORDER_COUNT;
        if action_button(pass, WidgetId("netbuild.more", 0), more, "+", room, "") {
            state.extra += 1;
        }
        let buy = Rect::new(area.x + 40, y, area.w - 40, BUTTON);
        let text = fill(
            strings,
            "ui.netbuild.order",
            &[&count.to_string(), &money(quote.cost)],
        );
        // What is wrong with the build is told above already.
        let tip = match quote.error {
            Some(error) if report.complete() => strings.get(error.key()),
            _ => String::new(),
        };
        let ready = quote.error.is_none();
        if action_button(pass, WidgetId("netbuild.order", 0), buy, &text, ready, &tip) {
            command = Some(order);
        }
        column.y += BUTTON + 2;
        if let Some(saved) = saved {
            let text = strings.get("ui.netbuild.delete");
            if column.button(pass, WidgetId("netbuild.delete", 0), &text, true, "") {
                command = Some(Command::DeleteNetDesign {
                    number: saved.number,
                });
            }
        }
        if !tip.is_empty() {
            column.text(pass, &tip, theme::WARNING);
        }
        command
    }

    /// The side of the window for a delivered device: changing its modules and
    /// its system.
    fn device_panel(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        gear: u32,
        design: &NetDesign,
    ) -> Option<Command> {
        let strings = &self.strings;
        let plant = world.game.plant();
        let item = plant.item(gear)?;
        let now = plant.build_of(gear);
        // With nothing to apply or cancel, the text has the whole side.
        let idle = design.os == item.net_os
            && plant.refit_of(gear).is_none()
            && now.is_none_or(|now| *now == design.build);
        let below = if idle { 0 } else { 3 * (BUTTON + 2) + 40 };
        let about = Rect::new(area.x, area.y, area.w, area.h - below);
        let mut rows = Vec::new();
        if now.is_some() {
            let report = net_report(world.registry, design);
            rows = report_rows(pass, strings, world, about, design, &report);
        }
        let text = system_line(strings, world, design.os.as_ref());
        wrapped(pass, about, &text, theme::TEXT, &mut rows);
        let text = strings.get("ui.netbuild.system_note");
        wrapped(pass, about, &text, theme::TEXT_SOFT, &mut rows);
        text_area(pass, ABOUT, about, &rows);

        let mut command = None;
        let mut column = Column::new(Rect::new(area.x, about.bottom() + 3, area.w, below - 3));
        let mut why = None;
        if design.os != item.net_os {
            let set = Command::SetNetOs {
                gear,
                os: design.os.clone(),
            };
            let error = world.game.quote(world.registry, &set).error;
            let key = if item.installed {
                "ui.netbuild.apply_os_restart"
            } else {
                "ui.netbuild.apply_os"
            };
            let text = strings.get(key);
            let id = WidgetId("netbuild.apply_os", 0);
            if column.button(pass, id, &text, error.is_none(), "") {
                command = Some(set);
            }
            why = error;
        }
        if let Some(refit) = plant.refit_of(gear) {
            let key = if refit.has_parts {
                "ui.netbuild.waits_technician"
            } else {
                "ui.netbuild.waits_parts"
            };
            column.text(pass, &strings.get(key), theme::TEXT);
            let cancel = Command::CancelRefit { gear };
            let text = strings.get("ui.netbuild.cancel");
            let id = WidgetId("netbuild.cancel", 0);
            if column.button(pass, id, &text, true, "") {
                command = Some(cancel);
                self.netbuild.draft = None;
            }
        } else if let Some(now) = now.filter(|&now| *now != design.build) {
            if needs_restart(now, &design.build) {
                column.text(pass, &strings.get("ui.netbuild.restarts"), theme::WARNING);
            } else if now.cards != design.build.cards {
                column.text(pass, &strings.get("ui.netbuild.ports_drop"), theme::TEXT);
            }
            let refit = Command::RefitChassis {
                gear,
                build: Box::new(design.build.clone()),
            };
            let quote = world.game.quote(world.registry, &refit);
            // The system is changed first, as the modules are checked with
            // the one in use.
            let ready = quote.error.is_none() && design.os == item.net_os;
            let text = strings.with("ui.netbuild.change", &money(quote.cost));
            let id = WidgetId("netbuild.change", 0);
            if column.button(pass, id, &text, ready, "") {
                command = Some(refit);
            }
            why = why.or(quote.error);
        }
        if let Some(error) = why {
            column.text(pass, &strings.get(error.key()), theme::WARNING);
        }
        command
    }
}
