//! Moving equipment that is already in place, with the cables that can follow
//! it.

use opendc_data::{Date, Registry};

use super::edit::{LinkSpec, Placement};
use super::{End, Energy, Kind, Link, Place, Plant, Task, Trip};
use crate::campus::Campus;
use crate::server::Shop;
use crate::{CommandError as E, Money};

/// What a move does to the cables of what is moved.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MoveReport {
    /// Cables the technician runs again.
    pub rerun: u32,
    /// Cables that cannot follow. They come out and become spares.
    pub dropped: u32,
}

/// Whether a move only turns a rack where it stands.
fn only_turns(from: Place, to: Place) -> bool {
    matches!(
        (from, to),
        (Place::Floor { tile: a, .. }, Place::Floor { tile: b, .. }) if a == b
    )
}

/// Whether any of some cables is plugged in at a place.
fn has_end(links: &[(u32, Link)], end: End) -> bool {
    links.iter().any(|(_, l)| l.a == end || l.b == end)
}

impl Plant {
    /// Whether something in place could be moved somewhere else.
    pub fn check_move(
        &self,
        registry: &Registry,
        campus: &Campus,
        placement: Placement,
    ) -> Result<(), E> {
        let gear = self.item(placement.gear).ok_or(E::NoSuchGear)?;
        if gear.place == Place::Store || placement.place == Place::Store {
            return Err(E::NotMounted);
        }
        if matches!(gear.kind, Kind::Client(_)) {
            return Err(E::ClientEquipment);
        }
        if gear.place == placement.place {
            return Err(E::NothingToDo);
        }
        self.check_spot(registry, campus, placement)
    }

    /// Moves equipment. A rack takes what is mounted in it along. The
    /// technician puts it up again, then runs each cable that leaves it, with
    /// the same kind of cable at whatever length the new place needs. A rack
    /// that only turns round where it stands is turned at once.
    pub(crate) fn relocate(
        &mut self,
        registry: &Registry,
        campus: &Campus,
        shop: &mut Shop,
        when: (Date, u64),
        placement: Placement,
    ) -> Result<(Money, MoveReport), E> {
        self.check_move(registry, campus, placement)?;
        let Placement { gear: id, place } = placement;
        let from = self.item(id).ok_or(E::NoSuchGear)?.place;
        if only_turns(from, place) {
            if let Some(gear) = self.gear.get_mut(&id) {
                gear.place = place;
            }
            return Ok((Money::ZERO, MoveReport::default()));
        }

        let mut moved: Vec<u32> = self.mounted(id).map(|(number, _)| number).collect();
        moved.push(id);
        let goes = |gear: Option<u32>| gear.is_some_and(|g| moved.contains(&g));
        // Cables from one thing in a moved rack to another stay as they are.
        let stays = |link: &Link| {
            link.mount.is_none() && goes(link.a.gear()) && goes(link.b.gear()) && moved.len() > 1
        };
        let leaving: Vec<(u32, Link)> = self
            .links()
            .filter(|(_, l)| (goes(l.a.gear()) || goes(l.b.gear())) && !stays(l))
            .map(|(number, l)| (number, l.clone()))
            .collect();
        // All come out before any goes back, so that they do not stand in
        // each other's way.
        for &(number, _) in &leaving {
            self.unplug(number);
        }
        // Changes that were waiting were measured for where things stood. One
        // that wants a port of a cable that is being run again gives it up.
        let called_off = self.call_off_where(|end| goes(end.gear()) || has_end(&leaving, end));
        self.prune_staged();
        self.drop_task(Task::Install(id));
        if let Some(gear) = self.gear.get_mut(&id) {
            gear.place = place;
            gear.installed = false;
            gear.main = Trip::default();
            gear.energy = Energy::default();
        }

        let (cost, mut report) = self.rerun(
            registry,
            campus,
            shop,
            when,
            vec![Task::Install(id)],
            leaving,
        )?;
        report.dropped += called_off;
        Ok((cost, report))
    }

    /// Runs the cables to a connection again after it has moved, as when
    /// equipment moves.
    pub(crate) fn follow_hookup(
        &mut self,
        registry: &Registry,
        campus: &Campus,
        shop: &mut Shop,
        when: (Date, u64),
        hookup: u32,
    ) -> Result<(Money, MoveReport), E> {
        let there = |end: End| matches!(end, End::Uplink { hookup: h, .. } | End::Utility { hookup: h } if h == hookup);
        let leaving: Vec<(u32, Link)> = self
            .links()
            .filter(|(_, l)| there(l.a) || there(l.b))
            .map(|(number, l)| (number, l.clone()))
            .collect();
        for &(number, _) in &leaving {
            self.unplug(number);
        }
        let called_off = self.call_off_where(|end| there(end) || has_end(&leaving, end));
        self.prune_staged();
        if leaving.is_empty() && called_off == 0 {
            return Ok((Money::ZERO, MoveReport::default()));
        }
        let (cost, mut report) = self.rerun(registry, campus, shop, when, Vec::new(), leaving)?;
        report.dropped += called_off;
        Ok((cost, report))
    }

    /// Plans again the cables that were taken out for a move, each as it was
    /// at whatever length is needed now, as one job after `tasks`.
    fn rerun(
        &mut self,
        registry: &Registry,
        campus: &Campus,
        shop: &mut Shop,
        when: (Date, u64),
        mut tasks: Vec<Task>,
        leaving: Vec<(u32, Link)>,
    ) -> Result<(Money, MoveReport), E> {
        let mut report = MoveReport::default();
        for (number, old) in leaving {
            let spec = LinkSpec {
                a: old.a,
                b: old.b,
                cable: old.cable,
                modules: old.modules,
                breaker: old.breaker,
                via: Vec::new(),
            };
            let Ok(mut link) = self.draft(registry, campus, &spec) else {
                report.dropped += 1;
                continue;
            };
            link.on = old.on;
            link.trip = old.trip;
            self.links.insert(number, link);
            tasks.push(Task::Cable(number));
            report.rerun += 1;
        }
        // Cables of the same length are the ones that just came out.
        self.claim();
        let cost = self.order_missing(registry, campus, shop, when)?;
        if !tasks.is_empty() {
            self.add_work(registry, tasks);
        }
        self.claim();
        Ok((cost, report))
    }
}
