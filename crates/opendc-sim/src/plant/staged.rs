//! Changing cables with as little time out as can be. A new cable that is to
//! take another's place waits beside the plant: the old one stays in and at
//! work until the technician has the new one in hand and everything it leads
//! to is ready, and then one comes out as the other goes in.

use std::collections::BTreeSet;

use opendc_data::defs::TrayCarries;
use opendc_data::{Date, Registry};
use serde::{Deserialize, Serialize};

use super::{End, Kind, Link, LinkSpec, MAX_LINKS, MAX_RUN, Plant, Task, Wait};
use crate::campus::{Campus, TraySlot};
use crate::server::Shop;
use crate::{CommandError as E, Money};

/// One cable to run as part of a change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CableChange {
    pub link: LinkSpec,
    /// The cable whose place it takes.
    pub replaces: Option<u32>,
}

/// A cable that waits to go in as others come out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Staged {
    pub link: Link,
    /// The cable whose place it takes. Once that is gone, for whatever
    /// reason, what it served is without until this is in.
    pub replaces: Option<u32>,
}

/// Whether two cables want the same port.
fn clash(a: &Link, b: &Link) -> bool {
    [a.a, a.b].iter().any(|&end| end == b.a || end == b.b)
}

impl Plant {
    /// The new cables that wait to take another's place.
    pub fn staged(&self) -> impl Iterator<Item = (u32, &Staged)> {
        self.staged.iter().map(|(&id, s)| (id, s))
    }

    /// The waiting cable that a port is kept for.
    pub fn staged_at(&self, end: End) -> Option<(u32, &Staged)> {
        self.staged()
            .find(|(_, s)| s.link.a == end || s.link.b == end)
    }

    /// Whether nothing is plugged into a port, nor going to be.
    pub fn port_free(&self, end: End) -> bool {
        self.link_at(end).is_none() && self.staged_at(end).is_none()
    }

    /// Whether a new cable is waiting to take a cable's place.
    pub fn being_replaced_by(&self, cable: u32) -> Option<u32> {
        self.staged()
            .find(|(_, s)| s.replaces == Some(cable))
            .map(|(id, _)| id)
    }

    /// Every cable as things will be once the waiting ones are in.
    pub(super) fn cables_to_be(&self) -> impl Iterator<Item = &Link> {
        let going: BTreeSet<u32> = self.staged.values().filter_map(|s| s.replaces).collect();
        self.links
            .iter()
            .filter(move |(id, _)| !going.contains(id))
            .map(|(_, link)| link)
            .chain(self.staged.values().map(|s| &s.link))
    }

    /// Changes cables as one job, all of it or none. Cables that nothing
    /// stands in the way of are run as usual. Where one takes another's
    /// place, or wants a port that another will leave, it is staged.
    pub(crate) fn recable(
        &mut self,
        registry: &Registry,
        campus: &Campus,
        shop: &mut Shop,
        when: (Date, u64),
        changes: &[CableChange],
    ) -> Result<Money, E> {
        if changes.is_empty() {
            return Err(E::NothingToDo);
        }
        let total = self.links.len() + self.staged.len() + changes.len();
        if changes.len() > MAX_RUN || total > MAX_LINKS {
            return Err(E::TooMuchAtOnce);
        }
        // What is asked for has to fit together as it will be at the end.
        let mut after = self.clone();
        let mut going = BTreeSet::new();
        for old in changes.iter().filter_map(|c| c.replaces) {
            let link = self.links.get(&old).ok_or(E::UnknownLink)?;
            if !going.insert(old) || self.being_replaced_by(old).is_some() {
                return Err(E::UpkeepWaiting);
            }
            // Circuits and feeders are not changed this way.
            if link.breaker.is_some() || matches!(link.b, End::PowerIn { .. }) {
                return Err(E::PortsDoNotMatch);
            }
            after.links.remove(&old);
        }
        let mut drafts = Vec::new();
        for change in changes {
            let link = after.draft(registry, campus, &change.link)?;
            let circuit = link.breaker.is_some() || matches!(link.b, End::PowerIn { .. });
            if circuit && change.replaces.is_some() {
                return Err(E::PortsDoNotMatch);
            }
            let id = after.next_number();
            after.links.insert(id, link.clone());
            drafts.push(link);
        }
        // A cable that is not in yet has nothing to keep going.
        let idle: Vec<u32> = going
            .iter()
            .copied()
            .filter(|id| self.links.get(id).is_some_and(|l| !l.installed))
            .collect();
        for &old in &idle {
            self.unplug(old);
        }
        let mut tasks = Vec::new();
        for (change, link) in changes.iter().zip(drafts) {
            let replaces = change.replaces.filter(|old| !idle.contains(old));
            // Ports held by cables that this change takes out.
            let held = going
                .iter()
                .filter_map(|id| self.links.get(id))
                .any(|old| clash(old, &link));
            let id = self.next_number();
            if replaces.is_some() || held {
                self.staged.insert(id, Staged { link, replaces });
                tasks.push(Task::Recable(id));
            } else {
                self.links.insert(id, link);
                tasks.push(Task::Cable(id));
            }
        }
        let cost = self.order_missing(registry, campus, shop, when)?;
        self.add_work(registry, tasks);
        self.claim();
        Ok(cost)
    }

    /// Calls off a waiting cable. Its parts become spares, and what is plugged
    /// in stays.
    pub(super) fn call_off(&mut self, id: u32) {
        if let Some(staged) = self.staged.remove(&id) {
            if staged.link.has_parts {
                for stock in super::link_goods(&staged.link) {
                    *self.spares.entry(stock).or_default() += 1;
                }
            }
            self.drop_task(Task::Recable(id));
        }
    }

    /// Calls off every waiting cable that could no longer go in: one that
    /// wants a port whose cable nothing is going to take out.
    pub(super) fn prune_staged(&mut self) {
        loop {
            let going: BTreeSet<u32> = self.staged.values().filter_map(|s| s.replaces).collect();
            let stuck = self.staged().find(|(_, s)| {
                self.links
                    .iter()
                    .any(|(id, old)| !going.contains(id) && clash(old, &s.link))
            });
            let Some((id, _)) = stuck else {
                return;
            };
            self.call_off(id);
        }
    }

    /// Calls off the waiting cables that lead to something that is being
    /// taken out or moved. Returns how many there were.
    pub(super) fn call_off_where(&mut self, gone: impl Fn(End) -> bool) -> u32 {
        let found: Vec<u32> = self
            .staged()
            .filter(|(_, s)| gone(s.link.a) || gone(s.link.b))
            .map(|(id, _)| id)
            .collect();
        for &id in &found {
            self.call_off(id);
        }
        found.len() as u32
    }

    /// What the thing at a port has: a strip, its circuit; a switch, its
    /// power and a cable onward to a switch or a provider, other than to
    /// `besides`. `None` for anything else.
    fn standing(&self, end: End, besides: Option<u32>) -> Option<(bool, bool)> {
        let mut inside = self.links.values().filter(|l| l.installed);
        match end {
            End::Outlet { pdu, .. } => Some((inside.any(|l| l.b == End::Input { pdu }), true)),
            End::Net { gear, .. } if self.is_switch(gear) => {
                let (mut powered, mut onward) = (false, false);
                for link in inside {
                    powered |= matches!(link.b, End::Inlet { gear: g, .. } if g == gear);
                    for (near, far) in [(link.a, link.b), (link.b, link.a)] {
                        if matches!(near, End::Net { gear: g, .. } if g == gear) {
                            onward |= match far {
                                End::Uplink { .. } => true,
                                _ => far
                                    .gear()
                                    .is_some_and(|g| Some(g) != besides && self.is_switch(g)),
                            };
                        }
                    }
                }
                Some((powered, onward))
            }
            _ => None,
        }
    }

    fn is_switch(&self, gear: u32) -> bool {
        matches!(self.item(gear).map(|g| &g.kind), Some(Kind::Switch(_)))
    }

    /// Whether changing over now would move something to a strip or switch
    /// that is not up to what the old cable's was: one with no circuit, no
    /// power or no way onward yet.
    fn leads_to_unready(&self, staged: &Staged) -> bool {
        let Some(old) = staged.replaces.and_then(|id| self.links.get(&id)) else {
            return false;
        };
        if !old.installed {
            return false;
        }
        let new = &staged.link;
        [(old.a, old.b, new.a, new.b), (old.b, old.a, new.b, new.a)]
            .into_iter()
            .any(|(was, was_other, will, will_other)| {
                let had = self.standing(was, was_other.gear());
                let has = self.standing(will, will_other.gear());
                had.zip(has)
                    .is_some_and(|(had, has)| (had.0 && !has.0) || (had.1 && !has.1))
            })
    }

    /// What a waiting cable itself is short of, leaving aside the ports it
    /// wants.
    fn staged_wait(&self, campus: &Campus, id: u32) -> Option<Wait> {
        let staged = self.staged.get(&id)?;
        if let Some(wait) = self.cable_wait(campus, &staged.link) {
            return Some(wait);
        }
        self.leads_to_unready(staged).then_some(Wait::Equipment)
    }

    /// The cables that would have to come out early for a waiting one to go
    /// in: those on its ports other than the one it replaces.
    fn in_the_way(&self, staged: &Staged) -> impl Iterator<Item = u32> {
        self.links
            .iter()
            .filter(move |(id, old)| staged.replaces != Some(**id) && clash(old, &staged.link))
            .map(|(&id, _)| id)
    }

    /// Why a waiting cable cannot go in yet.
    pub(super) fn recable_wait(&self, campus: &Campus, id: u32) -> Option<Wait> {
        if let Some(wait) = self.staged_wait(campus, id) {
            return Some(wait);
        }
        // A cable is only pulled early if the one to take over from it can
        // follow, which may in turn pull another early, and so on.
        let mut seen = BTreeSet::from([id]);
        let mut next = vec![id];
        while let Some(at) = next.pop() {
            let Some(staged) = self.staged.get(&at) else {
                continue;
            };
            for old in self.in_the_way(staged) {
                let Some(follower) = self.being_replaced_by(old) else {
                    return Some(Wait::Equipment);
                };
                if seen.insert(follower) {
                    if let Some(wait) = self.staged_wait(campus, follower) {
                        return Some(wait);
                    }
                    next.push(follower);
                }
            }
        }
        None
    }

    /// How soon a waiting cable that can go in should: first those whose old
    /// cable is out already, then those that pull no other early, then those
    /// that pull only supplies with another to carry on, and last the rest.
    /// Lower comes first.
    pub(super) fn recable_urgency(&self, id: u32) -> u8 {
        let Some(staged) = self.staged.get(&id) else {
            return 4;
        };
        if staged
            .replaces
            .is_some_and(|old| !self.links.contains_key(&old))
        {
            return 0;
        }
        let mut early = self.in_the_way(staged).peekable();
        if early.peek().is_none() {
            1
        } else if early.all(|old| self.has_another_supply(old)) {
            2
        } else {
            3
        }
    }

    /// Whether a cable is a power cord whose machine has another at work.
    fn has_another_supply(&self, cord: u32) -> bool {
        let Some(End::Inlet { gear, .. }) = self.links.get(&cord).map(|l| l.b) else {
            return false;
        };
        self.links.iter().any(|(&id, l)| {
            id != cord && l.works() && matches!(l.b, End::Inlet { gear: g, .. } if g == gear)
        })
    }

    /// Whether making a change now would take out a cable of a machine while
    /// another of its cables is still out from a change just made. A moment's
    /// wait lets one supply or link come back before the other goes.
    pub(super) fn still_settling(&self, task: Task) -> bool {
        let (new, old) = match task {
            Task::Recable(id) => {
                let Some(staged) = self.staged.get(&id) else {
                    return false;
                };
                (&staged.link, staged.replaces)
            }
            Task::Replace(id) => {
                let Some(link) = self.links.get(&id) else {
                    return false;
                };
                (link, Some(id))
            }
            _ => return false,
        };
        let old = old.and_then(|id| self.links.get(&id));
        // What a cable carries: a machine's power or its network, or, as
        // `None`, the network between switches and out to providers.
        let carries = |l: &Link| -> BTreeSet<Option<(u32, bool)>> {
            let mut found: BTreeSet<_> = [l.a, l.b]
                .into_iter()
                .filter_map(|end| match end {
                    End::Inlet { gear, .. } => Some(Some((gear, true))),
                    End::Net { gear, .. } if !self.is_switch(gear) => Some(Some((gear, false))),
                    _ => None,
                })
                .collect();
            if found.is_empty() && matches!(l.a, End::Net { .. } | End::Uplink { .. }) {
                found.insert(None);
            }
            found
        };
        let touched: BTreeSet<_> = [Some(new), old]
            .into_iter()
            .flatten()
            .flat_map(carries)
            .collect();
        self.links
            .values()
            .filter(|l| l.pause > 0)
            .any(|l| !carries(l).is_disjoint(&touched))
    }

    /// The technician has made a change: whatever is on the new cable's ports
    /// comes out, with the cable it replaces, and it goes in.
    pub(super) fn recabled(&mut self, id: u32) {
        let Some(staged) = self.staged.remove(&id) else {
            return;
        };
        let mut out: Vec<u32> = self.in_the_way(&staged).collect();
        out.extend(staged.replaces.filter(|old| self.links.contains_key(old)));
        let working = out
            .iter()
            .any(|old| self.links.get(old).is_some_and(Link::works));
        for old in out {
            self.unplug(old);
        }
        let mut link = staged.link;
        link.installed = true;
        // Changing over interrupts what was at work for a moment.
        if working {
            link.pause = super::SWAP_PAUSE_MINUTES;
        }
        self.links.insert(id, link);
        self.claim();
    }

    /// Whether every tray along a cable's way is built.
    pub(super) fn trays_built(campus: &Campus, link: &Link) -> bool {
        let carries = if link.breaker.is_some() {
            TrayCarries::Power
        } else {
            TrayCarries::Data
        };
        link.route.iter().all(|&tile| {
            link.mount.is_some_and(|mount| {
                let slot = TraySlot {
                    tile,
                    mount,
                    carries,
                };
                campus.tray(slot).is_some_and(|t| t.todo == 0)
            })
        })
    }
}
