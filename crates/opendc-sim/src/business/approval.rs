//! Which orders the player accepts by hand, and which are accepted at once.

use opendc_data::defs::ProductKind;
use serde::{Deserialize, Serialize};

use super::{Business, Ground};
use crate::{CommandError as E, Money};

/// The fewest and most days an order may wait for an answer.
pub const WAIT_DAYS: (u8, u8) = (3, 30);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ApprovalMode {
    /// Every order waits for the player.
    Manual,
    /// Every order is accepted at once, if there is room.
    Auto,
    /// Orders that fit the rules are accepted at once.
    Rules,
}

/// How orders are answered, for the whole game.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Approval {
    pub mode: ApprovalMode,
    /// The kinds of product accepted at once under the rules, one bit each in
    /// the order dedicated, virtual, service, colocation.
    pub kinds: u8,
    /// Under the rules, an order worth this much a month or more waits for the
    /// player. Zero is no limit.
    pub hold_from: Money,
    /// Days an order waits before the client goes elsewhere.
    pub wait_days: u8,
}

impl Default for Approval {
    fn default() -> Self {
        Self {
            mode: ApprovalMode::Auto,
            kinds: 0b1111,
            hold_from: Money::ZERO,
            wait_days: WAIT_DAYS.0,
        }
    }
}

impl Approval {
    fn bit(kind: ProductKind) -> u8 {
        1 << (kind as u8)
    }

    pub fn takes(&self, kind: ProductKind) -> bool {
        self.kinds & Self::bit(kind) != 0
    }

    /// Whether an order of this kind and monthly price waits for the player.
    pub fn holds(&self, kind: ProductKind, monthly: Money) -> bool {
        match self.mode {
            ApprovalMode::Manual => true,
            ApprovalMode::Auto => false,
            ApprovalMode::Rules => {
                !self.takes(kind) || (self.hold_from > Money::ZERO && monthly >= self.hold_from)
            }
        }
    }
}

impl Business {
    pub fn approval(&self) -> &Approval {
        &self.approval
    }

    pub(crate) fn set_approval(
        &mut self,
        ground: &mut Ground<'_>,
        approval: Approval,
    ) -> Result<(), E> {
        let approval = Approval {
            kinds: approval.kinds & 0b1111,
            wait_days: approval.wait_days.clamp(WAIT_DAYS.0, WAIT_DAYS.1),
            ..approval
        };
        if approval == self.approval {
            return Err(E::NothingToDo);
        }
        self.approval = approval;
        self.accept_waiting(ground);
        Ok(())
    }

    /// Accepts the orders that wait but now need no answer.
    fn accept_waiting(&mut self, ground: &mut Ground<'_>) {
        let ready = self.waiting_orders();
        for number in ready {
            // An order with no room waits, and goes elsewhere in time.
            let _ = self.answer_request(ground, number, true);
        }
    }
}
