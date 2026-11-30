//! What can go wrong inside a server besides its drives: it can hang, and its
//! power supplies and fans can die. A management controller that can be
//! reached over the network restarts a hung server, reads its sensors and
//! gives notice of what is about to fail.

use opendc_data::Id;
use opendc_data::Registry;
use opendc_data::defs::{Management, SlotKind};
use serde::{Deserialize, Serialize};

use super::{End, Kind, Plant, Task, device_ports};
use crate::campus::Campus;

/// How much warmer than its intake a server with a dead fan runs, in
/// thousandths of a degree.
pub(super) const DEAD_FAN_HEAT: i32 = 12_000;
/// What a fan out of the technician's box costs, in whole units of money.
pub const FAN_PRICE: i64 = 35;

/// A part of a server that can be changed for another.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Component {
    /// A power supply, by the power socket it feeds.
    Psu(u8),
    /// A case fan.
    Fan,
}

/// A part on its way out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failing {
    pub part: Component,
    pub days_left: u8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Health {
    /// It has stopped answering and waits to be restarted by hand.
    pub hung: bool,
    /// Its management controller can be reached. Looked at every few
    /// minutes.
    pub managed: bool,
    /// Dead power supplies, a bit for each power socket.
    pub dead_psus: u8,
    /// Those of them that nobody has noticed yet.
    pub unseen_psus: u8,
    pub dead_fan: bool,
    pub unseen_fan: bool,
    /// A part that its management controller says will not last.
    pub failing: Option<Failing>,
}

impl Health {
    pub fn psu_dead(&self, socket: u8) -> bool {
        socket < 8 && self.dead_psus & (1 << socket) != 0
    }

    pub fn dead(&self, part: Component) -> bool {
        match part {
            Component::Psu(socket) => self.psu_dead(socket),
            Component::Fan => self.dead_fan,
        }
    }

    /// Whether the company knows a part to be dead.
    pub fn known_dead(&self, part: Component) -> bool {
        match part {
            Component::Psu(socket) => {
                self.psu_dead(socket) && self.unseen_psus & (1 << socket) == 0
            }
            Component::Fan => self.dead_fan && !self.unseen_fan,
        }
    }

    /// The parts the company knows to need changing: dead, or about to be.
    pub fn wanting(&self) -> impl Iterator<Item = Component> {
        let health = *self;
        (0..8)
            .map(Component::Psu)
            .chain([Component::Fan])
            .filter(move |&part| {
                health.known_dead(part) || health.failing.is_some_and(|f| f.part == part)
            })
    }

    pub(crate) fn kill(&mut self, part: Component, seen: bool) {
        match part {
            Component::Psu(socket) if socket < 8 => {
                self.dead_psus |= 1 << socket;
                if !seen {
                    self.unseen_psus |= 1 << socket;
                }
            }
            Component::Psu(_) => {}
            Component::Fan => (self.dead_fan, self.unseen_fan) = (true, !seen),
        }
        if self.failing.is_some_and(|f| f.part == part) {
            self.failing = None;
        }
    }

    pub(crate) fn mend(&mut self, part: Component) {
        match part {
            Component::Psu(socket) if socket < 8 => {
                self.dead_psus &= !(1 << socket);
                self.unseen_psus &= !(1 << socket);
            }
            Component::Psu(_) => {}
            Component::Fan => (self.dead_fan, self.unseen_fan) = (false, false),
        }
        if self.failing.is_some_and(|f| f.part == part) {
            self.failing = None;
        }
    }
}

/// The power supplies of a server, in the order of the sockets they feed.
pub fn psus_of(registry: &Registry, kind: &Kind) -> Vec<Id> {
    match kind {
        Kind::Server { design, .. } => design
            .parts()
            .iter()
            .filter(|fit| fit.slot.kind == SlotKind::Psu && registry.psu.contains_key(&fit.part))
            .map(|fit| fit.part.clone())
            .collect(),
        _ => Vec::new(),
    }
}

/// How a server's management controller is reached, if it has one.
pub fn management_of(registry: &Registry, kind: &Kind) -> Option<Management> {
    match kind {
        Kind::Server { design, .. } => {
            registry
                .motherboard
                .get(&design.board)?
                .spec
                .item
                .management
        }
        _ => None,
    }
}

/// The network port that leads to a server's management controller. A port of
/// its own comes after all the others, and a shared one is the second on the
/// board.
pub fn management_port(registry: &Registry, kind: &Kind) -> Option<u16> {
    match management_of(registry, kind)? {
        Management::Dedicated => {
            let ports = device_ports(registry, kind).len();
            u16::try_from(ports.checked_sub(1)?).ok()
        }
        Management::Shared => (device_ports(registry, kind).len() > 1).then_some(1),
    }
}

impl Plant {
    /// Whether an end is a port that only leads to a management controller,
    /// and so carries no other traffic.
    pub fn management_only(&self, registry: &Registry, end: End) -> bool {
        let End::Net { gear, port } = end else {
            return false;
        };
        self.item(gear).is_some_and(|g| {
            device_ports(registry, &g.kind)
                .get(usize::from(port))
                .is_some_and(|p| p.management)
        })
    }

    /// Whether a part of a server can be changed while the server runs.
    pub fn changes_live(&self, registry: &Registry, gear: u32, part: Option<Component>) -> bool {
        let Some(item) = self.item(gear) else {
            return false;
        };
        let Kind::Server { design, .. } = &item.kind else {
            return true;
        };
        let Some(chassis) = registry.chassis.get(&design.chassis).map(|c| &c.spec.item) else {
            return false;
        };
        match part {
            // A drive.
            None => chassis.hot_swap_drives,
            // With one supply there is nothing to carry the server.
            Some(Component::Psu(_)) => {
                chassis.hot_swap_psus && psus_of(registry, &item.kind).len() > 1
            }
            Some(Component::Fan) => chassis.hot_swap_fans,
        }
    }

    /// The server that is switched off while the technician works inside it.
    pub fn down_for_work(&self, registry: &Registry, campus: &Campus) -> Option<u32> {
        let (gear, part) = match self.current_task(campus)? {
            Task::Swap { gear, .. } => (gear, None),
            Task::Repair { gear, part } => (gear, Some(part)),
            _ => return None,
        };
        (!self.changes_live(registry, gear, part)).then_some(gear)
    }

    /// For tests: hangs a server, or breaks one of its parts, which is known
    /// of at once.
    #[doc(hidden)]
    pub fn break_part(&mut self, gear: u32, part: Option<Component>) {
        if let Some(health) = self.health_mut(gear) {
            match part {
                None => health.hung = true,
                Some(part) => health.kill(part, true),
            }
        }
    }

    pub(crate) fn health_mut(&mut self, gear: u32) -> Option<&mut Health> {
        self.gear.get_mut(&gear).map(|g| &mut g.health)
    }

    /// Notes whose management controllers can be reached. A hung server among
    /// them is restarted there and then, and these are returned.
    pub(crate) fn note_managed(&mut self, managed: &std::collections::BTreeSet<u32>) -> Vec<u32> {
        let mut restarted = Vec::new();
        for (&id, gear) in &mut self.gear {
            gear.health.managed = managed.contains(&id);
            if gear.health.managed && gear.health.hung {
                gear.health.hung = false;
                restarted.push(id);
            }
        }
        for &id in &restarted {
            self.drop_task(Task::Restart(id));
        }
        restarted
    }
}
