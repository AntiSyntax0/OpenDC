//! The upkeep of the power gear: how each piece stands, how often it is
//! looked after, and by whom.

use opendc_data::defs::{CoolingRole, UnitRole};
use opendc_sim::plant::{Care, Every, Job, Plant, Sort, WEAR_DUE, worn_draw, worn_output};
use opendc_sim::{Command, Complexity, Money, TICKS_PER_DAY};
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::super::column::Column;
use super::super::servers::{row_colors, tall_row};
use super::super::words::{duration, fill, name_of};
use super::super::{Action, Hud, World};
use crate::catalog::money;
use crate::gear::{label_of, wait_label};
use crate::strings::Strings;

/// The width of the side with the list.
const LIST_WIDTH: i32 = 332;
const ROW: i32 = 22;
const LIST: WidgetId = WidgetId("power.upkeep", 0);
const EVERY: [Every; 4] = [Every::Off, Every::Monthly, Every::Quarterly, Every::Yearly];

/// The key of an interval's name.
fn every_key(every: Every) -> &'static str {
    match every {
        Every::Off => "ui.upkeep.every.off",
        Every::Monthly => "ui.upkeep.every.monthly",
        Every::Quarterly => "ui.upkeep.every.quarterly",
        Every::Yearly => "ui.upkeep.every.yearly",
    }
}

/// A job of upkeep in a word, by what it is done to.
fn job_key(job: Job, sort: Sort) -> &'static str {
    match job {
        Job::Service => "ui.upkeep.job.service",
        Job::Test if matches!(sort, Sort::Unit(opendc_data::defs::UnitRole::Generator)) => {
            "ui.upkeep.job.test_run"
        }
        Job::Test => "ui.upkeep.job.load_test",
        Job::Repair if sort.has_batteries() => "ui.upkeep.job.batteries",
        Job::Repair => "ui.upkeep.job.repair",
        Job::Check => "ui.upkeep.job.check",
    }
}

/// Whether the Cooling window looks after a thing, and not the Power window.
pub fn is_cooling(sort: Sort) -> bool {
    matches!(sort, Sort::Pump | Sort::Cooler(_))
}

/// How a piece of gear stands, as far as anyone knows, and whether that wants
/// attention.
pub fn care_state(strings: &Strings, world: &World<'_>, id: u32) -> (String, bool) {
    let plant = world.game.plant();
    let Some(gear) = plant.item(id) else {
        return (String::new(), false);
    };
    let care = &gear.care;
    let sort = Plant::care_sort(world.registry, gear);
    let job = plant.upkeep_job(id);
    if care.faulty && care.known {
        let key = if care.contract {
            "ui.upkeep.state.vendor"
        } else if job == Some(Job::Repair) {
            "ui.upkeep.state.repairing"
        } else if care.broken {
            "ui.upkeep.state.broken"
        } else if sort == Some(Sort::Cooler(CoolingRole::WaterTank))
            || sort == Some(Sort::Unit(UnitRole::FuelTank))
        {
            "ui.upkeep.state.leaking"
        } else {
            "ui.upkeep.state.faulty"
        };
        return (strings.get(key), true);
    }
    if let (Some(job), Some(sort)) = (job, sort) {
        let what = strings.get(job_key(job, sort));
        return (strings.with("ui.upkeep.state.waiting", &what), false);
    }
    if !gear.installed {
        return (strings.get("ui.upkeep.state.not_in"), false);
    }
    if plant.upkeep_overdue(world.registry, id, world.game.tick()) {
        return (strings.get("ui.upkeep.state.overdue"), true);
    }
    let key = if care.contract {
        "ui.upkeep.state.contract"
    } else {
        "ui.upkeep.state.fine"
    };
    (strings.get(key), false)
}

/// How long ago something was, in whole days.
fn days_ago(strings: &Strings, now: u64, at: Option<u64>) -> String {
    match at {
        Some(at) => {
            let days = now.saturating_sub(at) / u64::from(TICKS_PER_DAY);
            strings.with("ui.upkeep.days", &days.to_string())
        }
        None => strings.get("ui.upkeep.never"),
    }
}

impl Hud {
    pub(super) fn upkeep_view(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let (registry, game) = (world.registry, world.game);
        let plant = game.plant();
        let gear: Vec<(u32, Sort)> = plant
            .gear()
            .filter(|(_, g)| g.place != opendc_sim::plant::Place::Store)
            .filter_map(|(id, g)| Some((id, Plant::care_sort(registry, g)?)))
            .filter(|&(_, sort)| !is_cooling(sort))
            .collect();
        if gear.is_empty() {
            let mut column = Column::new(Rect::new(area.x + 2, area.y + 2, area.w - 4, area.h - 4));
            column.text(pass, &strings.get("ui.upkeep.none"), theme::TEXT_SOFT);
            return;
        }
        let chosen = self
            .power
            .care
            .and_then(|c| gear.iter().position(|g| g.0 == c))
            .unwrap_or(0);
        let list = Rect::new(area.x, area.y, LIST_WIDTH, area.h - 24);
        let clicked = pass.list(
            LIST,
            list,
            ROW,
            gear.len(),
            Some(chosen),
            |pass, i, row, _| {
                let id = gear[i].0;
                let (state, warn) = care_state(strings, world, id);
                let part = plant
                    .item(id)
                    .and_then(|g| g.kind.part())
                    .map_or("", |p| name_of(registry, p));
                let mut colors = row_colors(i == chosen);
                if warn && i != chosen {
                    colors[1] = theme::WARNING;
                }
                let name = format!("{}: {part}", label_of(strings, game, id));
                tall_row(pass, row, colors, [&name, ""], &state);
            },
        );
        let fees = strings.with("ui.upkeep.fees", &money(game.contract_fees(registry)));
        pass.text(area.x + 2, list.bottom() + 8, &fees, theme::TEXT_SOFT);

        let chosen = clicked.unwrap_or(chosen);
        let (id, sort) = gear[chosen];
        self.power.care = Some(id);
        let Some(item) = plant.item(id) else {
            return;
        };
        let strings = &self.strings;
        let x = list.right() + 6;
        let mut column = Column::new(Rect::new(x, area.y, area.right() - x, area.h));
        column.text(pass, &label_of(strings, game, id), theme::HEADING);
        if let Some(part) = item.kind.part() {
            column.text(pass, name_of(registry, part), theme::TEXT);
        }
        let (state, warn) = care_state(strings, world, id);
        let color = if warn { theme::WARNING } else { theme::MONEY };
        column.text(pass, &state, color);
        care_controls(strings, pass, world, &mut column, (id, sort), actions);
    }
}

/// What is known of the condition of a cooling unit that wears, and whether
/// that wants attention. At the technician level, and under contract, it is
/// always known; otherwise only as of the last check.
fn condition(strings: &Strings, care: &Care, live: bool) -> (String, bool) {
    let wear = if live { care.wear } else { care.seen_wear };
    let (output, draw) = (worn_output(wear), worn_draw(wear));
    if output < 100 || draw > 100 {
        let lost = (100 - output).to_string();
        let more = (draw - 100).to_string();
        let text = fill(strings, "ui.upkeep.condition.worn", &[&lost, &more]);
        return (text, true);
    }
    let key = if wear > WEAR_DUE * 3 / 4 {
        "ui.upkeep.condition.due"
    } else {
        "ui.upkeep.condition.good"
    };
    (strings.get(key), false)
}

/// A button that steps through the intervals of a schedule.
#[allow(clippy::too_many_arguments)]
fn schedule_button(
    strings: &Strings,
    pass: &mut Pass<'_>,
    column: &mut Column,
    (widget, key, every): (WidgetId, &str, Every),
    command: impl Fn(Every) -> Command,
    actions: &mut Vec<Action>,
) {
    let name = strings.get(every_key(every));
    let text = strings.with(key, &name);
    let tip = strings.get("ui.upkeep.schedule_tip");
    if column.button(pass, widget, &text, true, &tip) {
        let at = EVERY.iter().position(|&e| e == every).unwrap_or(0);
        actions.push(Action::Issue(command(EVERY[(at + 1) % EVERY.len()])));
    }
}

/// The upkeep of one piece of gear: how it stands, who looks after it and
/// what can be ordered.
pub fn care_controls(
    strings: &Strings,
    pass: &mut Pass<'_>,
    world: &World<'_>,
    column: &mut Column,
    (id, sort): (u32, Sort),
    actions: &mut Vec<Action>,
) {
    let (registry, game) = (world.registry, world.game);
    let plant = game.plant();
    let Some(item) = plant.item(id) else {
        return;
    };
    let care = item.care;
    // The two windows may both be open, so each has buttons of its own.
    let base = if is_cooling(sort) { 16 } else { 0 };
    if let Some(job) = plant.upkeep_job(id)
        && let Some(wait) = plant.waits_for(
            game.campus(),
            opendc_sim::plant::Task::Upkeep { gear: id, job },
        )
    {
        column.text(pass, &wait_label(strings, wait), theme::TEXT_SOFT);
    }
    if care.vendor_due > game.tick() {
        let left = duration(strings, care.vendor_due - game.tick());
        let text = strings.with("ui.upkeep.vendor_in", &left);
        column.text(pass, &text, theme::TEXT_SOFT);
    }
    let technician = game.level_of(opendc_sim::Skill::Chores) == Complexity::Technician;
    if sort.wears() {
        let live = technician || care.contract;
        let (text, worn) = condition(strings, &care, live);
        let color = if worn { theme::WARNING } else { theme::TEXT };
        column.text(pass, &text, color);
    }
    let ago = days_ago(strings, game.tick(), care.checked);
    let text = strings.with("ui.upkeep.checked", &ago);
    column.text(pass, &text, theme::TEXT_SOFT);
    if sort.takes(Job::Service) {
        let ago = days_ago(strings, game.tick(), care.serviced);
        let text = strings.with("ui.upkeep.serviced", &ago);
        column.text(pass, &text, theme::TEXT_SOFT);
    }
    if sort.has_batteries() {
        let ago = days_ago(strings, game.tick(), care.batteries);
        let text = strings.with("ui.upkeep.battery_age", &ago);
        column.text(pass, &text, theme::TEXT_SOFT);
    }
    column.gap();

    // Who looks after it, and how often.
    if care.contract {
        column.text(pass, &strings.get("ui.upkeep.by_vendor"), theme::TEXT);
    } else if technician {
        let key = if sort.takes(Job::Service) {
            "ui.upkeep.by_technician"
        } else {
            "ui.upkeep.by_technician_checks"
        };
        column.text(pass, &strings.get(key), theme::TEXT);
    } else {
        let checks = (
            WidgetId("upkeep.checks", base),
            "ui.upkeep.schedule_checks",
            care.checks,
        );
        let command = |every| Command::SetChecks { gear: id, every };
        schedule_button(strings, pass, column, checks, command, actions);
        if sort.takes(Job::Service) {
            let service = (
                WidgetId("upkeep.every", base),
                "ui.upkeep.schedule",
                care.every,
            );
            let command = |every| Command::SetUpkeep { gear: id, every };
            schedule_button(strings, pass, column, service, command, actions);
        }
    }
    let jobs = [Job::Check, Job::Service, Job::Test, Job::Repair];
    for (i, job) in jobs.into_iter().enumerate() {
        if !sort.takes(job) || job == Job::Repair && !care.known && !sort.has_batteries() {
            continue;
        }
        // The vendor does the rest.
        if care.contract && job != Job::Test {
            continue;
        }
        let command = Command::OrderUpkeep { gear: id, job };
        let quote = game.quote(registry, &command);
        let mut text = strings.get(job_key(job, sort));
        let cost = game.upkeep_cost(registry, id, job);
        if cost > Money::ZERO {
            text = fill(strings, "ui.upkeep.priced", &[&text, &money(cost)]);
        }
        let tip = quote
            .error
            .map_or_else(String::new, |e| strings.get(e.key()));
        let widget = WidgetId("upkeep.job", base + i as u32);
        if column.button(pass, widget, &text, quote.error.is_none(), &tip) {
            actions.push(Action::Issue(command));
        }
    }
    let command = Command::SetServiceContract {
        gear: id,
        on: !care.contract,
    };
    let text = if care.contract {
        strings.get("ui.upkeep.end_contract")
    } else {
        let price = item.kind.part().map_or(0, |p| {
            let price = registry.listing(p).map_or(0, |l| l.price);
            Plant::contract_price(price)
        });
        strings.with("ui.upkeep.contract", &money(Money::from_units(price)))
    };
    let tip = strings.get("ui.upkeep.contract_tip");
    if column.button(pass, WidgetId("upkeep.contract", base), &text, true, &tip) {
        actions.push(Action::Issue(command));
    }
    column.gap();
    if !technician && sort.takes(Job::Test) && sort != Sort::Unit(UnitRole::Generator) {
        column.text(pass, &strings.get("ui.upkeep.test_risk"), theme::TEXT_SOFT);
    }
}
