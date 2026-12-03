//! Bank loans: offers that open with the company's reputation level, repaid
//! by the day, and what a missed payment costs.

use opendc_data::{Id, Registry};
use serde::{Deserialize, Serialize};

use super::{Business, Event, Ground};
use crate::{CommandError as E, Money};

const DAYS_PER_YEAR: i128 = 365;
/// Days of missed payments in a row that make a default.
pub const DEFAULT_DAYS: u8 = 5;
/// Days the bank lends nothing after a default.
pub const LOCK_DAYS: u16 = 90;
/// The fee for a day's payment that is missed, in percent of the payment.
const LATE_FEE_PERCENT: i64 = 10;
/// What the bank adds to what is owed on a default, in percent.
const PENALTY_PERCENT: i64 = 15;
/// Reputation lost, in thousandths of a point, for a missed day and for a
/// default.
const MISSED_COST: i64 = 2_000;
const DEFAULT_COST: i64 = 20_000;

/// A loan being repaid.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BankLoan {
    pub offer: Id,
    /// What is still owed of the amount lent.
    pub owed: Money,
    pub per_day: Money,
    pub rate_bps: u32,
    pub days_left: u16,
    pub missed: u8,
    #[serde(default)]
    remainder: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Loans {
    taken: Vec<BankLoan>,
    /// Days left that the bank lends nothing.
    lock: u16,
}

impl Business {
    /// The loans being repaid.
    pub fn bank_loans(&self) -> &[BankLoan] {
        &self.loans.taken
    }

    /// Days left that the bank lends nothing, after a default.
    pub fn loans_locked_days(&self) -> u16 {
        self.loans.lock
    }

    /// What the bank asks, from the interest on what is owed for a day to the
    /// day's payment.
    fn bank_payment(loan: &BankLoan) -> (Money, i128) {
        let interest_scaled =
            i128::from(loan.owed.cents()) * i128::from(loan.rate_bps) + i128::from(loan.remainder);
        (loan.per_day, interest_scaled)
    }

    pub(crate) fn take_bank_loan(&mut self, ground: &mut Ground<'_>, offer: &Id) -> Result<(), E> {
        let entry = ground.registry.loan.get(offer).ok_or(E::UnknownLoan)?;
        if self.loans.lock > 0 {
            return Err(E::LoanLocked);
        }
        if self.level() < entry.spec.min_level && !self.all_unlocked {
            return Err(E::NeedsReputation);
        }
        if self.loans.taken.iter().any(|l| l.offer == *offer) {
            return Err(E::LoanTaken);
        }
        let amount = Money::from_units(entry.spec.amount);
        let days = i64::from(entry.spec.days);
        self.loans.taken.push(BankLoan {
            offer: offer.clone(),
            owed: amount,
            per_day: Money::from_cents(amount.cents() / days),
            rate_bps: entry.spec.rate_bps,
            days_left: entry.spec.days,
            missed: 0,
            remainder: 0,
        });
        ground.company.cash = ground.company.cash.plus(amount);
        Ok(())
    }

    /// Pays off what is owed on a loan at once.
    pub(crate) fn repay_bank_loan(&mut self, ground: &mut Ground<'_>, offer: &Id) -> Result<(), E> {
        let at = self
            .loans
            .taken
            .iter()
            .position(|l| l.offer == *offer)
            .ok_or(E::UnknownLoan)?;
        let owed = self.loans.taken[at].owed;
        if !ground.company.can_pay(owed) {
            return Err(E::NotEnoughCash);
        }
        ground.company.cash = ground.company.cash.minus(owed);
        self.loans.taken.remove(at);
        Ok(())
    }

    /// A day's payments, and what a missed one costs.
    pub(super) fn loans_day(&mut self, ground: &mut Ground<'_>) {
        self.loans.lock = self.loans.lock.saturating_sub(1);
        let mut taken = std::mem::take(&mut self.loans.taken);
        let mut kept = Vec::new();
        for mut loan in taken.drain(..) {
            let (principal, scaled) = Self::bank_payment(&loan);
            let divisor = i128::from(10_000) * DAYS_PER_YEAR;
            let interest = Money::from_cents(i64::try_from(scaled / divisor).unwrap_or(0));
            let last = loan.days_left <= 1;
            let principal = if last || principal > loan.owed {
                loan.owed
            } else {
                principal
            };
            let due = principal.plus(interest);
            if ground.company.can_pay(due) {
                ground.company.cash = ground.company.cash.minus(due);
                self.books.today.interest = self.books.today.interest.plus(interest);
                loan.remainder = (scaled % divisor) as u32;
                loan.owed = loan.owed.minus(principal);
                loan.days_left = loan.days_left.saturating_sub(1);
                loan.missed = 0;
                if loan.owed > Money::ZERO && loan.days_left > 0 {
                    kept.push(loan);
                }
                continue;
            }
            loan.missed += 1;
            let name = ground
                .registry
                .loan
                .get(&loan.offer)
                .map_or(String::new(), |l| l.name.clone());
            let fee = Money::from_cents(due.cents() * LATE_FEE_PERCENT / 100);
            ground.company.cash = ground.company.cash.minus(fee);
            self.books.today.interest = self.books.today.interest.plus(fee);
            if loan.missed >= DEFAULT_DAYS {
                let penalty = Money::from_cents(loan.owed.cents() * PENALTY_PERCENT / 100);
                ground.company.cash = ground.company.cash.minus(loan.owed).minus(penalty);
                self.books.today.interest = self.books.today.interest.plus(penalty);
                self.loans.lock = LOCK_DAYS;
                self.credit(-DEFAULT_COST);
                self.tell(ground.date, &name, "", Event::LoanDefault);
            } else {
                self.credit(-MISSED_COST);
                self.tell(ground.date, &name, "", Event::LoanMissed);
                kept.push(loan);
            }
        }
        self.loans.taken = kept;
    }
}

/// What the bank would lend today, for a list: the offers a company at a
/// level can take.
pub fn open_offers(registry: &Registry, level: u32) -> impl Iterator<Item = &Id> {
    registry
        .loan
        .iter()
        .filter(move |(_, l)| l.spec.min_level <= level)
        .map(|(id, _)| id)
}
