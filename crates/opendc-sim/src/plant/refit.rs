//! Changing what is in a modular switch or router that is in place, and which
//! operating system a device runs.
//!
//! Line cards, power supplies and fan trays change while the device runs, and
//! only the ports of a changed card drop. So do supervisors and fabric modules
//! with a spare in place. Changing the only one for another takes the device
//! down until it has restarted.

use opendc_data::{Date, Id, Registry};
use serde::{Deserialize, Serialize};

use super::netgear::{card_ports, needs_restart};
use super::{
    End, Kind, NetBuild, NetDesign, Place, Plant, Stock, Task, beyond, device_ports, net_report,
    os_runs_on, restart_minutes,
};
use crate::campus::Campus;
use crate::server::Shop;
use crate::{CommandError as E, Money};

/// How long the cables on a card that is changed are out of use.
pub const CARD_SWAP_MINUTES: u8 = 10;

/// A change of modules that is yet to be made.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Refit {
    pub build: NetBuild,
    /// Whether the modules it adds are in hand, or still on a truck.
    pub has_parts: bool,
}

/// Where a cable's ends are after a change, and whether either is on a card
/// that was changed. None if it has to come out.
type Rejoined = Option<(End, End, bool)>;

fn spare(part: Id) -> Stock {
    Stock { part, length_m: 0 }
}

impl Plant {
    /// The change of modules that waits for a device.
    pub fn refit_of(&self, gear: u32) -> Option<&Refit> {
        self.refits.get(&gear)
    }

    /// The build of a modular device.
    pub fn build_of(&self, gear: u32) -> Option<&NetBuild> {
        match &self.item(gear)?.kind {
            Kind::Chassis(build) => Some(build),
            _ => None,
        }
    }

    /// The modules that a waiting change is to add.
    pub(super) fn refit_adds(&self, gear: u32) -> Vec<Stock> {
        let (Some(refit), Some(now)) = (self.refits.get(&gear), self.build_of(gear)) else {
            return Vec::new();
        };
        beyond(&refit.build, now).into_iter().map(spare).collect()
    }

    /// Has the technician change the modules of a device that is in place.
    /// Modules that are not spare are ordered, and what they cost is returned.
    pub(crate) fn start_refit(
        &mut self,
        registry: &Registry,
        campus: &Campus,
        shop: &mut Shop,
        when: (Date, u64),
        gear: u32,
        build: &NetBuild,
    ) -> Result<Money, E> {
        let item = self.item(gear).ok_or(E::NoSuchGear)?;
        let (os, mounted) = (item.net_os.clone(), item.place != Place::Store);
        let now = self.build_of(gear).ok_or(E::NotModular)?;
        if !mounted {
            return Err(E::NotMounted);
        }
        if self.refits.contains_key(&gear) {
            return Err(E::RefitWaiting);
        }
        if now == build {
            return Err(E::NothingToDo);
        }
        let design = NetDesign {
            build: build.clone(),
            os,
        };
        let sound = build.chassis == now.chassis
            && build.is_tidy()
            && net_report(registry, &design).complete();
        if !sound {
            return Err(E::BadDesign);
        }
        let refit = Refit {
            build: build.clone(),
            has_parts: beyond(build, now).is_empty(),
        };
        self.refits.insert(gear, refit);
        let cost = self.order_missing(registry, campus, shop, when)?;
        self.add_work(registry, vec![Task::Refit(gear)]);
        self.claim();
        Ok(cost)
    }

    /// Calls off a change of modules. Parts set aside for it are spare again.
    pub(crate) fn cancel_refit(&mut self, gear: u32) -> Result<(), E> {
        if !self.refits.contains_key(&gear) {
            return Err(E::NothingToDo);
        }
        self.drop_refit(gear);
        self.claim();
        Ok(())
    }

    pub(super) fn drop_refit(&mut self, gear: u32) {
        let adds = self.refit_adds(gear);
        if self.refits.remove(&gear).is_some_and(|r| r.has_parts) {
            for stock in adds {
                self.put_spare(stock);
            }
        }
        self.drop_task(Task::Refit(gear));
    }

    /// Where a port of a device goes when its cards change: the same port of
    /// the same slot. `None` if there is nothing there that would take its
    /// plug. With it, whether the card under it is another one.
    fn port_after(
        registry: &Registry,
        from: &NetBuild,
        to: &NetBuild,
        port: u16,
    ) -> Option<(u16, bool)> {
        let kind = |build: &NetBuild| Kind::Chassis(Box::new(build.clone()));
        let (old_ports, new_ports) = (
            device_ports(registry, &kind(from)),
            device_ports(registry, &kind(to)),
        );
        for slot in 0..from.cards.len() {
            let (first, count) = card_ports(registry, from, slot);
            if port < first || port >= first + count {
                continue;
            }
            let (new_first, new_count) = card_ports(registry, to, slot);
            let within = port - first;
            if within >= new_count {
                return None;
            }
            let after = new_first + within;
            let same_shape =
                old_ports.get(usize::from(port))?.port == new_ports.get(usize::from(after))?.port;
            let changed = from.card(slot) != to.card(slot);
            return (!changed || same_shape).then_some((after, changed));
        }
        None
    }

    /// Makes a change of modules that the technician has finished. Cables stay
    /// in ports that still take them. The rest, and cords to supplies that are
    /// gone, come out.
    pub(super) fn refitted(&mut self, registry: &Registry, gear: u32) {
        let Some(refit) = self.refits.remove(&gear) else {
            return;
        };
        let Some(from) = self.build_of(gear).cloned() else {
            return;
        };
        let to = refit.build;
        let inlet_of =
            |build: &NetBuild| super::assembled(registry, build).map(|s| (s.inlet, s.inlets));
        let (old_inlet, new_inlet) = (inlet_of(&from), inlet_of(&to));
        let other_plug = old_inlet.map(|i| i.0) != new_inlet.map(|i| i.0);
        let supplies = new_inlet.map_or(0, |i| i.1);
        // A cable's end after the change, and whether it is on a changed card.
        let after = |end: End| -> Option<(End, bool)> {
            match end {
                End::Net { gear: g, port } if g == gear => {
                    Self::port_after(registry, &from, &to, port)
                        .map(|(port, changed)| (End::Net { gear: g, port }, changed))
                }
                End::Inlet { gear: g, inlet } if g == gear => {
                    (!other_plug && inlet < supplies).then_some((end, false))
                }
                other => Some((other, false)),
            }
        };
        let moved: Vec<(u32, Rejoined)> = self
            .links
            .iter()
            .filter(|(_, l)| l.a.gear() == Some(gear) || l.b.gear() == Some(gear))
            .map(|(&id, l)| {
                let ends = after(l.a)
                    .zip(after(l.b))
                    .map(|(a, b)| (a.0, b.0, a.1 || b.1));
                (id, ends)
            })
            .collect();
        for (id, ends) in moved {
            match ends {
                None => self.unplug(id),
                Some((a, b, changed)) => {
                    if let Some(link) = self.links.get_mut(&id) {
                        (link.a, link.b) = (a, b);
                        if changed {
                            link.pause = CARD_SWAP_MINUTES;
                        }
                    }
                }
            }
        }
        let waiting: Vec<(u32, Option<(End, End)>)> = self
            .staged
            .iter()
            .filter(|(_, s)| [s.link.a, s.link.b].iter().any(|e| e.gear() == Some(gear)))
            .map(|(&id, s)| {
                let ends = after(s.link.a).zip(after(s.link.b));
                (id, ends.map(|(a, b)| (a.0, b.0)))
            })
            .collect();
        for (id, ends) in waiting {
            match ends {
                None => self.call_off(id),
                Some((a, b)) => {
                    if let Some(staged) = self.staged.get_mut(&id) {
                        (staged.link.a, staged.link.b) = (a, b);
                    }
                }
            }
        }
        for part in beyond(&from, &to) {
            self.put_spare(spare(part));
        }
        let restarting = needs_restart(&from, &to);
        if let Some(item) = self.gear.get_mut(&gear) {
            if restarting {
                item.restart = restart_minutes(registry, item.net_os.as_ref());
            }
            item.kind = Kind::Chassis(Box::new(to));
        }
        self.prune_staged();
        self.claim();
    }

    /// Changes the operating system a router or modular device runs. It
    /// restarts at once if it is in place.
    pub(crate) fn set_net_os(
        &mut self,
        registry: &Registry,
        gear: u32,
        os: Option<&Id>,
    ) -> Result<(), E> {
        let item = self.item(gear).ok_or(E::NoSuchGear)?;
        if super::platform_of(registry, &item.kind).is_none() {
            return Err(E::NoOsChoice);
        }
        if item.net_os.as_ref() == os {
            return Err(E::NothingToDo);
        }
        // A change of modules was checked against the system it had.
        if self.refits.contains_key(&gear) {
            return Err(E::RefitWaiting);
        }
        if os.is_some_and(|os| !os_runs_on(registry, os, &item.kind)) {
            return Err(E::OsDoesNotRun);
        }
        let minutes = restart_minutes(registry, os);
        if let Some(item) = self.gear.get_mut(&gear) {
            item.net_os = os.cloned();
            if item.installed {
                item.restart = minutes;
            }
        }
        Ok(())
    }

    /// What the licences of the operating systems in use cost a month, in
    /// hundredths. Equipment in the store runs nothing.
    pub fn net_licence_cents(&self, registry: &Registry) -> i64 {
        self.gear
            .values()
            .filter(|g| g.place != Place::Store)
            .filter_map(|g| registry.net_os.get(g.net_os.as_ref()?))
            .fold(0, |sum, os| sum.saturating_add(os.spec.fee_cents))
    }
}
