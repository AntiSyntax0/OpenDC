//! The complete game state and the passage of time.

use std::collections::VecDeque;
use std::fmt;

use opendc_data::defs::StartLayout;
use opendc_data::{Date, Id, Registry, fnv1a64};
use serde::{Deserialize, Serialize};

use crate::command::valid_name;
use crate::{Money, Rng};

/// One tick is one game minute.
pub const TICKS_PER_DAY: u32 = 24 * 60;
/// Tick rate at normal speed, which makes a game day last two minutes.
pub const TICKS_PER_SECOND: u32 = 12;
/// Days of history kept for reports.
const HISTORY_DAYS: usize = 90;
/// Interest accrues in parts of a cent: basis points per year.
const INTEREST_DIVISOR: i128 = 10_000 * 365;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Company {
    pub name: String,
    pub cash: Money,
    pub loan: Money,
    pub loan_limit: Money,
    pub loan_rate_bps: u32,
    /// Interest owed that is still less than one cent.
    interest_remainder: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DaySummary {
    pub date: Date,
    pub interest: Money,
    pub closing_cash: Money,
}

/// What the player chose on the new game screen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewGame {
    pub start: Id,
    pub company_name: String,
    pub seed: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NewGameError {
    UnknownStart(Id),
    InvalidName,
}

impl fmt::Display for NewGameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownStart(id) => write!(f, "there is no start called {id}"),
            Self::InvalidName => f.write_str("that company name cannot be used"),
        }
    }
}

impl std::error::Error for NewGameError {}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameState {
    tick: u64,
    date: Date,
    pub(crate) company: Company,
    layout: StartLayout,
    rng: Rng,
    history: VecDeque<DaySummary>,
}

impl GameState {
    pub fn new(registry: &Registry, options: &NewGame) -> Result<Self, NewGameError> {
        let start = &registry
            .start
            .get(&options.start)
            .ok_or_else(|| NewGameError::UnknownStart(options.start.clone()))?
            .spec;
        if !valid_name(&options.company_name) {
            return Err(NewGameError::InvalidName);
        }
        Ok(Self {
            tick: 0,
            date: start.date,
            company: Company {
                name: options.company_name.clone(),
                // A starting loan is on top of the starting cash.
                cash: Money::from_units(start.cash).plus(Money::from_units(start.loan)),
                loan: Money::from_units(start.loan),
                loan_limit: Money::from_units(start.loan_limit),
                loan_rate_bps: start.loan_rate_bps,
                interest_remainder: 0,
            },
            layout: start.layout,
            rng: Rng::new(options.seed, 0),
            history: VecDeque::new(),
        })
    }

    pub fn tick(&self) -> u64 {
        self.tick
    }

    pub fn date(&self) -> Date {
        self.date
    }

    /// Minutes since midnight.
    pub fn minute_of_day(&self) -> u32 {
        (self.tick % u64::from(TICKS_PER_DAY)) as u32
    }

    pub fn company(&self) -> &Company {
        &self.company
    }

    pub fn layout(&self) -> StartLayout {
        self.layout
    }

    /// Past days, oldest first.
    pub fn history(&self) -> impl Iterator<Item = &DaySummary> {
        self.history.iter()
    }

    /// Advances one game minute.
    pub fn step(&mut self) {
        self.tick += 1;
        if self.minute_of_day() == 0 {
            self.end_day();
        }
    }

    fn end_day(&mut self) {
        let company = &mut self.company;
        let accrued = i128::from(company.loan.cents()) * i128::from(company.loan_rate_bps)
            + i128::from(company.interest_remainder);
        let interest =
            Money::from_cents(i64::try_from(accrued / INTEREST_DIVISOR).unwrap_or(i64::MAX));
        company.interest_remainder = (accrued % INTEREST_DIVISOR) as u32;
        company.cash = company.cash.minus(interest);

        if self.history.len() == HISTORY_DAYS {
            self.history.pop_front();
        }
        self.history.push_back(DaySummary {
            date: self.date,
            interest,
            closing_cash: company.cash,
        });
        self.date = self.date.next();
    }

    /// A fingerprint of the whole state, for detecting divergence.
    pub fn hash(&self) -> u64 {
        let bytes = postcard::to_stdvec(self).expect("game state is always serializable");
        fnv1a64(&bytes)
    }
}
