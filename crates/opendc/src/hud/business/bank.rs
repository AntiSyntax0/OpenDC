//! The bank: the loans on offer, and those being repaid.

use opendc_sim::Command;
use opendc_sim::business::DEFAULT_DAYS;
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::{BUTTON, command_button};
use crate::hud::column::Column;
use crate::hud::words::fill;
use crate::hud::{Action, Hud, World};

const ROW: i32 = BUTTON + 6;
const BUTTON_WIDTH: i32 = 96;

impl Hud {
    pub(super) fn bank_tab(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let (registry, business) = (world.registry, world.game.business());
        let mut column = Column::new(area);

        column.text(
            pass,
            &strings.get("ui.business.bank.heading"),
            theme::HEADING,
        );
        column.text(
            pass,
            &strings.with("ui.business.bank.hint", &DEFAULT_DAYS.to_string()),
            theme::TEXT_SOFT,
        );
        if business.loans_locked_days() > 0 {
            column.text(
                pass,
                &strings.with(
                    "ui.business.bank.locked",
                    &business.loans_locked_days().to_string(),
                ),
                theme::WARNING,
            );
        }
        column.gap();

        // Smallest first, as a company climbs from one to the next.
        let mut offers: Vec<_> = registry.loan.iter().collect();
        offers.sort_by_key(|(_, entry)| (entry.spec.min_level, entry.spec.amount));
        for (n, (id, entry)) in offers.into_iter().enumerate() {
            if column.room() < 3 * ROW {
                break;
            }
            let spec = &entry.spec;
            let line = fill(
                strings,
                "ui.business.bank.offer",
                &[
                    &entry.name,
                    &crate::locale::money(opendc_sim::Money::from_units(spec.amount)),
                    &format!("{}", f64::from(spec.rate_bps) / 100.0),
                    &spec.days.to_string(),
                ],
            );
            column.text(pass, &line, theme::TEXT);
            column.text(pass, &spec.about, theme::TEXT_SOFT);
            let y = column.y;
            column.y += ROW;
            let rect = Rect::new(area.x + 2, y, BUTTON_WIDTH, BUTTON);
            if let Some(loan) = business.bank_loans().iter().find(|l| l.offer == *id) {
                let line = fill(
                    strings,
                    "ui.business.bank.repaying",
                    &[
                        &crate::locale::money(loan.owed),
                        &crate::locale::money(loan.per_day),
                        &loan.days_left.to_string(),
                    ],
                );
                command_button(
                    pass,
                    strings,
                    world,
                    (WidgetId("business.bank_repay", n as u32), rect),
                    &strings.get("ui.business.bank.repay"),
                    Command::RepayBankLoan { offer: id.clone() },
                    actions,
                );
                pass.text(rect.right() + 8, y + 4, &line, theme::TEXT);
                if loan.missed > 0 {
                    column.text(
                        pass,
                        &strings.with("ui.business.bank.missed", &loan.missed.to_string()),
                        theme::WARNING,
                    );
                }
            } else if business.level() >= spec.min_level {
                command_button(
                    pass,
                    strings,
                    world,
                    (WidgetId("business.bank_take", n as u32), rect),
                    &strings.get("ui.business.bank.take"),
                    Command::TakeBankLoan { offer: id.clone() },
                    actions,
                );
            } else {
                pass.text(
                    rect.x,
                    y + 4,
                    &strings.with("ui.business.bank.needs", &spec.min_level.to_string()),
                    theme::TEXT_SOFT,
                );
            }
            column.gap();
        }
    }
}
