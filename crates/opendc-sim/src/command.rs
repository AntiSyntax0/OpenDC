//! Everything a player can do to the game state.

use std::fmt;

use opendc_data::defs::{TrayCarries, TrayMount};
use opendc_data::geom::{Edge, Rect, Tile};
use opendc_data::{Id, Registry};
use serde::{Deserialize, Serialize};

use crate::campus::Campus;
use crate::server::{Design, Shop};
use crate::{GameState, Money};

pub const MAX_NAME_CHARS: usize = 40;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Command {
    RenameCompany {
        name: String,
    },
    TakeLoan {
        amount: Money,
    },
    RepayLoan {
        amount: Money,
    },
    /// Buys every tile in the area that is not yet owned.
    BuyLand {
        area: Rect,
    },
    SellLand {
        area: Rect,
    },
    LayFloor {
        area: Rect,
        kind: Id,
    },
    RemoveFloor {
        area: Rect,
    },
    /// Builds walls or doors.
    BuildWalls {
        edges: Vec<Edge>,
        kind: Id,
    },
    RemoveWalls {
        edges: Vec<Edge>,
    },
    LayTrays {
        tiles: Vec<Tile>,
        kind: Id,
    },
    RemoveTrays {
        tiles: Vec<Tile>,
        mount: TrayMount,
        carries: TrayCarries,
    },
    /// Has a provider connect the building through an outer wall.
    OrderHookup {
        plan: Id,
        edge: Edge,
        express: bool,
    },
    ChangeHookup {
        hookup: u32,
        plan: Id,
        express: bool,
    },
    CancelHookupChange {
        hookup: u32,
    },
    /// Saves a new server design, or replaces a saved one.
    SaveDesign {
        number: Option<u32>,
        name: String,
        design: Design,
    },
    DeleteDesign {
        number: u32,
    },
    /// Buys servers, to be put together and delivered.
    OrderServers {
        name: String,
        design: Design,
        count: u8,
    },
    CancelOrder {
        number: u32,
    },
    /// Removes a connection, or cancels one that is still being installed.
    RemoveHookup {
        hookup: u32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandError {
    InvalidName,
    AmountNotPositive,
    OverLoanLimit,
    OverRepayment,
    NotEnoughCash,
    NothingToDo,
    TooMuchAtOnce,
    UnknownItem,
    OutsideSite,
    OnRoad,
    NotYourLand,
    NotNextToYourLand,
    LandNotForSale,
    LandInUse,
    WouldSplitLand,
    NeedsFloor,
    NeedsRaisedFloor,
    TraysInTheWay,
    HookupInTheWay,
    HookupHere,
    NeedsOuterWall,
    NoRouteToStreet,
    NoExpress,
    UnknownHookup,
    HookupBusy,
    SamePlan,
    OtherProvider,
    BadDesign,
    UnknownDesign,
    TooManyDesigns,
    UnknownOrder,
    NotSold,
    StorageFull,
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
            Self::NothingToDo => "error.nothing_to_do",
            Self::TooMuchAtOnce => "error.too_much_at_once",
            Self::UnknownItem => "error.unknown_item",
            Self::OutsideSite => "error.outside_site",
            Self::OnRoad => "error.on_road",
            Self::NotYourLand => "error.not_your_land",
            Self::NotNextToYourLand => "error.not_next_to_your_land",
            Self::LandNotForSale => "error.land_not_for_sale",
            Self::LandInUse => "error.land_in_use",
            Self::WouldSplitLand => "error.would_split_land",
            Self::NeedsFloor => "error.needs_floor",
            Self::NeedsRaisedFloor => "error.needs_raised_floor",
            Self::TraysInTheWay => "error.trays_in_the_way",
            Self::HookupInTheWay => "error.hookup_in_the_way",
            Self::HookupHere => "error.hookup_here",
            Self::NeedsOuterWall => "error.needs_outer_wall",
            Self::NoRouteToStreet => "error.no_route_to_street",
            Self::NoExpress => "error.no_express",
            Self::UnknownHookup => "error.unknown_hookup",
            Self::HookupBusy => "error.hookup_busy",
            Self::SamePlan => "error.same_plan",
            Self::OtherProvider => "error.other_provider",
            Self::BadDesign => "error.bad_design",
            Self::UnknownDesign => "error.unknown_design",
            Self::TooManyDesigns => "error.too_many_designs",
            Self::UnknownOrder => "error.unknown_order",
            Self::NotSold => "error.not_sold",
            Self::StorageFull => "error.storage_full",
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

/// What a command would do to the company's money.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Quote {
    /// Negative for a refund.
    pub cost: Money,
    /// Why the command would be refused, if it would be.
    pub error: Option<CommandError>,
}

/// A change that has been checked but not paid for.
struct Work {
    change: Change,
    cost: Money,
}

enum Change {
    Campus(Box<Campus>),
    Shop(Box<Shop>),
}

impl GameState {
    /// Applies a command, or leaves the state untouched and says why not.
    /// Commands do not advance time, so they work while the game is paused.
    pub fn apply(&mut self, registry: &Registry, command: &Command) -> Result<(), CommandError> {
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
            _ => {
                let work = self.prepare(registry, command)?;
                require(self.can_afford(work.cost), E::NotEnoughCash)?;
                match work.change {
                    Change::Campus(campus) => self.campus = *campus,
                    Change::Shop(shop) => self.shop = *shop,
                }
                self.company.cash = self.company.cash.minus(work.cost);
            }
        }
        Ok(())
    }

    /// What [`GameState::apply`] would charge, without doing anything. The cost
    /// is zero if the command cannot be carried out at any price.
    pub fn quote(&self, registry: &Registry, command: &Command) -> Quote {
        let money_only = matches!(
            command,
            Command::RenameCompany { .. } | Command::TakeLoan { .. } | Command::RepayLoan { .. }
        );
        if money_only {
            return Quote {
                cost: Money::ZERO,
                error: self.clone().apply(registry, command).err(),
            };
        }
        match self.prepare(registry, command) {
            Ok(work) => Quote {
                cost: work.cost,
                error: (!self.can_afford(work.cost)).then_some(CommandError::NotEnoughCash),
            },
            Err(error) => Quote {
                cost: Money::ZERO,
                error: Some(error),
            },
        }
    }

    /// Refunds are always possible, even in debt.
    fn can_afford(&self, cost: Money) -> bool {
        cost <= Money::ZERO || cost <= self.company.cash
    }

    /// Works on a copy of the part of the state that a command changes, so
    /// that a refused command leaves no trace.
    fn prepare(&self, registry: &Registry, command: &Command) -> Result<Work, CommandError> {
        if let Some(work) = self.prepare_shop(registry, command)? {
            return Ok(work);
        }
        let mut campus = self.campus.clone();
        let now = self.tick();
        let cost = match command {
            Command::RenameCompany { .. }
            | Command::TakeLoan { .. }
            | Command::RepayLoan { .. } => unreachable!("handled by the caller"),
            &Command::BuyLand { area } => campus.buy_land(area)?,
            &Command::SellLand { area } => campus.sell_land(area)?,
            Command::LayFloor { area, kind } => campus.lay_floor(registry, *area, kind)?,
            &Command::RemoveFloor { area } => campus.remove_floor(area)?,
            Command::BuildWalls { edges, kind } => campus.build_walls(registry, edges, kind)?,
            Command::RemoveWalls { edges } => campus.remove_walls(edges)?,
            Command::LayTrays { tiles, kind } => campus.lay_trays(registry, tiles, kind)?,
            Command::RemoveTrays {
                tiles,
                mount,
                carries,
            } => campus.remove_trays(tiles, *mount, *carries)?,
            Command::OrderHookup {
                plan,
                edge,
                express,
            } => campus.order_hookup(registry, now, plan, *edge, *express)?,
            Command::ChangeHookup {
                hookup,
                plan,
                express,
            } => campus.change_hookup(registry, now, *hookup, plan, *express)?,
            &Command::CancelHookupChange { hookup } => campus.cancel_change(hookup)?,
            &Command::RemoveHookup { hookup } => campus.remove_hookup(hookup)?,
            Command::SaveDesign { .. }
            | Command::DeleteDesign { .. }
            | Command::OrderServers { .. }
            | Command::CancelOrder { .. } => unreachable!("handled by the shop"),
        };
        Ok(Work {
            change: Change::Campus(Box::new(campus)),
            cost,
        })
    }

    /// [`GameState::prepare`] for server commands. Returns nothing for others.
    fn prepare_shop(
        &self,
        registry: &Registry,
        command: &Command,
    ) -> Result<Option<Work>, CommandError> {
        let mut shop = match command {
            Command::SaveDesign { .. }
            | Command::DeleteDesign { .. }
            | Command::OrderServers { .. }
            | Command::CancelOrder { .. } => self.shop.clone(),
            _ => return Ok(None),
        };
        let cost = match command {
            Command::SaveDesign {
                number,
                name,
                design,
            } => {
                shop.save(*number, name, design)?;
                Money::ZERO
            }
            &Command::DeleteDesign { number } => {
                shop.delete(number)?;
                Money::ZERO
            }
            Command::OrderServers {
                name,
                design,
                count,
            } => {
                let when = (self.date(), self.tick());
                shop.order(registry, when, name, design, *count)?
            }
            &Command::CancelOrder { number } => Money::ZERO.minus(shop.cancel(number)?),
            _ => unreachable!("matched above"),
        };
        Ok(Some(Work {
            change: Change::Shop(Box::new(shop)),
            cost,
        }))
    }
}
