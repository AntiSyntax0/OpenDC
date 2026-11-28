//! Support tickets: what clients ask for, who sees to it and how quickly.

use opendc_data::defs::{ProductKind, TicketCause};
use opendc_data::{Id, Registry};
use serde::{Deserialize, Serialize};

use super::{Business, ClientState, Ground};
use crate::plant::{Kind, Plant};
use crate::{CommandError as E, Money};

/// The hours the support desk is staffed.
pub const SUPPORT_HOURS: (u32, u32) = (8, 22);
/// How long automation takes over a ticket.
const AUTOMATED_MINUTES: u16 = 5;
/// Routine tickets a client may have open at once.
const OPEN_PER_CLIENT: usize = 2;
/// Chances of a routine ticket are in this many parts for each hour.
const HOURLY: u32 = 720 * 1000 * 100;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Priority {
    High,
    #[default]
    Normal,
    Low,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ticket {
    pub number: u32,
    pub client: u32,
    /// The kind of ticket, from the content.
    pub kind: Id,
    pub opened: u64,
    pub due: u64,
    /// Minutes of work left in it.
    pub left: u16,
    /// Whether the technician does it, at the machine.
    pub hands_on: bool,
    pub late: bool,
    /// For a move to a bigger plan, which one.
    pub upgrade: Option<u32>,
}

impl Business {
    /// Open tickets, oldest first.
    pub fn tickets(&self) -> &[Ticket] {
        &self.tickets
    }

    pub fn priority(&self, kind: &Id) -> Priority {
        self.priorities.get(kind).copied().unwrap_or_default()
    }

    pub fn is_automated(&self, kind: &Id) -> bool {
        self.automated.contains(kind)
    }

    pub(crate) fn set_priority(
        &mut self,
        registry: &Registry,
        kind: &Id,
        priority: Priority,
    ) -> Result<(), E> {
        if !registry.ticket.contains_key(kind) {
            return Err(E::UnknownItem);
        }
        if self.priority(kind) == priority {
            return Err(E::NothingToDo);
        }
        self.priorities.insert(kind.clone(), priority);
        Ok(())
    }

    /// Turns automation of a kind of ticket on or off, and says what the
    /// tools cost.
    pub(crate) fn set_automation(
        &mut self,
        registry: &Registry,
        plant: &mut Plant,
        kind: &Id,
        on: bool,
    ) -> Result<Money, E> {
        let entry = registry.ticket.get(kind).ok_or(E::UnknownItem)?;
        let fee = entry.spec.automate_fee.ok_or(E::CannotAutomate)?;
        let changed = if on {
            self.automated.insert(kind.clone())
        } else {
            self.automated.remove(kind)
        };
        if !changed {
            return Err(E::NothingToDo);
        }
        if !on {
            // Whatever was part way through goes back to the desk.
            for ticket in self.tickets.iter_mut().filter(|t| &t.kind == kind) {
                ticket.left = entry.spec.minutes;
            }
            return Ok(Money::ZERO);
        }
        for ticket in self.tickets.iter_mut().filter(|t| &t.kind == kind) {
            ticket.left = AUTOMATED_MINUTES;
            if ticket.hands_on {
                plant.drop_ticket_work(ticket.number);
                ticket.hands_on = false;
            }
        }
        Ok(Money::from_units(fee))
    }

    fn open_ticket(
        &mut self,
        ground: &mut Ground<'_>,
        client: u32,
        kind: &Id,
        upgrade: Option<u32>,
    ) {
        let Some(entry) = ground.registry.ticket.get(kind) else {
            return;
        };
        let spec = &entry.spec;
        let number = self.next_number();
        let automated = self.automated.contains(kind);
        let machine = self.clients.get(&client).and_then(|c| {
            c.host
                .or_else(|| ground.plant.client_gear(c.number).map(|(id, _)| id).next())
        });
        let hands_on = spec.hands_on && !automated && machine.is_some();
        let minutes = if automated {
            AUTOMATED_MINUTES
        } else {
            spec.minutes
        };
        if hands_on && let Some(gear) = machine {
            ground.plant.add_ticket_work(number, gear, minutes);
        }
        self.tickets.push(Ticket {
            number,
            client,
            kind: kind.clone(),
            opened: ground.now,
            due: ground.now + u64::from(spec.due_hours) * 60,
            left: minutes,
            hands_on,
            late: false,
            upgrade,
        });
    }

    /// Picks a kind of ticket for a client by the kinds' weights.
    fn pick_kind(
        &self,
        ground: &mut Ground<'_>,
        product: ProductKind,
        cause: TicketCause,
    ) -> Option<Id> {
        let kinds: Vec<(&Id, u32)> = ground
            .registry
            .ticket
            .iter()
            .filter(|(_, t)| t.spec.cause == cause && t.spec.products.contains(&product))
            .map(|(id, t)| (id, u32::from(t.spec.weight)))
            .collect();
        let total: u32 = kinds.iter().map(|&(_, w)| w).sum();
        if total == 0 {
            return None;
        }
        let mut pick = ground.rng.below(total);
        kinds.into_iter().find_map(|(id, weight)| {
            if pick < weight {
                Some(id.clone())
            } else {
                pick -= weight;
                None
            }
        })
    }

    fn has_ticket_of(&self, registry: &Registry, client: u32, cause: TicketCause) -> bool {
        self.tickets.iter().any(|t| {
            t.client == client
                && registry
                    .ticket
                    .get(&t.kind)
                    .is_some_and(|k| k.spec.cause == cause)
        })
    }

    /// An hour's new tickets: everyday requests, and complaints.
    pub(super) fn raise_tickets(&mut self, ground: &mut Ground<'_>) {
        let registry = ground.registry;
        let mut raised = Vec::new();
        for client in self.clients.values_mut() {
            if client.state != ClientState::Active {
                continue;
            }
            let Some(segment) = registry.segment.get(&client.segment) else {
                continue;
            };
            // Some systems leave their users more to ask about than others.
            let system = client
                .host
                .and_then(|g| self.members.get(&g))
                .and_then(|m| self.pools.iter().find(|p| p.number == m.pool))
                .and_then(|p| registry.os.get(&p.system))
                .map_or(100, |o| u32::from(o.spec.ticket_percent));
            let extra = client
                .addons
                .iter()
                .filter_map(|a| registry.addon.get(a))
                .fold(system, |sum, a| {
                    sum * u32::from(a.spec.ticket_percent) / 100
                });
            if ground.rng.below(HOURLY) < segment.spec.tickets_milli * extra {
                raised.push((client.number, client.terms.product, TicketCause::Routine));
            }
            if client.down_minutes >= 30 && !client.complained.0 {
                client.complained.0 = true;
                if ground.rng.below(2) == 0 {
                    raised.push((client.number, client.terms.product, TicketCause::Down));
                }
            }
            if client.slow_hours >= 3 && !client.complained.1 {
                client.complained.1 = true;
                if ground.rng.below(100) < 30 {
                    raised.push((client.number, client.terms.product, TicketCause::Slow));
                }
            }
        }
        for (client, product, cause) in raised {
            let busy = match cause {
                TicketCause::Routine => {
                    self.tickets.iter().filter(|t| t.client == client).count() >= OPEN_PER_CLIENT
                }
                _ => self.has_ticket_of(registry, client, cause),
            };
            if !busy && let Some(kind) = self.pick_kind(ground, product, cause) {
                self.open_ticket(ground, client, &kind, None);
            }
        }
    }

    pub(super) fn complaints_reset(&mut self) {
        for client in self.clients.values_mut() {
            client.complained = (false, false);
        }
    }

    /// A client who has outgrown their plan asks to move up.
    pub(super) fn ask_for_upgrade(&mut self, ground: &mut Ground<'_>, number: u32) {
        let Some(plan) = self.better_plan(number) else {
            return;
        };
        let Some(product) = self.client(number).map(|c| c.terms.product) else {
            return;
        };
        if self.has_ticket_of(ground.registry, number, TicketCause::Upgrade) {
            return;
        }
        if let Some(kind) = self.pick_kind(ground, product, TicketCause::Upgrade) {
            self.open_ticket(ground, number, &kind, Some(plan));
        }
    }

    /// A minute at the support desk. Automated tickets look after themselves.
    pub(super) fn work_support(&mut self, ground: &mut Ground<'_>, minute: u32) {
        let mut done = Vec::new();
        for ticket in &mut self.tickets {
            if self.automated.contains(&ticket.kind) {
                ticket.left = ticket.left.saturating_sub(1);
                if ticket.left == 0 {
                    done.push(ticket.number);
                }
            }
        }
        let hour = minute / 60;
        if (SUPPORT_HOURS.0..SUPPORT_HOURS.1).contains(&hour) {
            let (automated, priorities) = (&self.automated, &self.priorities);
            let next = self
                .tickets
                .iter_mut()
                .filter(|t| !t.hands_on && !automated.contains(&t.kind))
                .min_by_key(|t| {
                    let priority = priorities.get(&t.kind).copied().unwrap_or_default();
                    (priority, t.due, t.number)
                });
            if let Some(ticket) = next {
                ticket.left = ticket.left.saturating_sub(1);
                if ticket.left == 0 {
                    done.push(ticket.number);
                }
            }
        }
        for number in done {
            self.resolve(ground, number);
        }
    }

    /// Closes a ticket that has been seen to.
    pub(crate) fn resolve(&mut self, ground: &mut Ground<'_>, number: u32) {
        let Some(at) = self.tickets.iter().position(|t| t.number == number) else {
            return;
        };
        let ticket = self.tickets.remove(at);
        if !ticket.late
            && let Some(client) = self.clients.get_mut(&ticket.client)
        {
            client.please(5);
        }
        if let Some(plan) = ticket.upgrade {
            self.move_to(ground, ticket.client, plan);
        }
    }

    pub(super) fn close_tickets(&mut self, plant: &mut Plant, client: u32) {
        for ticket in self.tickets.iter().filter(|t| t.client == client) {
            if ticket.hands_on {
                plant.drop_ticket_work(ticket.number);
            }
        }
        self.tickets.retain(|t| t.client != client);
    }

    /// Hands tickets whose machine has gone back to the desk.
    pub(crate) fn check_tickets(&mut self, plant: &Plant) {
        for ticket in &mut self.tickets {
            let waiting = plant.jobs().flat_map(|w| &w.tasks).any(|(task, _)| {
                matches!(task, crate::plant::Task::Ticket { number, .. } if *number == ticket.number)
            });
            ticket.hands_on &= waiting;
        }
        self.members.retain(|&g, _| {
            plant
                .item(g)
                .is_some_and(|i| matches!(i.kind, Kind::Server { .. }))
        });
    }

    /// Late tickets sour a client, and the first time costs some good name.
    pub(super) fn age_tickets(&mut self, ground: &mut Ground<'_>) {
        let mut fresh = 0;
        for ticket in &mut self.tickets {
            if ground.now <= ticket.due {
                continue;
            }
            let penalty = ground
                .registry
                .ticket
                .get(&ticket.kind)
                .map_or(0, |k| k.spec.late_penalty);
            if let Some(client) = self.clients.get_mut(&ticket.client) {
                client.upset(penalty.into());
            }
            fresh += i64::from(!ticket.late);
            ticket.late = true;
        }
        self.credit(-500 * fresh);
    }
}
