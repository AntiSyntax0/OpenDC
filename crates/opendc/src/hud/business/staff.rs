//! The people who can be hired, and those who have been.

use opendc_data::defs::StaffJob;
use opendc_data::{Id, Registry};
use opendc_sim::business::{Employee, MAX_STAFF, Shift};
use opendc_sim::plant::Trade;
use opendc_sim::{Command, Money};
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::{BUTTON, TALL_ROW, command_button};
use crate::catalog::money;
use crate::hud::column::Column;
use crate::hud::servers::{row_colors, tall_row};
use crate::hud::words::{fill, name_of};
use crate::hud::{Action, Hud, Screen, World};
use crate::strings::Strings;

const ROLES: i32 = 210;
const ABOUT: i32 = 190;
const ROLE_LIST: WidgetId = WidgetId("business.roles", 0);
const EMPLOYEES: WidgetId = WidgetId("business.employees", 0);

#[derive(Default)]
pub struct StaffState {
    /// The role whose details show.
    role: Option<Id>,
    /// The employee chosen, by number.
    employee: Option<u32>,
}

impl Hud {
    pub(super) fn staff_tab(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let (registry, business) = (world.registry, world.game.business());
        let state = &mut self.business.staff;

        // Who can be hired.
        let mut roles: Vec<&Id> = registry.staff.keys().collect();
        roles.sort_by_key(|&r| registry.staff.get(r).map(|s| (s.spec.job, s.spec.power)));
        if state
            .role
            .as_ref()
            .is_none_or(|r| !registry.staff.contains_key(r))
        {
            state.role = roles.first().map(|&r| r.clone());
        }
        let selected = roles.iter().position(|&r| Some(r) == state.role.as_ref());
        let rect = Rect::new(area.x, area.y, ROLES, area.h);
        let clicked = pass.list(
            ROLE_LIST,
            rect,
            TALL_ROW,
            roles.len(),
            selected.or(Some(usize::MAX)),
            |pass, i, row, _| {
                let Some(entry) = registry.staff.get(roles[i]) else {
                    return;
                };
                let pay = money(Money::from_units(entry.spec.monthly));
                let pay = strings.with("ui.business.staff.a_month", &pay);
                let has = business
                    .staff()
                    .iter()
                    .filter(|e| &e.role == roles[i])
                    .count();
                let under = strings.with("ui.business.staff.employed", &has.to_string());
                let colors = row_colors(selected == Some(i));
                tall_row(pass, row, colors, [&entry.name, ""], "");
                let under = format!("{pay}, {under}");
                pass.text(row.x + 3, row.y + 13, &under, colors[1]);
            },
        );
        if let Some(i) = clicked {
            state.role = Some(roles[i].clone());
        }

        let side = Rect::new(area.x + ROLES + 4, area.y, ABOUT, area.h);
        let mut column = Column::new(side);
        if let Some(role) = &state.role
            && let Some(entry) = registry.staff.get(role)
        {
            column.text(pass, &entry.name, theme::HEADING);
            column.text(pass, &entry.spec.about, theme::TEXT);
            column.gap();
            let fee = money(Money::from_units(entry.spec.hire_fee));
            let pay = money(Money::from_units(entry.spec.monthly));
            let cost = fill(strings, "ui.business.staff.cost", &[&fee, &pay]);
            column.text(pass, &cost, theme::MONEY);
            column.gap();
            let rect = Rect::new(side.x, column.y, side.w, BUTTON);
            column.y += BUTTON + 4;
            let label = strings.get("ui.business.staff.hire");
            command_button(
                pass,
                strings,
                world,
                (WidgetId("business.hire", 0), rect),
                &label,
                Command::Hire { role: role.clone() },
                actions,
            );
            column.text(
                pass,
                &strings.get("ui.business.staff.help"),
                theme::TEXT_SOFT,
            );
        }
        column.gap();
        column.text(
            pass,
            &strings.get("ui.business.staff.candidates"),
            theme::HEADING,
        );
        column.text(
            pass,
            &strings.get("ui.business.staff.candidates_help"),
            theme::TEXT_SOFT,
        );
        let week = business.candidate_week();
        for candidate in business.candidates(registry) {
            let name = name_of(registry, &candidate.role);
            let pay = money(candidate.monthly);
            let label = if candidate.lift == 0 {
                fill(strings, "ui.business.staff.candidate_plain", &[name, &pay])
            } else {
                let lift = candidate.lift.to_string();
                fill(strings, "ui.business.staff.candidate", &[name, &lift, &pay])
            };
            let rect = Rect::new(side.x, column.y, side.w, BUTTON);
            column.y += BUTTON + 2;
            let id = WidgetId("business.candidate", u32::from(candidate.slot));
            command_button(
                pass,
                strings,
                world,
                (id, rect),
                &label,
                Command::HireCandidate {
                    week,
                    slot: candidate.slot,
                },
                actions,
            );
        }

        // Rules for the technicians' upkeep, in a window of their own.
        column.gap();
        let rect = Rect::new(side.x, column.y, side.w, BUTTON);
        let label = strings.get("ui.ops.open_plans");
        let tip = strings.get("ui.ops.open_plans_tip");
        if pass.button(
            WidgetId("business.maintenance", 0),
            rect,
            &label,
            false,
            &tip,
        ) {
            actions.push(Action::Open(Screen::Maintenance));
        }

        // Who has been.
        let x = area.x + ROLES + ABOUT + 8;
        let side = Rect::new(x, area.y, area.right() - x, area.h);
        let mut column = Column::new(side);
        let payroll = fill(
            strings,
            "ui.business.staff.payroll",
            &[
                &business.staff().len().to_string(),
                &MAX_STAFF.to_string(),
                &money(business.monthly_wages(registry)),
            ],
        );
        column.text(pass, &payroll, theme::TEXT);
        column.gap();
        let staff = business.staff();
        if state
            .employee
            .is_some_and(|n| staff.iter().all(|e| e.number != n))
        {
            state.employee = None;
        }
        let selected = staff.iter().position(|e| Some(e.number) == state.employee);
        let list = column.rest(BUTTON * 4 + 6 + DETAILS);
        if staff.is_empty() {
            let text = strings.get("ui.business.staff.nobody");
            column.text(pass, &text, theme::TEXT_SOFT);
            return;
        }
        let clicked = pass.list(
            EMPLOYEES,
            list,
            TALL_ROW,
            staff.len(),
            selected.or(Some(usize::MAX)),
            |pass, i, row, _| {
                let employee = &staff[i];
                let since = employee.since.to_string();
                let under = strings.with("ui.business.staff.since", &since);
                let colors = row_colors(selected == Some(i));
                let name = name_of(registry, &employee.role);
                tall_row(pass, row, colors, [name, ""], &under);
            },
        );
        if let Some(i) = clicked {
            state.employee = Some(staff[i].number);
        }
        let Some(employee) = staff.iter().find(|e| Some(e.number) == state.employee) else {
            let rect = Rect::new(side.x, list.bottom() + 2, side.w, BUTTON);
            let label = strings.get("ui.business.staff.let_go");
            let tip = strings.get("ui.business.staff.choose");
            let id = WidgetId("business.dismiss", 0);
            crate::hud::servers::action_button(pass, id, rect, &label, false, &tip);
            return;
        };
        let mut details = Column::new(Rect::new(side.x, list.bottom() + 2, side.w, DETAILS));
        for line in details_of(strings, registry, employee) {
            details.text(pass, &line, theme::TEXT_SOFT);
        }
        let number = employee.number;
        let half = (side.w - 2) / 2;
        let y = list.bottom() + 2 + DETAILS;
        let cell = |row: i32, col: i32| {
            Rect::new(
                side.x + col * (half + 2),
                y + row * (BUTTON + 2),
                half,
                BUTTON,
            )
        };
        let next = match employee.shift {
            Shift::Day => Shift::Evening,
            Shift::Evening => Shift::Night,
            Shift::Night => Shift::Day,
        };
        command_button(
            pass,
            strings,
            world,
            (WidgetId("business.shift", 0), cell(0, 0)),
            &strings.get("ui.business.staff.shift_button"),
            Command::SetShift {
                number,
                shift: next,
            },
            actions,
        );
        let label = strings.get(if employee.on_call {
            "ui.business.staff.off_call"
        } else {
            "ui.business.staff.on_call"
        });
        command_button(
            pass,
            strings,
            world,
            (WidgetId("business.on_call", 0), cell(0, 1)),
            &label,
            Command::SetOnCall {
                number,
                on_call: !employee.on_call,
            },
            actions,
        );
        for (i, trade) in Trade::ALL.into_iter().enumerate() {
            let row = 1 + (i as i32) / 2;
            let col = (i as i32) % 2;
            let name = strings.get(trade_key(trade));
            let label = fill(strings, "ui.business.staff.course", &[&name]);
            command_button(
                pass,
                strings,
                world,
                (WidgetId("business.course", i as u32), cell(row, col)),
                &label,
                Command::SendOnCourse { number, trade },
                actions,
            );
        }
        command_button(
            pass,
            strings,
            world,
            (WidgetId("business.dismiss", 0), cell(3, 0)),
            &strings.get("ui.business.staff.let_go"),
            Command::Dismiss { number },
            actions,
        );
    }
}

/// Room for the lines about the person chosen.
const DETAILS: i32 = 62;

fn trade_key(trade: Trade) -> &'static str {
    match trade {
        Trade::Hardware => "ui.business.staff.trade_hardware",
        Trade::Network => "ui.business.staff.trade_network",
        Trade::Power => "ui.business.staff.trade_power",
        Trade::Support => "ui.business.staff.trade_support",
    }
}

fn details_of(strings: &Strings, registry: &Registry, e: &Employee) -> Vec<String> {
    let shift = strings.get(match e.shift {
        Shift::Day => "ui.business.staff.shift_day",
        Shift::Evening => "ui.business.staff.shift_evening",
        Shift::Night => "ui.business.staff.shift_night",
    });
    let level = |t| e.level(registry, t).to_string();
    let mut lines = vec![
        shift,
        fill(
            strings,
            "ui.business.staff.levels",
            &[
                &level(Trade::Hardware),
                &level(Trade::Network),
                &level(Trade::Power),
                &level(Trade::Support),
            ],
        ),
        fill(
            strings,
            "ui.business.staff.tired",
            &[&(e.fatigue / 10).to_string()],
        ),
    ];
    let desk = registry
        .staff
        .get(&e.role)
        .is_some_and(|s| matches!(s.spec.job, StaffJob::Support | StaffJob::NightSupport));
    if desk {
        let speed = e.desk_speed(registry).to_string();
        lines.push(strings.with("ui.ops.desk_speed", &speed));
    }
    if let Some(course) = e.course {
        let name = strings.get(trade_key(course.trade));
        let days = course.minutes_left.div_ceil(24 * 60).to_string();
        lines.push(fill(
            strings,
            "ui.business.staff.on_course",
            &[&name, &days],
        ));
    }
    lines
}
