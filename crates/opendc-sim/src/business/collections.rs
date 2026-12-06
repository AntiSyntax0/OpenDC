//! Clients who stop paying: what they owe, cutting their service off until
//! they settle, and the tool that does that by itself.

use serde::{Deserialize, Serialize};

use super::clients::DAYS_PER_MONTH;
use super::{Business, Client, ClientState, Event, Ground, Leaving};
use crate::{CommandError as E, Money};

/// What buying automatic suspension costs, and then each month.
pub const AUTO_SUSPEND_FEE: Money = Money::from_units(600);
pub const AUTO_SUSPEND_MONTHLY: Money = Money::from_units(12);
/// The most months it can be told to wait.
pub const AUTO_SUSPEND_MOST_MONTHS: u8 = 3;
/// The late fee for each week suspended, in percent of the monthly price, and
/// the least it comes to.
pub const LATE_FEE_PERCENT: i64 = 5;
const LEAST_LATE_FEE: Money = Money::from_units(1);
/// The chance in thousandths, each day, that a late client who is still being
/// served pays up. With nothing to lose, few hurry.
const PAYS_SERVED: u32 = 20;
/// The same once they are cut off.
const PAYS_CUT_OFF: u32 = 120;
/// The chance in thousandths, each day, that a client who is cut off walks
/// away from what they owe.
const LEAVES_CUT_OFF: u32 = 15;
/// After this many days a client who is still served may vanish owing, and the
/// chance in thousandths each day that they do.
const VANISHES_AFTER: u16 = 60;
const VANISHES: u32 = 30;
/// How much being cut off sours a client.
const CUT_OFF_UPSET: i64 = 50;

/// What a client who has stopped paying owes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Arrears {
    pub owed: Money,
    /// How much of that is late fees.
    pub fees: Money,
    /// Days since they stopped paying.
    pub days: u16,
    /// Days of this spell cut off.
    pub cut_off_days: u16,
    /// Whether the player brought their service back, so that the tool leaves
    /// them be.
    pub spared: bool,
}

impl Client {
    /// What is added to their bill for each week they are cut off.
    pub fn late_fee(&self) -> Money {
        Money::from_cents(self.monthly_price().cents() * LATE_FEE_PERCENT / 100).max(LEAST_LATE_FEE)
    }
}

impl Business {
    /// The months overdue after which late clients are cut off by themselves,
    /// if that has been bought.
    pub fn auto_suspend(&self) -> Option<u8> {
        self.auto_suspend
    }

    /// How often clients fall behind, in percent of usual.
    pub(crate) fn set_late_percent(&mut self, percent: u16) {
        self.late_percent = percent;
    }

    /// Buys, changes or drops automatic suspension, and says what it costs.
    pub(crate) fn set_auto_suspend(&mut self, months: Option<u8>) -> Result<Money, E> {
        if months.is_some_and(|m| !(1..=AUTO_SUSPEND_MOST_MONTHS).contains(&m))
            || months == self.auto_suspend
        {
            return Err(E::NothingToDo);
        }
        let bought = self.auto_suspend.is_none();
        self.auto_suspend = months;
        Ok(if bought {
            AUTO_SUSPEND_FEE
        } else {
            Money::ZERO
        })
    }

    /// Cuts off a client who is behind, or brings their service back.
    pub(crate) fn suspend_client(
        &mut self,
        ground: &mut Ground<'_>,
        number: u32,
        suspend: bool,
    ) -> Result<(), E> {
        let client = self.clients.get(&number).ok_or(E::UnknownClient)?;
        if suspend {
            if client.arrears.is_none() {
                return Err(E::NotOverdue);
            }
            if client.state != ClientState::Active {
                return Err(E::NothingToDo);
            }
            self.cut_off(ground, number);
        } else {
            if client.state != ClientState::Suspended {
                return Err(E::NothingToDo);
            }
            self.bring_back(ground, number);
            if let Some(arrears) = self
                .clients
                .get_mut(&number)
                .and_then(|c| c.arrears.as_mut())
            {
                arrears.spared = true;
            }
        }
        Ok(())
    }

    fn cut_off(&mut self, ground: &mut Ground<'_>, number: u32) {
        self.close_tickets(ground.plant, number);
        let Some(client) = self.clients.get_mut(&number) else {
            return;
        };
        client.state = ClientState::Suspended;
        client.slow_now = false;
        client.slow_hours = 0;
        client.down_minutes = 0;
        client.upset(CUT_OFF_UPSET);
        if let Some(arrears) = &mut client.arrears {
            arrears.cut_off_days = 0;
        }
        let (who, plan) = (client.name.clone(), client.terms.name.clone());
        self.tell(ground.date, &who, &plan, Event::Suspended);
        // Colocation clients' own machines are switched off until they pay.
        if ground.plant.switch_client(number, true) {
            self.tell(ground.date, &who, &plan, Event::MachinesOff);
        }
    }

    fn bring_back(&mut self, ground: &mut Ground<'_>, number: u32) {
        let date = ground.date;
        let day = self.day;
        let Some(client) = self.clients.get_mut(&number) else {
            return;
        };
        client.state = ClientState::Active;
        // A term that ran out meanwhile starts over.
        if client.renews_day <= day {
            client.renews_day = day + u32::from(client.months) * DAYS_PER_MONTH;
        }
        let (who, plan) = (client.name.clone(), client.terms.name.clone());
        self.tell(date, &who, &plan, Event::Resumed);
        if ground.plant.switch_client(number, false) {
            self.tell(date, &who, &plan, Event::MachinesOn);
        }
    }

    /// They settle everything, and get their service back if it was off.
    fn pay_up(&mut self, ground: &mut Ground<'_>, number: u32) {
        let Some(client) = self.clients.get_mut(&number) else {
            return;
        };
        let Some(arrears) = client.arrears.take() else {
            return;
        };
        let cut_off = client.state == ClientState::Suspended;
        let (who, plan) = (client.name.clone(), client.terms.name.clone());
        let today = &mut self.books.today;
        today.sales = today.sales.plus(arrears.owed.minus(arrears.fees));
        today.late_fees = today.late_fees.plus(arrears.fees);
        ground.company.cash = ground.company.cash.plus(arrears.owed);
        self.tell(ground.date, &who, &plan, Event::PaidUp);
        if cut_off {
            self.bring_back(ground, number);
        }
    }

    /// A day for everyone who is behind, and the chance of falling behind for
    /// those whose monthly payment is due.
    pub(super) fn collect(&mut self, ground: &mut Ground<'_>) {
        let numbers: Vec<u32> = self.clients.keys().copied().collect();
        for number in numbers {
            let day = self.day;
            let Some(client) = self.clients.get_mut(&number) else {
                continue;
            };
            let cut_off = client.state == ClientState::Suspended;
            if !cut_off && client.state != ClientState::Active {
                continue;
            }
            let weekly = client.late_fee();
            let Some(arrears) = &mut client.arrears else {
                // Payment is due every month from the day service began.
                let served = day.saturating_sub(client.state_day);
                if served > 0 && served.is_multiple_of(DAYS_PER_MONTH) {
                    let usual = ground
                        .registry
                        .segment
                        .get(&client.segment)
                        .map_or(0, |s| u32::from(s.spec.late_milli));
                    let chance = usual * u32::from(self.late_percent) / 100;
                    if chance > 0 && ground.rng.below(1000) < chance {
                        // Last month's payment comes back unpaid.
                        let bill = client.price_today();
                        client.arrears = Some(Arrears {
                            owed: bill,
                            ..Arrears::default()
                        });
                        let today = &mut self.books.today;
                        today.bounced = today.bounced.plus(bill);
                        ground.company.cash = ground.company.cash.minus(bill);
                        let (who, plan) = (client.name.clone(), client.terms.name.clone());
                        self.tell(ground.date, &who, &plan, Event::PaymentLate);
                    }
                }
                continue;
            };
            arrears.days = arrears.days.saturating_add(1);
            if cut_off {
                arrears.cut_off_days = arrears.cut_off_days.saturating_add(1);
                if arrears.cut_off_days.is_multiple_of(7) {
                    arrears.fees = arrears.fees.plus(weekly);
                    arrears.owed = arrears.owed.plus(weekly);
                }
            }
            let (days, spared) = (arrears.days, arrears.spared);
            let pays = if cut_off { PAYS_CUT_OFF } else { PAYS_SERVED };
            if ground.rng.below(1000) < pays {
                self.pay_up(ground, number);
                continue;
            }
            let leaves = if cut_off {
                LEAVES_CUT_OFF
            } else if days > VANISHES_AFTER {
                VANISHES
            } else {
                0
            };
            if leaves > 0 && ground.rng.below(1000) < leaves {
                self.leave(ground, number, Leaving::Unpaid);
                continue;
            }
            let due = self
                .auto_suspend
                .is_some_and(|m| u32::from(days) >= u32::from(m) * DAYS_PER_MONTH);
            if due && !cut_off && !spared {
                self.cut_off(ground, number);
            }
        }
    }
}
