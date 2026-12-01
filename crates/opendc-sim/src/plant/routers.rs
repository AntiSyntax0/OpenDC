//! Which equipment is a router, what must have one in front of it to get
//! online, and how much each switch and router can carry.

use opendc_data::Registry;
use opendc_data::defs::Switch;

use super::{Kind, Plant};

impl Plant {
    /// The figures of a piece of network equipment.
    pub fn switch_spec<'a>(&self, registry: &'a Registry, id: u32) -> Option<&'a Switch> {
        match &self.item(id)?.kind {
            Kind::Switch(part) => registry.switch.get(part).map(|e| &e.spec.item),
            _ => None,
        }
    }

    pub fn is_router(&self, registry: &Registry, id: u32) -> bool {
        self.switch_spec(registry, id)
            .is_some_and(|s| s.routing.is_some())
    }

    /// Whether new equipment needs a router in this game at all.
    pub fn router_rule(&self) -> bool {
        !self.no_router_rule
    }

    /// Whether a server or switch gets online only through a router.
    pub fn needs_router(&self, id: u32) -> bool {
        self.router_rule() && self.item(id).is_some_and(|g| !g.exempt)
    }

    /// Whether any equipment is still excused from the newer rules.
    pub fn has_exempt(&self) -> bool {
        self.router_rule() && self.gear.values().any(|g| g.exempt && g.kind.is_device())
    }

    /// Whether equipment must stay off the lines themselves, and hang off a
    /// router.
    pub(crate) fn behind_a_router(&self, registry: &Registry, id: u32) -> bool {
        self.needs_router(id) && !self.is_router(registry, id)
    }

    pub(crate) fn exempt_all(&mut self, exempt: bool) {
        for gear in self.gear.values_mut() {
            gear.exempt = exempt;
        }
    }

    /// The most a switch or router carries, in Mb/s counted both ways, and in
    /// thousands of packets a second. Equipment bought before routers were
    /// needed has no limit.
    pub fn capacity_limit(&self, registry: &Registry, id: u32) -> Option<(u64, u64)> {
        if self.item(id)?.exempt {
            return None;
        }
        let spec = self.switch_spec(registry, id)?;
        Some((
            u64::from(spec.switching_gbps()) * 1000,
            spec.forwarding_kpps(),
        ))
    }
}
