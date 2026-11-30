//! The trucks calling at the site.
//!
//! Every crew and every delivery comes by truck. A truck drives up, joins the
//! line for the front spot, and puts its people and cargo down there. It then
//! pulls forward to a parking space to make room for the next one. Nobody gets
//! out before the front spot, so a busy street delays the work itself.
//!
//! Only places in the line and parking space numbers are kept. Where those are
//! on the road is up to the game.

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

use super::{CREW_ARRIVAL_MINUTES, CREW_DRIVE_MINUTES, CREW_LEAVING_MINUTES};

/// Time at the front spot, in which people get out and walk off.
pub const FRONT_MINUTES: u16 = CREW_ARRIVAL_MINUTES - CREW_DRIVE_MINUTES;
/// Time to walk back to the truck before it drives off.
pub const BOARDING_MINUTES: u16 = CREW_LEAVING_MINUTES - CREW_DRIVE_MINUTES;

/// Whom a truck belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Caller {
    Builders,
    /// The provider installing a connection, by its number.
    Provider(u32),
    /// An order, by its number.
    Delivery(u32),
    /// Who mounts equipment and runs cables.
    Technician,
    /// A buyer collecting what was sold, by the sale's number.
    Collection(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Truck {
    pub caller: Caller,
    /// Minutes of the drive up that are done.
    pub driven: u16,
    /// Minutes spent at the front spot.
    pub unloaded: u16,
    /// The parking space it pulled forward to, counted from the front spot.
    pub space: Option<u16>,
    /// When it last moved up a place in the line.
    pub moved_up_tick: Option<u64>,
    /// When it left the front spot for its parking space.
    pub pulled_forward_tick: Option<u64>,
    /// When its people started back to it. It drives off once they are in, and
    /// is gone [`CREW_LEAVING_MINUTES`] after this.
    pub leaving_tick: Option<u64>,
}

impl Truck {
    fn set_off(&self, now: u64) -> bool {
        self.leaving_tick
            .is_some_and(|t| now >= t + u64::from(BOARDING_MINUTES))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Street {
    trucks: Vec<Truck>,
    /// The trucks waiting for the front spot or standing in it, front first.
    line: VecDeque<Caller>,
}

impl Street {
    /// Every truck on or near the site, in the order they were called.
    pub fn trucks(&self) -> &[Truck] {
        &self.trucks
    }

    pub fn truck(&self, caller: Caller) -> Option<&Truck> {
        self.trucks.iter().find(|t| t.caller == caller)
    }

    /// A truck's place in the line. The front spot is 0.
    pub fn place_in_line(&self, caller: Caller) -> Option<usize> {
        self.line.iter().position(|&c| c == caller)
    }

    /// The number of trucks at the front spot or waiting for it.
    pub fn line_length(&self) -> usize {
        self.line.len()
    }

    /// Whether a truck has arrived and others are ahead of it.
    pub fn is_waiting(&self, caller: Caller) -> bool {
        self.place_in_line(caller).is_some_and(|place| place > 0)
    }

    /// The minutes of its arrival that a caller has behind it, out of
    /// [`CREW_ARRIVAL_MINUTES`]. A truck that is going does not count.
    pub(crate) fn progress(&self, caller: Caller) -> u16 {
        self.truck(caller)
            .filter(|t| t.leaving_tick.is_none())
            .map_or(0, |t| t.driven + t.unloaded)
    }

    /// Sends for a truck. A caller has one at a time, so while its last one is
    /// still leaving nothing happens.
    pub(crate) fn call(&mut self, caller: Caller) {
        if self.truck(caller).is_none() {
            self.trucks.push(Truck {
                caller,
                driven: 0,
                unloaded: 0,
                space: None,
                moved_up_tick: None,
                pulled_forward_tick: None,
                leaving_tick: None,
            });
        }
    }

    /// Takes away the trucks that `keep` turns down.
    pub(crate) fn retain(&mut self, now: u64, keep: impl Fn(&Truck) -> bool) {
        let gone: Vec<Caller> = self
            .trucks
            .iter()
            .filter(|t| !keep(t))
            .map(|t| t.caller)
            .collect();
        for caller in gone {
            self.leave_line(caller, now);
            self.trucks.retain(|t| t.caller != caller);
        }
    }

    pub(crate) fn remove(&mut self, caller: Caller, now: u64) {
        self.retain(now, |t| t.caller != caller);
    }

    /// Has a truck leave, its people having started back at `since`.
    pub(crate) fn leave(&mut self, caller: Caller, since: u64) {
        if let Some(truck) = self.trucks.iter_mut().find(|t| t.caller == caller) {
            truck.leaving_tick = Some(since);
        }
    }

    /// Keeps a truck that has not set off yet. Returns whether it stayed.
    pub(crate) fn recall(&mut self, caller: Caller, now: u64) -> bool {
        let found = self.trucks.iter_mut().find(|t| t.caller == caller);
        match found {
            Some(truck) if !truck.set_off(now) => {
                truck.leaving_tick = None;
                true
            }
            _ => false,
        }
    }

    fn leave_line(&mut self, caller: Caller, now: u64) {
        let Some(place) = self.place_in_line(caller) else {
            return;
        };
        self.line.remove(place);
        for &behind in self.line.iter().skip(place) {
            if let Some(truck) = self.trucks.iter_mut().find(|t| t.caller == behind) {
                truck.moved_up_tick = Some(now);
            }
        }
    }

    fn free_space(&self) -> u16 {
        let taken = |space| self.trucks.iter().any(|t| t.space == Some(space));
        (0..).find(|&space| !taken(space)).unwrap_or(0)
    }

    /// One minute in the street.
    pub(crate) fn step(&mut self, now: u64) {
        let over = u64::from(CREW_LEAVING_MINUTES);
        self.retain(now, |t| t.leaving_tick.is_none_or(|s| now < s + over));
        let driving_off: Vec<Caller> = self
            .trucks
            .iter()
            .filter(|t| t.set_off(now))
            .map(|t| t.caller)
            .collect();
        for caller in driving_off {
            self.leave_line(caller, now);
        }

        // The front spot first, so that a truck arriving now starts next
        // minute.
        if let Some(&front) = self.line.front() {
            let space = self.free_space();
            let truck = self.trucks.iter_mut().find(|t| t.caller == front);
            if let Some(truck) = truck.filter(|t| t.leaving_tick.is_none()) {
                truck.unloaded += 1;
                if truck.unloaded >= FRONT_MINUTES {
                    truck.space = Some(space);
                    truck.pulled_forward_tick = Some(now);
                    self.leave_line(front, now);
                }
            }
        }

        for truck in &mut self.trucks {
            if truck.driven < CREW_DRIVE_MINUTES && truck.leaving_tick.is_none() {
                truck.driven += 1;
                if truck.driven == CREW_DRIVE_MINUTES {
                    self.line.push_back(truck.caller);
                }
            }
        }
    }
}
