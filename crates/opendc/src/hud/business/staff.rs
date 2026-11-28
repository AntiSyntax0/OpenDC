//! The people who can be hired, and those who have been.

use opendc_data::Id;
use opendc_sim::business::MAX_STAFF;
use opendc_sim::{Command, Money};
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::{BUTTON, TALL_ROW, command_button};
use crate::catalog::money;
use crate::hud::column::Column;
use crate::hud::servers::{row_colors, tall_row};
use crate::hud::words::{fill, name_of};
use crate::hud::{Action, Hud, World};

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
        let list = column.rest(BUTTON + 2);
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
        let rect = Rect::new(side.x, list.bottom() + 2, side.w, BUTTON);
        let label = strings.get("ui.business.staff.let_go");
        match state.employee {
            Some(number) => {
                command_button(
                    pass,
                    strings,
                    world,
                    (WidgetId("business.dismiss", 0), rect),
                    &label,
                    Command::Dismiss { number },
                    actions,
                );
            }
            None => {
                let tip = strings.get("ui.business.staff.choose");
                let id = WidgetId("business.dismiss", 0);
                crate::hud::servers::action_button(pass, id, rect, &label, false, &tip);
            }
        }
    }
}
