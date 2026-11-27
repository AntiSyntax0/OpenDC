//! Everything a player can do to the game state.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::{GameState, Money};

pub const MAX_NAME_CHARS: usize = 40;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Command {
    RenameCompany { name: String },
    TakeLoan { amount: Money },
    RepayLoan { amount: Money },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandError {
    InvalidName,
    AmountNotPositive,
    OverLoanLimit,
    OverRepayment,
    NotEnoughCash,
}

impl CommandError {
    /// Language file key for the message.
    pub fn key(self) -> &'static str {
        match self {
            Self::InvalidName => "error.invalid_name",
            Self::AmountNotPositive => "error.amount_not_positive",
            Self::OverLoanLimit => "error.over_loan_limit",
            Self::OverRepayment => "error.over_repayment",
            Self::NotEnoughCash => "error.not_enough_cash",
        }
    }
}

impl fmt::Display for CommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.key())
    }
}

impl std::error::Error for CommandError {}

pub(crate) fn valid_name(name: &str) -> bool {
    !name.trim().is_empty()
        && name.chars().count() <= MAX_NAME_CHARS
        && !name.chars().any(char::is_control)
}

fn require(ok: bool, error: CommandError) -> Result<(), CommandError> {
    if ok { Ok(()) } else { Err(error) }
}

impl GameState {
    /// Applies a command, or leaves the state untouched and says why not.
    /// Commands do not advance time, so they work while the game is paused.
    pub fn apply(&mut self, command: &Command) -> Result<(), CommandError> {
        use CommandError as E;
        let company = &mut self.company;
        match command {
            Command::RenameCompany { name } => {
                require(valid_name(name), E::InvalidName)?;
                company.name.clone_from(name);
            }
            &Command::TakeLoan { amount } => {
                require(amount > Money::ZERO, E::AmountNotPositive)?;
                require(
                    amount <= company.loan_limit.minus(company.loan),
                    E::OverLoanLimit,
                )?;
                company.loan = company.loan.plus(amount);
                company.cash = company.cash.plus(amount);
            }
            &Command::RepayLoan { amount } => {
                require(amount > Money::ZERO, E::AmountNotPositive)?;
                require(amount <= company.loan, E::OverRepayment)?;
                require(amount <= company.cash, E::NotEnoughCash)?;
                company.loan = company.loan.minus(amount);
                company.cash = company.cash.minus(amount);
            }
        }
        Ok(())
    }
}
