//! What a mod's script may do to a game. The simulation runs no scripts: the
//! game runs them, and what they ask for comes in as ordinary commands, so a
//! replay needs neither the scripts nor anything to run them with.

use opendc_data::{Id, Registry};
use serde::{Deserialize, Serialize};

use crate::server::{Design, Goods, Line, Order};
use crate::{CommandError as E, GameState, Money};

/// The most money a script may add or take at once, in whole units.
pub const MOST_SCRIPT_MONEY: i64 = 1_000_000_000;
/// The most parts or servers a script may hand over at once.
pub const MOST_SCRIPT_GOODS: u16 = 100;
/// Offers on the board, past which a script cannot post more.
pub const MOST_OFFERS: usize = 20;
/// The most a mod's script may remember, in bytes.
pub const MOST_SCRIPT_STATE: usize = 32 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScriptAction {
    /// Pays the company, or with a negative amount charges it, even into
    /// debt.
    Money { amount: Money },
    /// Puts parts in the store. Only equipment, cable and spares go there.
    GiveParts {
        part: Id,
        /// For cable, the length. Otherwise zero.
        length_m: u16,
        count: u16,
    },
    /// Puts servers built to a ready-made design in the store.
    GiveServers { design: Id, count: u16 },
    /// Posts a job of one kind to the board.
    PostJob { contract: Id },
    /// Keeps what the script wants to know the next time it runs.
    Remember { state: String },
}

impl GameState {
    /// What a mod's script asked to be remembered, if it has run in this
    /// game.
    pub fn script_state(&self, module: &str) -> Option<&str> {
        self.script_state.get(module).map(String::as_str)
    }

    pub(crate) fn run_script(
        &mut self,
        registry: &Registry,
        module: &str,
        action: &ScriptAction,
    ) -> Result<(), E> {
        let goods = |count: u16| {
            if (1..=MOST_SCRIPT_GOODS).contains(&count) {
                Ok(count)
            } else {
                Err(E::TooMuchAtOnce)
            }
        };
        match action {
            &ScriptAction::Money { amount } => {
                let most = Money::from_units(MOST_SCRIPT_MONEY);
                if amount > most || amount < Money::ZERO.minus(most) {
                    return Err(E::TooMuchAtOnce);
                }
                self.company.cash = self.company.cash.plus(amount);
                self.business.record_mod_money(amount);
            }
            ScriptAction::GiveParts {
                part,
                length_m,
                count,
            } => {
                crate::server::check_stock(registry, part, *length_m)?;
                let given = Goods::Part {
                    part: part.clone(),
                    length_m: *length_m,
                };
                self.hand_over(registry, module, given, goods(*count)?);
            }
            ScriptAction::GiveServers { design, count } => {
                let entry = registry.server_design.get(design).ok_or(E::UnknownItem)?;
                let design =
                    Design::from_preset(registry, &entry.spec).map_err(|_| E::BadDesign)?;
                let given = Goods::Server(Box::new(design));
                self.hand_over(registry, &entry.name, given, goods(*count)?);
            }
            ScriptAction::PostJob { contract } => {
                if !registry.contract.contains_key(contract) {
                    return Err(E::UnknownItem);
                }
                if self.business.offers().len() >= MOST_OFFERS {
                    return Err(E::NothingToDo);
                }
                if !self.business.post_job(registry, contract) {
                    return Err(E::NothingToDo);
                }
            }
            ScriptAction::Remember { state } => {
                if state.len() > MOST_SCRIPT_STATE {
                    return Err(E::TooMuchAtOnce);
                }
                self.script_state.insert(module.to_owned(), state.clone());
            }
        }
        Ok(())
    }

    /// Puts goods straight into the store, with no order or truck.
    fn hand_over(&mut self, registry: &Registry, name: &str, goods: Goods, count: u16) {
        let order = Order {
            number: 0,
            name: name.to_owned(),
            lines: vec![Line {
                goods,
                count,
                paid_each: Money::ZERO,
            }],
            ordered_tick: self.tick(),
            arrives_tick: self.tick(),
            supplies: false,
            exempt: false,
            before_trees: false,
        };
        self.plant.receive(registry, &mut self.rng, &order);
        self.plant.claim();
    }
}
