//! The maintenance plan window: rules that have the technicians service or
//! check a kind of equipment, or a room's, so many days apart, in a shift and
//! by a person or a team. Also how people and teams are named wherever work
//! is given to them.

use opendc_data::Registry;
use opendc_data::defs::StaffJob;
use opendc_sim::business::{
    Assignee, Business, Equipment, MaintenancePlan, PLAN_DAYS, Rule, Shift, Target,
};
use opendc_sim::plant::{Job, Plant, rooms};
use opendc_sim::{Command, Complexity, Money, Skill};
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::column::Column;
use super::servers::{action_button, row_colors, tall_row};
use super::words::{duration, fill, name_of};
use super::{Action, Hud, Screen, World};
use crate::catalog::money;
use crate::strings::Strings;

const LIST: i32 = 280;
const BUTTON: i32 = 16;
const TALL_ROW: i32 = 22;
const PLANS: WidgetId = WidgetId("maintenance.plans", 0);
/// The intervals offered, in days.
const INTERVALS: [u16; 9] = [7, 14, 30, 61, 91, 182, 273, 365, 730];

#[derive(Default)]
pub struct MaintenanceState {
    /// The plan chosen, by number.
    plan: Option<u32>,
}

/// How a person or a team that work is given to is named.
pub fn assignee_words(
    strings: &Strings,
    registry: &Registry,
    business: &Business,
    to: Assignee,
) -> String {
    match to {
        Assignee::Anyone => strings.get("ui.ops.anyone"),
        Assignee::Team(shift) => strings.get(team_key(shift)),
        Assignee::Person(n) => {
            let role = business
                .staff()
                .iter()
                .find(|e| e.number == n)
                .map_or("?", |e| name_of(registry, &e.role));
            fill(strings, "ui.ops.person", &[role, &n.to_string()])
        }
    }
}

fn team_key(shift: Shift) -> &'static str {
    match shift {
        Shift::Day => "ui.ops.team_day",
        Shift::Evening => "ui.ops.team_evening",
        Shift::Night => "ui.ops.team_night",
    }
}

/// The one to give work to after this one: anyone, each team, then each
/// person in the jobs given.
pub fn next_assignee(
    registry: &Registry,
    business: &Business,
    to: Assignee,
    jobs: &[StaffJob],
) -> Assignee {
    let mut all = vec![Assignee::Anyone];
    all.extend(Shift::ALL.map(Assignee::Team));
    all.extend(
        business
            .staff()
            .iter()
            .filter(|e| {
                registry
                    .staff
                    .get(&e.role)
                    .is_some_and(|s| jobs.contains(&s.spec.job))
            })
            .map(|e| Assignee::Person(e.number)),
    );
    let at = all.iter().position(|&a| a == to);
    all[at.map_or(0, |i| (i + 1) % all.len())]
}

fn kind_key(kind: Equipment) -> &'static str {
    match kind {
        Equipment::Generators => "ui.ops.kind.generators",
        Equipment::Batteries => "ui.ops.kind.batteries",
        Equipment::Switchgear => "ui.ops.kind.switchgear",
        Equipment::Tanks => "ui.ops.kind.tanks",
        Equipment::RoomCooling => "ui.ops.kind.room_cooling",
        Equipment::PlantCooling => "ui.ops.kind.plant_cooling",
        Equipment::Pumps => "ui.ops.kind.pumps",
    }
}

fn target_words(strings: &Strings, target: Target) -> String {
    match target {
        Target::Kind(kind) => strings.get(kind_key(kind)),
        Target::Room(tile) => fill(
            strings,
            "ui.ops.room",
            &[&tile.0.to_string(), &tile.1.to_string()],
        ),
    }
}

fn job_words(strings: &Strings, job: Job) -> String {
    strings.get(if job == Job::Service {
        "ui.ops.job.service"
    } else {
        "ui.ops.job.check"
    })
}

fn shift_words(strings: &Strings, shift: Option<Shift>) -> String {
    strings.get(match shift {
        None => "ui.ops.any_time",
        Some(Shift::Day) => "ui.business.staff.shift_day",
        Some(Shift::Evening) => "ui.business.staff.shift_evening",
        Some(Shift::Night) => "ui.business.staff.shift_night",
    })
}

/// The targets offered: each kind, then each walled room that has something
/// in it that wants looking after.
fn targets(world: &World<'_>) -> Vec<Target> {
    let (registry, plant) = (world.registry, world.game.plant());
    let mut all: Vec<Target> = Equipment::ALL.into_iter().map(Target::Kind).collect();
    for room in rooms(registry, world.game.campus()) {
        let looked_after = plant.gear().any(|(id, g)| {
            Plant::care_sort(registry, g).is_some()
                && plant.tile_of(id).is_some_and(|t| room.contains(&t))
        });
        if looked_after && let Some(&first) = room.first() {
            all.push(Target::Room(first));
        }
    }
    all
}

/// A button that issues a command, out of use while it would be refused.
fn command_button(
    pass: &mut Pass<'_>,
    strings: &Strings,
    world: &World<'_>,
    (id, rect): (WidgetId, Rect),
    label: &str,
    command: Command,
    actions: &mut Vec<Action>,
) {
    let error = world.game.quote(world.registry, &command).error;
    let tip = error.map_or_else(String::new, |e| strings.get(e.key()));
    if action_button(pass, id, rect, label, error.is_none(), &tip) {
        actions.push(Action::Issue(command));
    }
}

impl Hud {
    pub(super) fn maintenance_window(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let title = strings.get("ui.window.maintenance");
        let area = pass.window(Screen::Maintenance.id(), &title, theme::TITLE_GREEN);
        let business = world.game.business();
        let now = world.game.tick();
        let automatic = world.game.level_of(Skill::Chores) == Complexity::Technician;
        let plans = business.maintenance_plans();
        let state = &mut self.maintenance;
        if state
            .plan
            .is_some_and(|n| plans.iter().all(|p| p.number != n))
        {
            state.plan = None;
        }
        if state.plan.is_none() {
            state.plan = plans.first().map(|p| p.number);
        }

        let mut column = Column::new(Rect::new(area.x, area.y, LIST, area.h));
        let intro = strings.get(if automatic {
            "ui.ops.automatic"
        } else {
            "ui.ops.intro"
        });
        column.text(pass, &intro, theme::TEXT_SOFT);
        column.gap();
        let list = column.rest(2 * (BUTTON + 2) + 2);
        let selected = plans.iter().position(|p| Some(p.number) == state.plan);
        if plans.is_empty() {
            let mut note = Column::new(list);
            note.text(pass, &strings.get("ui.ops.no_plans"), theme::TEXT);
        } else {
            let clicked = pass.list(
                PLANS,
                list,
                TALL_ROW,
                plans.len(),
                selected.or(Some(usize::MAX)),
                |pass, i, row, _| {
                    let plan = &plans[i];
                    let name = fill(
                        strings,
                        "ui.ops.plan_name",
                        &[
                            &job_words(strings, plan.rule.job),
                            &target_words(strings, plan.rule.target),
                            &plan.rule.every_days.to_string(),
                        ],
                    );
                    let under = reading_words(strings, world, &plan.rule, now);
                    tall_row(
                        pass,
                        row,
                        row_colors(selected == Some(i)),
                        [&name, ""],
                        &under,
                    );
                },
            );
            if let Some(i) = clicked {
                state.plan = Some(plans[i].number);
            }
        }
        let y = list.bottom() + 2;
        let rect = Rect::new(area.x, y, LIST, BUTTON);
        let rule = Rule {
            target: Target::Kind(Equipment::Generators),
            job: Job::Service,
            every_days: 91,
            shift: None,
            assignee: Assignee::Anyone,
        };
        command_button(
            pass,
            strings,
            world,
            (WidgetId("maintenance.new", 0), rect),
            &strings.get("ui.ops.new_plan"),
            Command::SaveMaintenancePlan { number: None, rule },
            actions,
        );
        let rect = Rect::new(area.x, y + BUTTON + 2, LIST, BUTTON);
        command_button(
            pass,
            strings,
            world,
            (WidgetId("maintenance.import", 0), rect),
            &strings.get("ui.ops.import"),
            Command::ImportUpkeepSchedules,
            actions,
        );

        let x = area.x + LIST + 6;
        let side = Rect::new(x, area.y, area.right() - x, area.h);
        let chosen = plans.iter().find(|p| Some(p.number) == state.plan);
        match chosen {
            Some(plan) => plan_panel(pass, strings, world, plan, side, actions),
            None => {
                let mut column = Column::new(side);
                column.text(pass, &strings.get("ui.ops.own_schedules"), theme::TEXT);
            }
        }
    }
}

/// What a plan covers, when it is next due and what it costs.
fn reading_words(strings: &Strings, world: &World<'_>, rule: &Rule, now: u64) -> String {
    let game = world.game;
    let reading =
        game.business()
            .plan_reading(world.registry, game.plant(), game.campus(), rule, now);
    let count = reading.gear.len().to_string();
    let due = match reading.next_due {
        None => strings.get("ui.ops.due_none"),
        Some(at) if at <= now => strings.get("ui.ops.due_now"),
        Some(at) => strings.with("ui.ops.due_in", &duration(strings, at - now)),
    };
    let mut words = fill(strings, "ui.ops.reading", &[&count, &due]);
    if reading.overdue > 0 {
        let overdue = strings.with("ui.ops.overdue", &reading.overdue.to_string());
        words = format!("{words}, {overdue}");
    }
    words
}

/// What a plan costs a month in materials, as things stand.
fn monthly_cost(world: &World<'_>, rule: &Rule) -> Money {
    let game = world.game;
    let reading = game.business().plan_reading(
        world.registry,
        game.plant(),
        game.campus(),
        rule,
        game.tick(),
    );
    let each: i64 = reading
        .gear
        .iter()
        .map(|&g| game.upkeep_cost(world.registry, g, rule.job).cents())
        .sum();
    Money::from_cents(each * 30 / i64::from(rule.every_days.max(1)))
}

fn plan_panel(
    pass: &mut Pass<'_>,
    strings: &Strings,
    world: &World<'_>,
    plan: &MaintenancePlan,
    side: Rect,
    actions: &mut Vec<Action>,
) {
    let (registry, business) = (world.registry, world.game.business());
    let rule = plan.rule;
    let mut column = Column::new(side);
    let heading = fill(
        strings,
        "ui.ops.plan_name",
        &[
            &job_words(strings, rule.job),
            &target_words(strings, rule.target),
            &rule.every_days.to_string(),
        ],
    );
    column.text(pass, &heading, theme::HEADING);
    let reading = reading_words(strings, world, &rule, world.game.tick());
    column.text(pass, &reading, theme::TEXT);
    let cost = strings.with("ui.ops.cost", &money(monthly_cost(world, &rule)));
    column.text(pass, &cost, theme::MONEY);
    column.gap();

    let save = |rule: Rule| Command::SaveMaintenancePlan {
        number: Some(plan.number),
        rule,
    };
    let mut row = |pass: &mut Pass<'_>, index: u32, label: String, changed: Rule| {
        let rect = Rect::new(side.x, column.y, side.w, BUTTON);
        column.y += BUTTON + 2;
        let id = WidgetId("maintenance.edit", index);
        command_button(
            pass,
            strings,
            world,
            (id, rect),
            &label,
            save(changed),
            actions,
        );
    };

    let all = targets(world);
    let at = all.iter().position(|&t| t == rule.target);
    let next = all[at.map_or(0, |i| (i + 1) % all.len())];
    let label = strings.with("ui.ops.what", &target_words(strings, rule.target));
    row(
        pass,
        0,
        label,
        Rule {
            target: next,
            ..rule
        },
    );

    let job = if rule.job == Job::Service {
        Job::Check
    } else {
        Job::Service
    };
    let label = strings.with("ui.ops.job", &job_words(strings, rule.job));
    row(pass, 1, label, Rule { job, ..rule });

    let at = INTERVALS.iter().position(|&d| d >= rule.every_days);
    let longer = INTERVALS[at.map_or(0, |i| (i + 1) % INTERVALS.len())];
    let every_days = longer.clamp(PLAN_DAYS.0, PLAN_DAYS.1);
    let label = strings.with("ui.ops.every", &rule.every_days.to_string());
    row(pass, 2, label, Rule { every_days, ..rule });

    let shift = match rule.shift {
        None => Some(Shift::Day),
        Some(Shift::Day) => Some(Shift::Evening),
        Some(Shift::Evening) => Some(Shift::Night),
        Some(Shift::Night) => None,
    };
    let label = strings.with("ui.ops.when", &shift_words(strings, rule.shift));
    row(pass, 3, label, Rule { shift, ..rule });

    let assignee = next_assignee(registry, business, rule.assignee, &[StaffJob::Technician]);
    let who = assignee_words(strings, registry, business, rule.assignee);
    let label = strings.with("ui.ops.who", &who);
    row(pass, 4, label, Rule { assignee, ..rule });

    column.gap();
    column.text(pass, &strings.get("ui.ops.edit_help"), theme::TEXT_SOFT);
    let rect = Rect::new(side.x, side.bottom() - BUTTON, side.w / 2, BUTTON);
    command_button(
        pass,
        strings,
        world,
        (WidgetId("maintenance.delete", 0), rect),
        &strings.get("ui.ops.delete"),
        Command::DeleteMaintenancePlan {
            number: plan.number,
        },
        actions,
    );
}
