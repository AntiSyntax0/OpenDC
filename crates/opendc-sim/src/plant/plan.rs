//! Doing the same thing for a whole rack, to spare the player the busywork.
//! These only work out what to ask for. Nothing changes until the player's
//! command does it.

use opendc_data::Registry;
use opendc_data::defs::Medium;

use super::{
    End, Kind, LinkSpec, Place, Placement, Plant, device_inlets, device_outlets, device_ports,
};
use crate::campus::Campus;

impl Plant {
    /// Adds a cable to a trial copy of the plant if it can be run there.
    fn try_link(&mut self, registry: &Registry, campus: &Campus, spec: &LinkSpec) -> bool {
        match self.draft(registry, campus, spec) {
            Ok(link) => {
                let id = self.next_number();
                self.links.insert(id, link);
                true
            }
            Err(_) => false,
        }
    }

    /// Power cords for every free socket in a rack that a free outlet there
    /// can take. A device's sockets are spread over the strips.
    pub fn plan_rack_power(
        &self,
        registry: &Registry,
        campus: &Campus,
        rack: u32,
    ) -> Vec<LinkSpec> {
        let mut trial = self.clone();
        let mut specs = Vec::new();
        let strips: Vec<(u32, usize)> = self
            .mounted(rack)
            .filter_map(|(id, g)| match &g.kind {
                Kind::Pdu(part) => Some((id, device_outlets(registry, self.region(), part).len())),
                _ => None,
            })
            .collect();
        for (gear, item) in self.mounted(rack) {
            for (inlet, socket) in device_inlets(registry, &item.kind).iter().enumerate() {
                let end = End::Inlet {
                    gear,
                    inlet: inlet as u8,
                };
                if !trial.port_free(end) {
                    continue;
                }
                let cord = registry.cable.iter().find(|(_, c)| {
                    c.spec.item.medium == Medium::Cord && c.spec.item.inlet == Some(socket.inlet)
                });
                let Some((cord, _)) = cord else { continue };
                // The first socket starts at the first strip, the second at
                // the next, so that one strip failing leaves a supply fed.
                let order = (0..strips.len()).map(|i| strips[(i + inlet) % strips.len()]);
                let found = order
                    .flat_map(|(pdu, outlets)| (0..outlets).map(move |o| (pdu, o as u16)))
                    .find_map(|(pdu, outlet)| {
                        let spec = LinkSpec::new(End::Outlet { pdu, outlet }, end, cord.clone());
                        trial.try_link(registry, campus, &spec).then_some(spec)
                    });
                specs.extend(found);
            }
        }
        specs
    }

    /// The same cable as `like`, for every other server in the rack of its
    /// server end: from the same port, to the next free ports of the same
    /// equipment at the other end. `like` itself is not among them.
    pub fn plan_repeat(
        &self,
        registry: &Registry,
        campus: &Campus,
        like: &LinkSpec,
    ) -> Vec<LinkSpec> {
        let server = |end: End| match end {
            End::Net { gear, port } => {
                matches!(self.item(gear).map(|g| &g.kind), Some(Kind::Server { .. }))
                    .then_some((gear, port))
            }
            _ => None,
        };
        let (first, port, other, flipped) = match (server(like.a), server(like.b)) {
            (Some((g, p)), None) => (g, p, like.b, false),
            (None, Some((g, p))) => (g, p, like.a, true),
            _ => return Vec::new(),
        };
        let (Some(rack), Some(target)) = (self.rack_of(first), other.gear()) else {
            return Vec::new();
        };
        let Some(switch) = self.item(target) else {
            return Vec::new();
        };
        let ports = device_ports(registry, &switch.kind).len() as u16;
        let mut trial = self.clone();
        trial.try_link(registry, campus, like);
        let mut servers: Vec<(u8, u32)> = self
            .mounted(rack)
            .filter(|&(id, g)| id != first && matches!(g.kind, Kind::Server { .. }))
            .filter_map(|(id, g)| match g.place {
                Place::Rack { unit, .. } => Some((unit, id)),
                _ => None,
            })
            .collect();
        servers.sort_unstable();
        let mut specs = Vec::new();
        for (_, gear) in servers {
            let found = (0..ports).find_map(|to| {
                let near = End::Net { gear, port };
                let far = End::Net {
                    gear: target,
                    port: to,
                };
                let mut spec = like.clone();
                (spec.a, spec.b) = if flipped { (far, near) } else { (near, far) };
                trial.try_link(registry, campus, &spec).then_some(spec)
            });
            specs.extend(found);
        }
        specs
    }

    /// Places in a rack, from the bottom up, for as much of `gear` from the
    /// store as fits.
    pub fn plan_mount(
        &self,
        registry: &Registry,
        campus: &Campus,
        rack: u32,
        gear: &[u32],
        reserved: &[(u8, u8)],
    ) -> Vec<Placement> {
        let mut trial = self.clone();
        let mut placements = Vec::new();
        for &id in gear {
            // Clients' gear goes into the space kept for it by itself.
            if matches!(self.item(id).map(|g| &g.kind), Some(Kind::Client(_))) {
                continue;
            }
            let sides = (0..4).map(|slot| Place::Side { rack, slot });
            let units = (1..=u8::MAX)
                .take(48)
                .map(|unit| Place::Rack { rack, unit });
            let height = self
                .item(id)
                .map_or(1, |g| u16::from(self.height_of(registry, g)));
            // Units kept for somebody else, as (lowest unit, how many).
            let clear = |place: &Place| match *place {
                Place::Rack { unit, .. } => reserved.iter().all(|&(low, count)| {
                    let (unit, low) = (u16::from(unit), u16::from(low));
                    unit + height <= low || low + u16::from(count) <= unit
                }),
                _ => true,
            };
            let found = units.chain(sides).filter(clear).find_map(|place| {
                let placement = Placement { gear: id, place };
                trial
                    .check_place(registry, campus, placement)
                    .is_ok()
                    .then_some(placement)
            });
            if let Some(placement) = found {
                if let Some(gear) = trial.gear.get_mut(&id) {
                    gear.place = placement.place;
                }
                trial.fit_shelf(registry, id);
                placements.push(placement);
            }
        }
        placements
    }
}
