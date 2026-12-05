//! Support tickets: what clients ask for, who sees to it and how quickly.

use opendc_data::defs::{ProductKind, Role, StaffJob, TicketCause};
use opendc_data::{Id, Registry};
use serde::{Deserialize, Serialize};

use super::clients::UNPATCHED_MINUTES;
use super::staff::{PIN_WAIT_MINUTES, Seat};
use super::{Business, ClientState, Ground};
use crate::plant::{Kind, Plant, Trade};
use crate::{CommandError as E, Money};
use crate::{Complexity, Levels, Skill};

/// How many managed clients a desk of the usual speed can look after.
pub const CARED_PER_DESK: u32 = 15;
/// The hours the support desk is staffed.
pub const SUPPORT_HOURS: (u32, u32) = (8, 22);
/// How long automation takes over a ticket.
const AUTOMATED_MINUTES: u16 = 5;
/// Satisfaction, of 1000, gained by a client answered right by hand, and
/// lost by one given a wrong answer.
const THANKS: i64 = 10;
const MISSTEP: i64 = 20;
/// Satisfaction, of 1000, added to the usual thanks for a ticket answered on
/// time, for each level of support the person at the desk has above the first.
const DESK_LEVEL_THANKS: i64 = 2;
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
    /// The wrong answers already given, a bit for each.
    pub tried: u8,
}

/// A ticket as someone answering it by hand sees it.
#[derive(Clone, Copy, Debug)]
pub struct Case<'a> {
    pub says: &'a str,
    pub answers: [&'a str; 3],
    right: u8,
}

impl Ticket {
    /// How this ticket reads, if its kind can be answered by hand. Which
    /// reading, and where the right answer stands, go by its number.
    pub fn case<'a>(&self, registry: &'a Registry) -> Option<Case<'a>> {
        let spec = &registry.ticket.get(&self.kind)?.spec;
        let count = u32::try_from(spec.cases.len()).ok()?;
        if spec.hands_on || count == 0 {
            return None;
        }
        // Scrambled, so that neighboring numbers do not give a pattern away.
        let mixed = self.number.wrapping_mul(0x9e37_79b1) >> 8;
        let case = &spec.cases[(mixed % count) as usize];
        let right = (mixed / count) % 3;
        let mut wrong = [&case.wrong[0], &case.wrong[1]];
        if (mixed / count / 3) % 2 == 1 {
            wrong.swap(0, 1);
        }
        let mut wrong = wrong.into_iter();
        let answers = std::array::from_fn(|i| {
            if i == right as usize {
                case.right.as_str()
            } else {
                wrong.next().map_or("", String::as_str)
            }
        });
        Some(Case {
            says: &case.says,
            answers,
            right: right as u8,
        })
    }
}

/// What a console job takes through a management controller, in percent of
/// what it takes at the machine.
const CONSOLE_PERCENT: u16 = 60;

/// The minutes of work that a desk at `speed` percent gets through in the
/// minute `now`.
fn share(now: u64, speed: u16) -> u16 {
    let speed = u64::from(speed);
    ((now + 1) * speed / 100 - now * speed / 100) as u16
}

impl Business {
    /// Open tickets, oldest first.
    pub fn tickets(&self) -> &[Ticket] {
        &self.tickets
    }

    pub fn priority(&self, kind: &Id) -> Priority {
        self.priorities.get(kind).copied().unwrap_or_default()
    }

    /// Whether the tools for a kind of ticket have been bought.
    pub fn bought_automation(&self, kind: &Id) -> bool {
        self.automated.contains(kind)
    }

    pub(crate) fn has_automation(&self) -> bool {
        !self.automated.is_empty()
    }

    /// Whether tickets of a kind see to themselves: with bought tools, or as
    /// one of the chores that a technician level gets for nothing.
    pub fn is_automated(&self, registry: &Registry, kind: &Id) -> bool {
        self.bought_automation(kind)
            || self.level_of(Skill::Chores) == Complexity::Technician
                && registry
                    .ticket
                    .get(kind)
                    .is_some_and(|k| k.spec.automate_fee.is_some())
    }

    /// Hands open tickets over to the tools, or back to the desk.
    fn retool(&mut self, registry: &Registry, plant: &mut Plant) {
        let automated: Vec<bool> = self
            .tickets
            .iter()
            .map(|t| self.is_automated(registry, &t.kind))
            .collect();
        for (ticket, automated) in self.tickets.iter_mut().zip(automated) {
            if automated {
                ticket.left = ticket.left.min(AUTOMATED_MINUTES);
                if ticket.hands_on {
                    plant.drop_ticket_work(ticket.number);
                    ticket.hands_on = false;
                }
            }
        }
    }

    pub(crate) fn change_levels(&mut self, ground: &mut Ground<'_>, to: Levels) {
        let were: Vec<bool> = self
            .tickets
            .iter()
            .map(|t| self.is_automated(ground.registry, &t.kind))
            .collect();
        self.levels = to;
        self.complexity = to.overall().unwrap_or(self.complexity);
        for (ticket, was) in self.tickets.iter_mut().zip(were) {
            if was && let Some(kind) = ground.registry.ticket.get(&ticket.kind) {
                ticket.left = kind.spec.minutes;
            }
        }
        self.retool(ground.registry, ground.plant);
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
        match self.level_of(Skill::Chores) {
            Complexity::Expert if on => return Err(E::ExpertByHand),
            // It is already seen to for nothing.
            Complexity::Technician if on => return Err(E::NothingToDo),
            _ => {}
        }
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
        let automated = self.is_automated(ground.registry, kind);
        let machine = self.clients.get(&client).and_then(|c| {
            c.host
                .or_else(|| ground.plant.client_gear(c.number).map(|(id, _)| id).next())
        });
        // On a whole server of the client's own, what needs its console is
        // quick from the desk through a management controller, and a walk to
        // the machine without.
        let console = spec.console
            && !automated
            && self
                .clients
                .get(&client)
                .is_some_and(|c| c.terms.product == ProductKind::Dedicated);
        let reached = console
            && machine
                .and_then(|g| ground.plant.item(g))
                .is_some_and(|g| g.health.managed);
        let at_the_machine = if console { !reached } else { spec.hands_on };
        let hands_on = at_the_machine && !automated && machine.is_some();
        let minutes = if automated {
            AUTOMATED_MINUTES
        } else if reached {
            (spec.minutes * CONSOLE_PERCENT / 100).max(1)
        } else {
            spec.minutes
        };
        if hands_on && let Some(gear) = machine {
            ground.plant.add_ticket_work(number, gear, minutes);
        }
        // Some add-ons promise a quicker answer.
        let due_percent = self.clients.get(&client).map_or(100, |c| {
            c.addons
                .iter()
                .filter_map(|a| ground.registry.addon.get(a))
                .map(|a| u64::from(a.spec.due_percent))
                .min()
                .unwrap_or(100)
        });
        // Maintenance is planned work, and its time is its own.
        let care = spec.cause == TicketCause::Care;
        let wait = u64::from(spec.due_hours) * 60 * if care { 100 } else { due_percent } / 100;
        self.tickets.push(Ticket {
            number,
            client,
            kind: kind.clone(),
            opened: ground.now,
            due: ground.now + wait,
            left: minutes,
            hands_on,
            late: false,
            upgrade,
            tried: 0,
        });
    }

    /// Picks a kind of ticket for a client by the kinds' weights. `role` is
    /// that of the pools their service runs on.
    fn pick_kind(
        &self,
        ground: &mut Ground<'_>,
        (product, role): (ProductKind, Option<Role>),
        cause: TicketCause,
    ) -> Option<Id> {
        let kinds: Vec<(&Id, u32)> = ground
            .registry
            .ticket
            .iter()
            .filter(|(_, t)| t.spec.cause == cause && t.spec.products.contains(&product))
            .filter(|(_, t)| {
                t.spec.roles.is_empty() || role.is_some_and(|r| t.spec.roles.contains(&r))
            })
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

    /// What a client bought, and for a service the role of pools it runs on.
    fn sold_as(&self, registry: &Registry, client: u32) -> Option<(ProductKind, Option<Role>)> {
        let terms = &self.client(client)?.terms;
        Some((terms.product, self.role_for(registry, terms)))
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

    /// The managed clients in service, and how many the day's desks can look
    /// after.
    pub fn care_load(&self, registry: &Registry) -> (u32, u32) {
        let cared = self
            .clients
            .values()
            .filter(|c| c.state == ClientState::Active)
            .filter(|c| super::clients::care_days(registry, c).is_some())
            .count();
        let hired: u32 = self
            .desks(registry, StaffJob::Support)
            .into_iter()
            .map(u32::from)
            .sum();
        // Whoever answers by hand, the company's own desk counts.
        let room = (100 + hired) * CARED_PER_DESK / 100;
        (cared as u32, room)
    }

    /// A round of maintenance falls due. One that finds the last still
    /// overdue finds the system down as well.
    pub(super) fn care_for(&mut self, ground: &mut Ground<'_>, number: u32) {
        if self.has_ticket_of(ground.registry, number, TicketCause::Care) {
            let overdue = self.tickets.iter().any(|t| t.client == number && t.late);
            if overdue && let Some(client) = self.clients.get_mut(&number) {
                client.unpatched = UNPATCHED_MINUTES;
            }
            return;
        }
        let Some(sold) = self.sold_as(ground.registry, number) else {
            return;
        };
        if let Some(kind) = self.pick_kind(ground, sold, TicketCause::Care) {
            self.open_ticket(ground, number, &kind, None);
        }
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
                raised.push((client.number, TicketCause::Routine));
            }
            if client.down_minutes >= 30 && client.excused == 0 && !client.complained.0 {
                client.complained.0 = true;
                if ground.rng.below(2) == 0 {
                    raised.push((client.number, TicketCause::Down));
                }
            }
            if client.slow_hours >= 3 && !client.complained.1 {
                client.complained.1 = true;
                if ground.rng.below(100) < 30 {
                    raised.push((client.number, TicketCause::Slow));
                }
            }
        }
        for (client, cause) in raised {
            let busy = match cause {
                TicketCause::Routine => {
                    self.tickets.iter().filter(|t| t.client == client).count() >= OPEN_PER_CLIENT
                }
                _ => self.has_ticket_of(registry, client, cause),
            };
            if !busy
                && let Some(sold) = self.sold_as(ground.registry, client)
                && let Some(kind) = self.pick_kind(ground, sold, cause)
            {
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
        let Some(sold) = self.sold_as(ground.registry, number) else {
            return;
        };
        if self.has_ticket_of(ground.registry, number, TicketCause::Upgrade) {
            return;
        }
        if let Some(kind) = self.pick_kind(ground, sold, TicketCause::Upgrade) {
            self.open_ticket(ground, number, &kind, Some(plan));
        }
    }

    /// A minute at the support desk. Automated tickets look after themselves.
    pub(super) fn work_support(&mut self, ground: &mut Ground<'_>, minute: u32) {
        let mut done = Vec::new();
        let tooled: Vec<u32> = self
            .tickets
            .iter()
            .filter(|t| self.is_automated(ground.registry, &t.kind))
            .map(|t| t.number)
            .collect();
        for ticket in &mut self.tickets {
            if tooled.contains(&ticket.number) {
                ticket.left = ticket.left.saturating_sub(1);
                if ticket.left == 0 {
                    done.push(ticket.number);
                }
            }
        }
        // The desk that comes with the company keeps the day's hours. People
        // hired for the desk add to it, or watch through the night.
        let hour = minute / 60;
        let registry = ground.registry;
        let seats = if (SUPPORT_HOURS.0..SUPPORT_HOURS.1).contains(&hour) {
            let mut seats = Vec::new();
            if !self.desk_by_hand {
                seats.push(Seat {
                    number: None,
                    speed: 100,
                });
            }
            seats.extend(self.seats(registry, StaffJob::Support));
            seats
        } else {
            self.seats(registry, StaffJob::NightSupport)
        };
        // Who each kind of ticket is pinned to, by employee number.
        let pinned: Vec<(Id, Vec<u32>)> = self
            .pins
            .iter()
            .map(|(kind, &to)| (kind.clone(), self.assigned(registry, to)))
            .collect();
        let mut taken = Vec::new();
        let mut worked = Vec::new();
        let mut finished = Vec::new();
        for seat in seats {
            let priorities = &self.priorities;
            let now = ground.now;
            // A pinned ticket is for its people first, and for anyone once it
            // has waited long enough.
            let mine = |t: &Ticket| match pinned.iter().find(|(k, _)| *k == t.kind) {
                None => Some(false),
                Some((_, people)) if seat.number.is_some_and(|n| people.contains(&n)) => {
                    Some(true)
                }
                Some(_) if now >= t.opened + PIN_WAIT_MINUTES => Some(false),
                Some(_) => None,
            };
            let next = self
                .tickets
                .iter_mut()
                .filter(|t| !t.hands_on && !tooled.contains(&t.number))
                .filter(|t| !taken.contains(&t.number))
                .filter_map(|t| mine(t).map(|m| (m, t)))
                .min_by_key(|(mine, t)| {
                    let priority = priorities.get(&t.kind).copied().unwrap_or_default();
                    (!mine, priority, t.due, t.number)
                });
            let Some((_, ticket)) = next else {
                continue;
            };
            taken.push(ticket.number);
            ticket.left = ticket.left.saturating_sub(share(ground.now, seat.speed));
            worked.extend(seat.number);
            if ticket.left == 0 {
                finished.push((ticket.number, seat.number));
            }
        }
        for number in worked {
            self.desk_worked(registry, ground.date, number);
        }
        for number in done {
            self.resolve(ground, number);
        }
        for (number, by) in finished {
            // Someone good at the desk leaves the client happier.
            let level = by
                .and_then(|n| self.staff.iter().find(|e| e.number == n))
                .map_or(1, |e| e.level(registry, Trade::Support));
            let on_time = self
                .tickets
                .iter()
                .find(|t| t.number == number)
                .filter(|t| !t.late)
                .map(|t| t.client);
            if let Some(client) = on_time.and_then(|c| self.clients.get_mut(&c)) {
                client.please(DESK_LEVEL_THANKS * i64::from(level.saturating_sub(1)));
            }
            self.resolve(ground, number);
        }
    }

    pub fn desk_by_hand(&self) -> bool {
        self.desk_by_hand
    }

    pub(crate) fn set_desk_by_hand(&mut self, on: bool) -> Result<(), E> {
        if self.desk_by_hand == on {
            return Err(E::NothingToDo);
        }
        self.desk_by_hand = on;
        Ok(())
    }

    /// Answers a ticket by hand. The right answer closes it at once and goes
    /// down well; a wrong one costs patience and makes more work.
    pub(crate) fn answer_ticket(
        &mut self,
        ground: &mut Ground<'_>,
        number: u32,
        choice: u8,
    ) -> Result<(), E> {
        let tooled = self
            .tickets
            .iter()
            .find(|t| t.number == number)
            .is_some_and(|t| self.is_automated(ground.registry, &t.kind));
        let ticket = self
            .tickets
            .iter_mut()
            .find(|t| t.number == number)
            .ok_or(E::NothingToDo)?;
        let case = ticket
            .case(ground.registry)
            .filter(|_| !ticket.hands_on && !tooled)
            .ok_or(E::NotForTheDesk)?;
        if choice > 2 || ticket.tried & (1 << choice) != 0 {
            return Err(E::NothingToDo);
        }
        let client = ticket.client;
        if choice == case.right {
            if let Some(client) = self.clients.get_mut(&client) {
                client.please(THANKS);
            }
            self.resolve(ground, number);
        } else {
            ticket.tried |= 1 << choice;
            let minutes = ground.registry.ticket.get(&ticket.kind);
            let more = minutes.map_or(0, |k| k.spec.minutes / 2);
            ticket.left = ticket.left.saturating_add(more);
            if let Some(client) = self.clients.get_mut(&client) {
                client.upset(MISSTEP);
            }
        }
        Ok(())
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
            let kind = ground.registry.ticket.get(&ticket.kind);
            let penalty = kind.map_or(0, |k| k.spec.late_penalty);
            if let Some(client) = self.clients.get_mut(&ticket.client) {
                let percent = client
                    .addons
                    .iter()
                    .filter_map(|a| ground.registry.addon.get(a))
                    .map(|a| i64::from(a.spec.penalty_percent))
                    .max()
                    .unwrap_or(100);
                client.upset(i64::from(penalty) * percent / 100);
                // Left unpatched, their system gives out.
                if !ticket.late && kind.is_some_and(|k| k.spec.cause == TicketCause::Care) {
                    client.unpatched = UNPATCHED_MINUTES;
                }
            }
            fresh += i64::from(!ticket.late);
            ticket.late = true;
        }
        self.credit(-500 * fresh);
    }
}
