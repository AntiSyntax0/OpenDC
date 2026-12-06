//! Checks that need the whole registry: references and sensible values.

use crate::defs::{
    BoardLayout, ContractKind, CoolingRole, FormFactorUse, Media, Medium, Motherboard, NetPorts,
    PortType, ProductKind, Role, Service, Site, Sizing, UnitRole, board_size,
};
use crate::geom::{Edge, Tile};
use crate::{Id, Registry};

/// Upper bound for money amounts, in whole currency units. It keeps all
/// arithmetic far from overflow.
const MAX_MONEY: i64 = 1_000_000_000_000;
/// Upper bound for a monthly rate, in hundredths.
const MAX_RATE_CENTS: i64 = 1_000_000_000;
const MAX_LOAN_RATE_BPS: u32 = 100_000;
const MAX_SPRITE_SIDE: u32 = 256;
const SITE_SIDES: std::ops::RangeInclusive<u16> = 16..=128;
/// Longest wait for a utility installation, in days.
const MAX_INSTALL_DAYS: u16 = 3650;
/// Longest time one wall, floor tile or tray may take to build: a week.
const MAX_BUILD_MINUTES: u16 = 7 * 24 * 60;
/// Longest wait for a part: a year.
const MAX_LEAD_HOURS: u16 = 365 * 24;
const MAX_DESIGN_LINES: usize = 64;
const BOARD_SIDES: std::ops::RangeInclusive<u16> = 100..=600;
const SOCKET_SIDES: std::ops::RangeInclusive<u16> = 80..=130;
const MAX_KWH_PRICE_MILLS: u32 = 1_000_000;

/// The ends of the sprite names that make up a wall or door.
pub const WALL_SPRITES: [&str; 4] = ["_x_full", "_y_full", "_x_low", "_y_low"];
/// The ends of the sprite names that make up a cable tray.
pub const TRAY_SPRITES: [&str; 5] = ["_hub", "_arm_0", "_arm_1", "_arm_2", "_arm_3"];

/// The ends of the sprite names of a rack, one for each way it can face.
pub const RACK_SPRITES: [&str; 4] = ["_0", "_1", "_2", "_3"];
/// The ends of the sprite names of shelving.
pub const SHELF_SPRITES: [&str; 2] = ["_x", "_y"];

const MAX_RACK_UNITS: u8 = 48;
/// The most research projects there can be: a done-list is kept in a word.
pub const MAX_RESEARCH: usize = 64;
const MAX_CABLE_M: u16 = 1000;

pub(crate) struct Problem {
    /// Entry that is wrong.
    pub entry: Id,
    /// Entry it refers to, if the problem is a bad reference.
    pub missing: Option<Id>,
    pub message: String,
}

struct Checker<'a> {
    registry: &'a Registry,
    entry: &'a Id,
    problems: &'a mut Vec<Problem>,
}

impl Checker<'_> {
    fn fail(&mut self, message: String) {
        self.problems.push(Problem {
            entry: self.entry.clone(),
            missing: None,
            message,
        });
    }

    fn require(&mut self, ok: bool, message: &str) {
        if !ok {
            self.fail(message.to_owned());
        }
    }

    fn positive(&mut self, fields: &[(&str, u64)]) {
        for (name, value) in fields {
            if *value == 0 {
                self.fail(format!("'{name}' must be more than zero"));
            }
        }
    }

    /// A layout must place exactly the board's slots, on the board and clear
    /// of each other.
    fn board_layout(&mut self, board: &Motherboard, layout: &BoardLayout) {
        let [depth, width] = layout.size;
        if !BOARD_SIDES.contains(&depth) || !BOARD_SIDES.contains(&width) {
            self.fail("layout 'size' must be 100 to 600 mm each way".to_owned());
        }
        if layout.rgb().is_none() {
            self.fail("layout 'color' must be written as #rrggbb".to_owned());
        }
        if !SOCKET_SIDES.contains(&layout.socket_mm) {
            self.fail("layout 'socket_mm' must be 80 to 130".to_owned());
        }
        let dimms: usize = layout.dimms.iter().map(|b| usize::from(b.count)).sum();
        let counts = [
            ("cpus", layout.cpus.len(), usize::from(board.cpu_sockets)),
            ("dimms", dimms, usize::from(board.dimm_slots)),
            ("pcie", layout.pcie.len(), board.pcie_slots.len()),
            ("m2", layout.m2.len(), usize::from(board.m2_slots)),
        ];
        for (name, placed, wanted) in counts {
            if placed != wanted {
                self.fail(format!(
                    "layout '{name}' places {placed} but the board has {wanted} \
                     (a patch that changes the slots can unset 'layout')"
                ));
                return;
            }
        }

        // In tenths of a millimetre, so that memory slots stay whole numbers.
        let at = |[x, y]: [u16; 2]| (i32::from(x) * 10, i32::from(y) * 10);
        let side = i32::from(layout.socket_mm) * 10;
        let mut slots: Vec<(String, [i32; 4])> = Vec::new();
        for (i, &place) in layout.cpus.iter().enumerate() {
            let (x, y) = at(place);
            slots.push((format!("cpus {}", i + 1), [x, y, side, side]));
        }
        let mut number = 0;
        for bank in &layout.dimms {
            let (x, y) = at(bank.at);
            for i in 0..i32::from(bank.count) {
                number += 1;
                let (w, h) = board_size::DIMM;
                let y = y + i * board_size::DIMM_PITCH;
                slots.push((format!("memory slot {number}"), [x, y, w, h]));
            }
        }
        for (i, (&place, wired)) in layout.pcie.iter().zip(&board.pcie_slots).enumerate() {
            let (x, y) = at(place);
            let w = board_size::pcie_length(wired.lanes);
            let area = [x, y, w, board_size::PCIE_HEIGHT];
            slots.push((format!("pcie {}", i + 1), area));
        }
        for (i, &place) in layout.m2.iter().enumerate() {
            let (x, y) = at(place);
            let (w, h) = board_size::M2;
            slots.push((format!("m2 {}", i + 1), [x, y, w, h]));
        }

        let (right, bottom) = (i32::from(depth) * 10, i32::from(width) * 10);
        for (i, (name, [x, y, w, h])) in slots.iter().enumerate() {
            if x + w > right || y + h > bottom {
                self.fail(format!("layout {name} does not fit on the board"));
            }
            let clash = slots[..i].iter().find(|(_, [ox, oy, ow, oh])| {
                *x < ox + ow && *ox < x + w && *y < oy + oh && *oy < y + h
            });
            if let Some((other, _)) = clash {
                self.fail(format!("layout {name} overlaps {other}"));
            }
        }
        for detail in &layout.details {
            let [x, y, w, h] = detail.area.map(u32::from);
            if x + w > u32::from(depth) || y + h > u32::from(width) {
                self.fail("a layout detail does not fit on the board".to_owned());
            }
        }
    }

    fn reference(&mut self, target: &Id, kind: &str, exists: bool) {
        if !exists {
            self.problems.push(Problem {
                entry: self.entry.clone(),
                missing: Some(target.clone()),
                message: format!("refers to {kind} '{target}', which does not exist"),
            });
        }
    }

    fn socket(&mut self, id: &Id) {
        self.reference(id, "socket", self.registry.socket.contains_key(id));
    }

    fn memory_type(&mut self, id: &Id) {
        self.reference(
            id,
            "memory_type",
            self.registry.memory_type.contains_key(id),
        );
    }

    fn form_factor(&mut self, id: &Id, wanted: FormFactorUse) {
        match self.registry.form_factor.get(id) {
            Some(f) if f.spec.applies_to != wanted => {
                self.fail(format!(
                    "form factor '{id}' is for a different kind of part"
                ));
            }
            found => self.reference(id, "form_factor", found.is_some()),
        }
    }

    fn build_time(&mut self, minutes: u16) {
        self.require(
            minutes <= MAX_BUILD_MINUTES,
            "'build_minutes' is out of range",
        );
    }

    fn money(&mut self, amounts: &[i64]) {
        self.require(
            amounts.iter().all(|m| (0..=MAX_MONEY).contains(m)),
            "money amounts are out of range",
        );
    }

    /// Monthly rates, in hundredths.
    fn rate(&mut self, amounts: &[i64]) {
        self.require(
            amounts.iter().all(|m| (0..=MAX_RATE_CENTS).contains(m)),
            "money amounts are out of range",
        );
    }

    fn service(&mut self, product: ProductKind, service: Option<&Id>) {
        self.require(
            service.is_some() == (product == ProductKind::Service),
            "a service, and only a service, names its 'service'",
        );
        if let Some(service) = service {
            let exists = self.registry.service_type.contains_key(service);
            self.reference(service, "service_type", exists);
        }
    }

    fn sizing(&mut self, product: ProductKind, size: &Sizing) {
        let ok = match product {
            ProductKind::Dedicated | ProductKind::Vps => {
                size.cores > 0 && size.memory_gb > 0 && size.disk_gb() > 0
            }
            ProductKind::Service => size.disk_gb() > 0,
            ProductKind::Colo => size.watts > 0 && (size.units > 0) != (size.cage_racks > 0),
        };
        self.require(ok, "a size is missing what its product needs");
        self.require(
            size.cores <= 1024
                && size.memory_gb <= 1 << 16
                && size.nvme_gb <= 1 << 22
                && size.ssd_gb <= 1 << 22
                && size.hdd_gb <= 1 << 22
                && size.port_mbps <= 1_000_000
                && size.traffic_gb <= 1 << 24
                && size.units <= MAX_RACK_UNITS
                && size.cage_racks <= 16
                && size.watts <= 1_000_000
                && size.ai_score <= 1_000_000
                && (size.ai_score == 0 || product == ProductKind::Dedicated)
                && size.commit_mbps <= 1_000_000,
            "a size is out of range",
        );
        self.require(
            size.commit_mbps == 0 || (size.traffic_gb == 0 && size.commit_mbps <= size.port_mbps),
            "a committed rate needs a port at least as fast, and no traffic allowance",
        );
    }

    /// Checks the sprites whose names are `prefix` and one of `endings`.
    fn sprite_set(&mut self, prefix: &Id, endings: &[&str]) {
        for ending in endings {
            match format!("{prefix}{ending}").parse::<Id>() {
                Ok(id) => {
                    let exists = self.registry.sprite.contains_key(&id);
                    self.reference(&id, "sprite", exists);
                }
                Err(error) => self.fail(error),
            }
        }
    }

    fn wall(&mut self, id: &Id, door: bool) {
        match self.registry.wall.get(id) {
            Some(w) if w.spec.door != door => {
                let wanted = if door { "a door" } else { "a plain wall" };
                self.fail(format!("'{id}' is not {wanted}"));
            }
            found => self.reference(id, "wall", found.is_some()),
        }
    }

    fn site(&mut self, site: &Site) {
        let sides = SITE_SIDES.contains(&site.width) && SITE_SIDES.contains(&site.height);
        self.require(sides, "site sides must be 16 to 128 tiles");
        if !sides {
            return;
        }
        let (width, height) = (i32::from(site.width), i32::from(site.height));
        self.money(&[site.land_price]);
        self.require(site.tree_percent <= 100, "'tree_percent' is above 100");
        self.require(!site.roads.is_empty(), "needs a road");
        self.require(
            site.roads.iter().all(|r| r.fits(width, height)),
            "has a road outside the site",
        );
        self.require(
            site.pull_overs.iter().all(|p| p.fits(width, height)),
            "has a pull-over lane outside the site",
        );
        let on_road = |t| site.roads.iter().any(|r| r.contains(t));
        self.require(
            !site.pull_overs.iter().any(|p| p.tiles().any(on_road)),
            "has a pull-over lane on a road",
        );
        let by_road = |(x, y): Tile| {
            [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)]
                .into_iter()
                .any(on_road)
        };
        self.require(
            site.pull_overs.iter().all(|p| p.tiles().any(by_road)),
            "has a pull-over lane that is not beside a road",
        );
        let plot = site.plot;
        if !plot.fits(width, height) {
            self.fail("'plot' is outside the site".into());
            return;
        }
        self.require(
            !plot.tiles().any(|t| {
                let mut street = site.roads.iter().chain(&site.pull_overs);
                street.any(|r| r.contains(t))
            }),
            "'plot' covers a road",
        );
        let Some(building) = &site.building else {
            return;
        };
        let area = building.area;
        if !area.fits(width, height) || !area.tiles().all(|t| plot.contains(t)) {
            self.fail("the building must lie on the plot".into());
            return;
        }
        self.reference(
            &building.floor,
            "flooring",
            self.registry.flooring.contains_key(&building.floor),
        );
        self.wall(&building.wall, false);
        self.wall(&building.door, true);
        let outside: Vec<Edge> = area.perimeter().collect();
        self.require(
            building
                .rooms
                .iter()
                .all(|r| r.tiles().all(|t| area.contains(t))),
            "a room is not inside the building",
        );
        let inside: Vec<Edge> = building.rooms.iter().flat_map(|r| r.perimeter()).collect();
        self.require(
            building
                .doors
                .iter()
                .all(|d| outside.contains(d) || inside.contains(d)),
            "a door is not on the building's or a room's walls",
        );
        let mut taken = Vec::new();
        for hookup in &building.hookups {
            let edge = Edge::new(hookup.x, hookup.y, hookup.axis);
            self.require(
                outside.contains(&edge) && !building.doors.contains(&edge),
                "a hookup is not on a plain outside wall",
            );
            self.require(!taken.contains(&edge), "two hookups share a wall");
            taken.push(edge);
            self.reference(
                &hookup.plan,
                "utility_plan",
                self.registry.utility_plan.contains_key(&hookup.plan),
            );
        }
    }

    fn regions(&mut self, regions: &[Id]) {
        self.require(!regions.is_empty(), "is used in no region");
        for id in regions {
            self.reference(id, "region", self.registry.region.contains_key(id));
        }
    }

    fn ports(&mut self, ports: &NetPorts) {
        self.positive(&[
            ("port count", ports.count.into()),
            ("speed_mbps", ports.speed_mbps.into()),
        ]);
    }
}

pub(crate) fn validate(registry: &Registry) -> Vec<Problem> {
    let mut problems = Vec::new();

    macro_rules! each {
        ($table:ident, |$check:ident, $item:ident| $body:block) => {
            for (id, value) in &registry.$table {
                let mut $check = Checker {
                    registry,
                    entry: id,
                    problems: &mut problems,
                };
                let listing = &value.spec.listing;
                $check.require(
                    (0..=MAX_MONEY).contains(&listing.price),
                    "'price' is out of range",
                );
                $check.require(
                    listing.lead_hours <= MAX_LEAD_HOURS,
                    "'lead_hours' is out of range",
                );
                if let (Some(from), Some(until)) = (listing.available_from, listing.available_until)
                {
                    $check.require(from <= until, "is withdrawn before it is available");
                }
                if let Some(wanted) = &listing.research {
                    let found = registry.research.contains_key(wanted);
                    $check.reference(wanted, "research", found);
                }
                let $item = &value.spec.item;
                $body
            }
        };
    }

    each!(chassis, |check, c| {
        check.positive(&[
            ("rack_units", c.rack_units.into()),
            ("nodes", c.nodes.into()),
            ("psu_bays", c.psu_bays.into()),
        ]);
        check.require(
            !c.board_form_factors.is_empty(),
            "accepts no motherboard form factor",
        );
        for f in &c.board_form_factors {
            check.form_factor(f, FormFactorUse::Board);
        }
        check.form_factor(&c.psu_form_factor, FormFactorUse::Psu);
        check.require(
            !c.tower || (c.nodes == 1 && (2..=8).contains(&c.rack_units)),
            "a tower holds one server and takes 2 to 8 units with its shelf",
        );
    });
    each!(motherboard, |check, m| {
        check.positive(&[
            ("cpu_sockets", m.cpu_sockets.into()),
            ("dimm_slots", m.dimm_slots.into()),
            ("channels_per_cpu", m.channels_per_cpu.into()),
            ("max_dimm_gb", m.max_dimm_gb.into()),
        ]);
        check.form_factor(&m.form_factor, FormFactorUse::Board);
        check.socket(&m.socket);
        check.memory_type(&m.memory_type);
        for slot in &m.pcie_slots {
            check.positive(&[
                ("lanes", slot.lanes.into()),
                ("gen", slot.generation.into()),
            ]);
            check.require(
                (1..=m.cpu_sockets).contains(&slot.needs_cpus),
                "has a slot that needs more CPUs than the board holds",
            );
        }
        for ports in &m.onboard_nics {
            check.ports(ports);
        }
        if let Some(layout) = &m.layout {
            check.board_layout(m, layout);
        }
    });
    each!(cpu, |check, c| {
        check.positive(&[
            ("cores", c.cores.into()),
            ("tdp_w", c.tdp_w.into()),
            ("memory_channels", c.memory_channels.into()),
            ("max_sockets", c.max_sockets.into()),
        ]);
        check.require(c.threads >= c.cores, "has fewer threads than cores");
        check.require(c.boost_mhz >= c.base_mhz, "boosts below its base clock");
        check.require(c.idle_w <= c.tdp_w, "idles above its TDP");
        check.socket(&c.socket);
        check.require(!c.memory_types.is_empty(), "supports no memory type");
        for m in &c.memory_types {
            check.memory_type(m);
        }
    });
    each!(memory, |check, m| {
        check.positive(&[("capacity_gb", m.capacity_gb.into())]);
        check.memory_type(&m.memory_type);
    });
    each!(drive, |check, d| {
        use crate::defs::{DriveForm, DriveInterface};
        check.require(
            d.yearly_failure_bp <= 10_000,
            "'yearly_failure_bp' is out of range",
        );
        check.positive(&[("capacity_gb", d.capacity_gb.into())]);
        check.require(d.idle_mw <= d.active_mw, "idles above its active power");
        check.require(
            (d.form == DriveForm::M2) == (d.interface == DriveInterface::NvmeM2),
            "'m2' form and 'nvme_m2' interface go together",
        );
        check.require(
            d.interface != DriveInterface::NvmeU2 || d.form == DriveForm::Sff,
            "U.2 drives use the 'sff' form",
        );
        check.require(
            d.media == Media::Ssd || d.endurance_tbw.is_none(),
            "only solid state drives have 'endurance_tbw'",
        );
    });
    each!(controller, |check, c| {
        check.positive(&[
            ("drive_ports", c.drive_ports.into()),
            ("pcie_lanes", c.pcie_lanes.into()),
        ]);
        check.require(!c.interfaces.is_empty(), "supports no drive interface");
    });
    each!(nic, |check, n| {
        check.positive(&[("pcie_lanes", n.pcie_lanes.into())]);
        check.ports(&n.ports);
    });
    each!(accelerator, |check, a| {
        check.positive(&[
            ("slots", a.slots.into()),
            ("pcie_lanes", a.pcie_lanes.into()),
        ]);
        check.require(a.idle_w <= a.tdp_w, "idles above its TDP");
    });
    each!(psu, |check, p| {
        check.positive(&[("watts", p.watts.into())]);
        check.form_factor(&p.form_factor, FormFactorUse::Psu);
        let curve = [p.efficiency_20, p.efficiency_50, p.efficiency_100];
        check.require(
            curve.iter().all(|e| (1..=1000).contains(e)),
            "efficiency must be 1 to 1000 (tenths of a percent)",
        );
    });
    each!(cooler, |check, c| {
        check.positive(&[
            ("max_tdp_w", c.max_tdp_w.into()),
            ("height_mm", c.height_mm.into()),
        ]);
        check.require(!c.sockets.is_empty(), "fits no socket");
        for s in &c.sockets {
            check.socket(s);
        }
    });
    each!(rack, |check, r| {
        check.positive(&[
            ("units", r.units.into()),
            ("store_units", r.store_units.into()),
        ]);
        check.require(r.units <= MAX_RACK_UNITS, "'units' is above 48");
        check.require(r.side_slots <= 4, "'side_slots' is above 4");
        check.sprite_set(&r.sprite, &RACK_SPRITES);
    });
    each!(switch, |check, s| {
        check.positive(&[
            ("rack_units", s.rack_units.into()),
            ("inlets", s.inlets.into()),
        ]);
        check.require(s.inlets <= 2, "'inlets' is above 2");
        check.require(s.idle_w <= s.max_w, "idles above its most");
        check.require(!s.ports.is_empty(), "has no ports");
        let count: u32 = s.ports.iter().map(|p| u32::from(p.count)).sum();
        check.require(count <= 128, "has more than 128 ports");
        for ports in &s.ports {
            check.ports(ports);
        }
        check.require(s.capacity_gbps != Some(0), "'capacity_gbps' is zero");
        check.require(s.mpps != Some(0), "'mpps' is zero");
        check.require(s.filter_gbps != Some(0), "'filter_gbps' is zero");
    });
    for (id, value) in &registry.net_os {
        let mut check = Checker {
            registry,
            entry: id,
            problems: &mut problems,
        };
        let os = &value.spec;
        check.require(!os.runs_on.is_empty(), "runs on nothing");
        check.require(
            (0..=MAX_RATE_CENTS).contains(&os.fee_cents),
            "'fee_cents' is out of range",
        );
        check.require(os.restart_minutes > 0, "'restart_minutes' is zero");
        check.require(
            (1..=400).contains(&os.forwarding_percent),
            "'forwarding_percent' must be 1 to 400",
        );
        check.require(
            (1..=1000).contains(&os.weakness_percent),
            "'weakness_percent' must be 1 to 1000",
        );
    }

    each!(net_chassis, |check, c| {
        check.positive(&[
            ("rack_units", c.rack_units.into()),
            ("supervisor_slots", c.supervisor_slots.into()),
            ("fabric_slots", c.fabric_slots.into()),
            ("card_slots", c.card_slots.into()),
            ("supply_slots", c.supply_slots.into()),
            ("fan_slots", c.fan_slots.into()),
            ("fans_needed", c.fans_needed.into()),
        ]);
        check.require(
            c.card_slots < c.rack_units && c.rack_units <= 20,
            "needs a rack unit for each line card slot and one more, and at most 20",
        );
        check.require(
            c.supervisor_slots <= 2 && c.fabric_slots <= 8 && c.supply_slots <= 8,
            "has more than 2 supervisor, 8 fabric or 8 power supply slots",
        );
        check.require(c.fans_needed <= c.fan_slots, "needs more fans than fit");
        check.require(
            c.card_slots <= 16 && c.fan_slots <= 8,
            "has more than 16 line card or 8 fan tray slots",
        );
    });
    each!(net_module, |check, m| {
        use crate::defs::NetRole::*;
        check.require(m.idle_w <= m.max_w, "idles above its most");
        check.require(
            (m.role == LineCard) != m.ports.is_empty(),
            "a line card, and only a line card, has 'ports'",
        );
        let count: u32 = m.ports.iter().map(|p| u32::from(p.count)).sum();
        check.require(count <= 64, "has more than 64 ports");
        for ports in &m.ports {
            check.ports(ports);
        }
        check.require(
            (m.capacity_gbps > 0) == (m.role == Fabric) && m.capacity_gbps <= 1_000_000,
            "a fabric module, and only that, has 'capacity_gbps'",
        );
        check.require(
            (m.mpps > 0) == (m.role == Supervisor) && m.mpps <= 1_000_000,
            "a supervisor, and only a supervisor, has 'mpps'",
        );
        check.require(
            (m.watts > 0) == (m.role == PowerSupply),
            "a power supply, and only a power supply, has 'watts'",
        );
    });
    each!(pdu, |check, p| {
        check.positive(&[("amps", p.amps.into())]);
        check.require((1..=3).contains(&p.poles), "'poles' must be 1 to 3");
        let outlets = u16::from(p.c13_outlets) + u16::from(p.c19_outlets);
        check.require((1..=64).contains(&outlets), "needs 1 to 64 outlets");
        check.require(p.rack_units <= 4, "'rack_units' is above 4");
        check.regions(&p.regions);
    });
    each!(power_unit, |check, u| {
        use UnitRole::*;
        check.positive(&[("store_units", u.store_units.into())]);
        check.require(
            (u.kw > 0) == !matches!(u.role, BatteryCabinet | FuelTank),
            "everything but batteries and tanks, and only that, has 'kw'",
        );
        check.require(u.kw <= 100_000, "'kw' is above 100000");
        check.require(
            (u.battery_wh > 0) == matches!(u.role, Ups | BatteryCabinet),
            "a UPS or battery cabinet, and only those, has 'battery_wh'",
        );
        check.require(u.battery_wh <= 100_000_000, "'battery_wh' is too large");
        check.require(
            match u.role {
                FuelTank => u.tank_litres > 0,
                Generator => true,
                _ => u.tank_litres == 0,
            },
            "only a fuel tank or a generator holds fuel, and a tank must",
        );
        check.require(u.tank_litres <= 10_000_000, "'tank_litres' is too large");
        check.require(
            (u.full_ml_per_hour > 0) == (u.role == Generator)
                && u.idle_ml_per_hour <= u.full_ml_per_hour,
            "a generator, and only a generator, burns fuel, most at full load",
        );
        check.require(
            u.full_ml_per_hour <= 100_000_000,
            "'full_ml_per_hour' is too large",
        );
        check.regions(&u.regions);
    });
    each!(cooling_unit, |check, u| {
        use CoolingRole::*;
        check.positive(&[("store_units", u.store_units.into())]);
        check.require(
            (u.cooling_w > 0)
                == !matches!(
                    u.role,
                    ExhaustFan
                        | Pump
                        | WaterTank
                        | Evaporative
                        | Humidifier
                        | Dehumidifier
                        | Manifold
                ),
            "fans, evaporative coolers, pumps, water tanks, manifolds and what only sees to \
             humidity, and only they, have no 'cooling_w'",
        );
        check.require(
            (u.exchange_w_per_k > 0) == matches!(u.role, ExhaustFan | Evaporative),
            "fans and evaporative coolers, and only they, have 'exchange_w_per_k'",
        );
        check.require(
            match u.role {
                Pump => u.pump_w > 0,
                Chiller => true,
                _ => u.pump_w == 0,
            },
            "a pump has 'pump_w', and otherwise only a chiller may",
        );
        check.require(
            (u.connections > 0) == u.role.on_water_loop(),
            "what is on a water loop, and only that, has 'connections'",
        );
        check.require(
            (u.water_ml_per_kwh > 0) == matches!(u.role, Tower | Evaporative),
            "towers and evaporative coolers, and only they, use water",
        );
        check.require(
            (u.tank_litres > 0) == (u.role == WaterTank),
            "a water tank, and only that, has 'tank_litres'",
        );
        check.require(
            u.pump_w <= 100_000_000
                && u.water_ml_per_kwh <= 100_000
                && u.tank_litres <= 10_000_000
                && u.connections <= 32,
            "water figures are out of range",
        );
        check.require(
            (u.power_w > 0) == u.role.takes_power(),
            "everything but condensers, water tanks and rack fittings, and only that, has \
             'power_w'",
        );
        check.require(
            (u.circuits > 0) == (u.role == Condenser),
            "a condenser, and only a condenser, has 'circuits'",
        );
        check.require(
            if u.role == Rooftop {
                u.roof
            } else {
                !u.roof || matches!(u.role, Condenser | Chiller | Tower | DryCooler)
            },
            "only condensers, chillers, towers, dry coolers and rooftop units go on a roof, and \
             rooftop units must",
        );
        check.require(
            match u.role {
                Humidifier | Dehumidifier => u.humidity_points > 0,
                Crac | Crah | InRow | InRowWater => true,
                _ => u.humidity_points == 0,
            },
            "humidifiers and dehumidifiers have 'humidity_points', and otherwise only \
             computer room and in-row units may",
        );
        check.require(u.cooling_w <= 10_000_000, "'cooling_w' is too large");
        check.require(u.power_w <= 5_000_000, "'power_w' is too large");
        check.require(
            u.exchange_w_per_k <= 100_000,
            "'exchange_w_per_k' is too large",
        );
        check.regions(&u.regions);
    });
    each!(panel, |check, p| {
        check.positive(&[
            ("main_amps", p.main_amps.into()),
            ("slots", p.slots.into()),
            ("store_units", p.store_units.into()),
        ]);
        check.require(p.slots <= 84, "'slots' is above 84");
        check.regions(&p.regions);
    });
    each!(rack_shelf, |check, s| {
        check.require(
            (2..=8).contains(&s.most_units),
            "'most_units' must be 2 to 8",
        );
    });
    each!(breaker, |check, b| {
        check.positive(&[("amps", b.amps.into())]);
        check.require((1..=3).contains(&b.poles), "'poles' must be 1 to 3");
        check.regions(&b.regions);
    });
    each!(cable, |check, c| {
        check.money(&[c.price_per_m]);
        let ordered = c.lengths_m.windows(2).all(|w| w[0] < w[1]);
        check.require(
            ordered
                && (1..=32).contains(&c.lengths_m.len())
                && c.lengths_m.iter().all(|l| (1..=MAX_CABLE_M).contains(l)),
            "'lengths_m' must be 1 to 32 lengths of 1 to 1000 m, shortest first",
        );
        check.require(
            (c.medium == Medium::Copper) != c.reach.is_empty(),
            "copper, and only copper, lists its 'reach'",
        );
        check.require(
            c.reach.iter().all(|r| r.speed_mbps > 0 && r.metres > 0),
            "'reach' speeds and distances must be more than zero",
        );
        let dac = c.medium == Medium::Dac;
        check.require(
            c.port.is_some() == dac && c.speed_mbps.is_some() == dac,
            "DAC, and only DAC, has a 'port' and a 'speed_mbps'",
        );
        check.require(
            c.port != Some(PortType::Rj45) && c.speed_mbps != Some(0),
            "a DAC needs a cage and a speed",
        );
        check.require(
            c.inlet.is_some() == (c.medium == Medium::Cord),
            "cords, and only cords, have an 'inlet'",
        );
    });
    each!(transceiver, |check, t| {
        check.positive(&[
            ("speed_mbps", t.speed_mbps.into()),
            ("reach_m", t.reach_m.into()),
        ]);
        check.require(t.port != PortType::Rj45, "needs a cage, not 'rj45'");
        check.require(
            matches!(
                t.fiber,
                Medium::Multimode | Medium::Singlemode | Medium::Copper
            ),
            "'fiber' must be 'multimode', 'singlemode' or 'copper'",
        );
    });
    for (id, s) in &registry.sprite {
        let mut check = Checker {
            registry,
            entry: id,
            problems: &mut problems,
        };
        let sides = 1..=MAX_SPRITE_SIDE;
        check.require(
            sides.contains(&s.width) && sides.contains(&s.height),
            "sprite sides must be 1 to 256 pixels",
        );
        check.require(
            s.anchor
                .iter()
                .all(|a| a.unsigned_abs() <= 4 * MAX_SPRITE_SIDE),
            "'anchor' is out of range",
        );
        let image = registry.image.get(&s.image);
        check.reference(&s.image, "image", image.is_some());
        if let Some(image) = image {
            let fits = |at: u32, size: u32, limit: u32| {
                at.checked_add(size).is_some_and(|end| end <= limit)
            };
            check.require(
                fits(s.x, s.width, image.width()) && fits(s.y, s.height, image.height()),
                "reaches outside its image",
            );
        }
    }
    macro_rules! plain {
        ($table:ident, |$check:ident, $item:ident| $body:block) => {
            for (id, value) in &registry.$table {
                let mut $check = Checker {
                    registry,
                    entry: id,
                    problems: &mut problems,
                };
                let $item = &value.spec;
                $body
            }
        };
    }
    plain!(flooring, |check, f| {
        check.money(&[f.price]);
        check.build_time(f.build_minutes);
        check.reference(&f.sprite, "sprite", registry.sprite.contains_key(&f.sprite));
    });
    plain!(wall, |check, w| {
        check.money(&[w.price]);
        check.build_time(w.build_minutes);
        check.sprite_set(&w.sprite, &WALL_SPRITES);
    });
    plain!(tray, |check, t| {
        check.money(&[t.price]);
        check.build_time(t.build_minutes);
        check.positive(&[("capacity", t.capacity.into())]);
        check.sprite_set(&t.sprite, &TRAY_SPRITES);
    });
    plain!(utility_plan, |check, p| {
        check.reference(
            &p.provider,
            "provider",
            registry.provider.contains_key(&p.provider),
        );
        check.positive(&[("capacity", p.capacity.into())]);
        check.money(&[p.install_fee, p.trench_fee, p.monthly_fee]);
        check.money(&[p.express_fee.unwrap_or(0)]);
        check.require(
            p.express_fee.is_some() == p.express_days.is_some(),
            "'express_fee' and 'express_days' go together",
        );
        check.require(
            p.install_days <= MAX_INSTALL_DAYS,
            "'install_days' is out of range",
        );
        check.require(
            p.express_days.is_none_or(|days| days < p.install_days),
            "an express installation must be faster",
        );
        if let Some(handoff) = &p.handoff {
            check.require(
                p.service == Service::Internet,
                "only internet plans have a 'handoff'",
            );
            check.ports(handoff);
        }
        check.require(p.uptime_bps <= 10_000, "'uptime_bps' is above 100%");
        check.require(
            p.service == Service::Power || !p.needs_transformer,
            "only power plans need a transformer",
        );
        check.require(
            p.kwh_price_mills <= MAX_KWH_PRICE_MILLS,
            "'kwh_price_mills' is out of range",
        );
        check.require(
            p.service == Service::Power || p.kwh_price_mills == 0,
            "only power plans have an energy price",
        );
        check.require(
            p.service == Service::Water || p.m3_price_cents == 0,
            "only water plans have a price for water",
        );
        check.require(
            p.m3_price_cents <= 1_000_000,
            "'m3_price_cents' is out of range",
        );
    });
    plain!(region, |check, r| {
        check.positive(&[
            ("phase_volts", r.phase_volts.into()),
            ("line_volts", r.line_volts.into()),
            ("hertz", r.hertz.into()),
        ]);
        check.require(r.line_volts >= r.phase_volts, "'line_volts' is too low");
        check.require(
            r.climate
                .month_humidity
                .iter()
                .all(|&h| (1..=100).contains(&h)),
            "'month_humidity' must be 1 to 100",
        );
        check.require(
            (50..=150).contains(&r.continuous_percent) && (100..=150).contains(&r.hold_percent),
            "percentages are out of range",
        );
    });
    plain!(currency, |check, c| {
        check.require(
            !c.symbol.trim().is_empty() && c.symbol.chars().count() <= 6,
            "'symbol' must be 1 to 6 characters",
        );
        check.require(
            (1..=10_000_000).contains(&c.per_thousand),
            "'per_thousand' is out of range",
        );
        check.require(
            c.decimals == 0 || c.decimals == 2,
            "'decimals' must be 0 or 2",
        );
    });
    plain!(shelving, |check, s| {
        check.money(&[s.price]);
        check.build_time(s.build_minutes);
        check.require(
            s.store_units > 0 || s.seats > 0 || s.bench > 0 || s.amenity > 0 || s.comfort > 0,
            "adds no store room, seats, bench, amenity or comfort",
        );
        check.require(
            s.amenity == 0 || (s.seats == 0 && s.bench == 0),
            "is an amenity as well as a desk or a bench",
        );
        check.require(
            s.seats == 0 || s.bench == 0,
            "is a desk or a bench, not both",
        );
        check.money(&[s.monthly]);
        check.sprite_set(&s.sprite, &SHELF_SPRITES);
    });
    plain!(server_design, |check, d| {
        use crate::defs::SlotKind;
        let chassis = registry.chassis.contains_key(&d.chassis);
        check.reference(&d.chassis, "chassis", chassis);
        let board = registry.motherboard.contains_key(&d.board);
        check.reference(&d.board, "motherboard", board);
        check.require(d.parts.len() <= MAX_DESIGN_LINES, "has too many part lines");
        for line in &d.parts {
            let (id, kind) = (&line.part, line.slot);
            let (wanted, exists) = match kind {
                SlotKind::Cpu => ("cpu", registry.cpu.contains_key(id)),
                SlotKind::Cooler => ("cooler", registry.cooler.contains_key(id)),
                SlotKind::Memory => ("memory", registry.memory.contains_key(id)),
                SlotKind::Card => (
                    "card",
                    registry.nic.contains_key(id)
                        || registry.controller.contains_key(id)
                        || registry.accelerator.contains_key(id),
                ),
                SlotKind::LffBay | SlotKind::SffBay | SlotKind::U2Bay | SlotKind::M2Slot => {
                    ("drive", registry.drive.contains_key(id))
                }
                SlotKind::Psu => ("psu", registry.psu.contains_key(id)),
            };
            check.reference(id, wanted, exists);
            check.positive(&[("count", line.count.into())]);
        }
    });
    plain!(site, |check, s| {
        check.site(s);
    });
    plain!(os, |check, o| {
        check.rate(&[o.fee_cents]);
        check.require(
            o.ticket_percent <= 1000 && (50..=200).contains(&o.memory_percent),
            "'ticket_percent' or 'memory_percent' is out of range",
        );
        check.require(o.licence_min <= 128, "'licence_min' is above 128");
        check.positive(&[("install_minutes", o.install_minutes.into())]);
        check.require(
            o.install_minutes <= MAX_BUILD_MINUTES && o.memory_gb <= 1024,
            "'install_minutes' or 'memory_gb' is out of range",
        );
        if let Some(wanted) = &o.research {
            let found = registry.research.contains_key(wanted);
            check.reference(wanted, "research", found);
        }
    });
    plain!(service_type, |check, s| {
        check.rate(&[s.base_cents, s.per_100gb_cents]);
        check.require(
            s.role != Role::BareMetal && s.role != Role::Hypervisor,
            "a service cannot run on whole servers or virtual server pools",
        );
        check.require(
            s.thread_milli <= 64_000 && s.memory_mb <= 1 << 20,
            "'thread_milli' or 'memory_mb' is out of range",
        );
    });
    plain!(market, |check, m| {
        check.rate(&[
            m.base_cents,
            m.core_cents,
            m.memory_gb_cents,
            m.ssd_100gb_cents,
            m.hdd_100gb_cents,
            m.port_100mbps_cents,
            m.unit_cents,
            m.watts_100_cents,
            m.traffic_tb_cents,
            m.commit_100mbps_cents,
        ]);
        check.require(
            m.product != ProductKind::Service,
            "each service type has its own rates",
        );
        let first = registry
            .market
            .iter()
            .find(|(_, other)| other.spec.product == m.product);
        check.require(
            first.is_some_and(|(other, _)| other == check.entry),
            "another market already prices this product",
        );
    });
    plain!(addon, |check, a| {
        check.require(!a.products.is_empty(), "goes with no product");
        check.rate(&[a.market_cents, a.cost_cents]);
        check.require(
            a.backup_percent <= 1000 && a.ticket_percent <= 1000,
            "percentages are out of range",
        );
    });
    plain!(segment, |check, s| {
        check.require(
            s.price_percent <= 1000 && s.uptime_percent <= 1000 && s.speed_percent <= 1000,
            "tastes are out of range",
        );
        check.require(s.patience <= 1000, "'patience' is above 1000");
        check.require(
            s.tickets_milli <= 100_000,
            "'tickets_milli' is out of range",
        );
        check.require(
            s.cpu_percent <= 100 && s.memory_percent <= 100 && s.disk_percent <= 100,
            "use is above 100 percent",
        );
        check.require(s.late_milli <= 1000, "'late_milli' is above 1000");
        check.require(s.peak_hour < 24, "'peak_hour' must be 0 to 23");
        check.require(
            s.term_weights.iter().any(|&w| w > 0),
            "'term_weights' are all zero",
        );
        check.require(
            !s.wants.is_empty() && s.wants.len() <= 16,
            "needs 1 to 16 'wants'",
        );
        check.require(
            !s.names.is_empty()
                && s.names
                    .iter()
                    .all(|n| (1..=30).contains(&n.chars().count())),
            "needs 'names' of 1 to 30 characters",
        );
        for want in &s.wants {
            check.require(
                !want.sizes.is_empty() && want.sizes.len() <= 16,
                "each want needs 1 to 16 'sizes'",
            );
            check.require(
                want.leads_milli <= 1_000_000,
                "'leads_milli' is out of range",
            );
            check.service(want.product, want.service.as_ref());
            for size in &want.sizes {
                check.sizing(want.product, size);
            }
        }
        for wish in &s.addons {
            let exists = registry.addon.contains_key(&wish.addon);
            check.reference(&wish.addon, "addon", exists);
            check.require(wish.percent <= 100, "an add-on wish is above 100 percent");
        }
        if let Some(wanted) = &s.research {
            let found = registry.research.contains_key(wanted);
            check.reference(wanted, "research", found);
        }
        for system in &s.systems {
            let found = registry.os.contains_key(system);
            check.reference(system, "os", found);
        }
        for addon in &s.requires_addons {
            let found = registry.addon.contains_key(addon);
            check.reference(addon, "addon", found);
        }
        check.require(
            (50..=500).contains(&s.pay_percent),
            "'pay_percent' is out of range",
        );
    });
    plain!(research, |check, r| {
        check.money(&[r.cost]);
        check.positive(&[("work_days", r.work_days.into())]);
        check.require(r.work_days <= 3650, "'work_days' is more than ten years");
        check.require(
            r.benches <= 8 && r.servers <= 32,
            "asks too much of the lab",
        );
        check.require(
            registry.research.len() <= MAX_RESEARCH,
            "the content has too many research projects",
        );
        for before in &r.requires {
            let found = registry.research.contains_key(before);
            check.reference(before, "research", found);
            check.require(*before != *check.entry, "needs itself done first");
        }
        let mut seen = std::collections::BTreeSet::new();
        let mut pending: Vec<&Id> = r.requires.iter().collect();
        while let Some(next) = pending.pop() {
            if next == check.entry {
                check.fail("needs itself done first, through others".to_owned());
                break;
            }
            if seen.insert(next)
                && let Some(entry) = registry.research.get(next)
            {
                pending.extend(entry.spec.requires.iter());
            }
        }
    });
    plain!(rival, |check, r| {
        check.require(
            (20..=300).contains(&r.price_percent),
            "'price_percent' must be from 20 to 300",
        );
        check.require(r.quality <= 1000, "'quality' is above 1000");
        check.require(r.outage_milli <= 1000, "'outage_milli' is above 1000");
        check.require(!r.segments.is_empty(), "goes after no clients");
        for segment in &r.segments {
            let found = registry.segment.contains_key(segment);
            check.reference(segment, "segment", found);
        }
    });
    plain!(place, |check, p| {
        check.reference(
            &p.standard,
            "region",
            registry.region.contains_key(&p.standard),
        );
        check.require(
            (-900..=900).contains(&p.lat_tenths) && (-1800..=1800).contains(&p.lon_tenths),
            "the position is off the map",
        );
        check.require(!p.area.trim().is_empty(), "'area' is empty");
        check.require(p.country.len() == 2, "'country' must be two letters");
        check.positive(&[
            ("land_percent", p.land_percent.into()),
            ("power_percent", p.power_percent.into()),
            ("wage_percent", p.wage_percent.into()),
            ("network_percent", p.network_percent.into()),
        ]);
        check.require(p.tax_percent <= 90, "'tax_percent' is out of range");
        check.require(
            p.climate
                .month_humidity
                .iter()
                .all(|&h| (1..=100).contains(&h)),
            "'month_humidity' must be 1 to 100",
        );
    });
    plain!(safeguard, |check, s| {
        check.money(&[s.price, s.monthly]);
        check.require(
            (1..=100).contains(&s.cut_percent),
            "'cut_percent' must be 1 to 100",
        );
    });
    plain!(policy, |check, p| {
        check.money(&[p.monthly_per_risk]);
        check.require(
            (1..=100).contains(&p.cover_percent),
            "'cover_percent' must be 1 to 100",
        );
    });
    plain!(landmass, |check, l| {
        check.require(l.points.len() >= 3, "an outline needs three corners");
    });
    plain!(loan, |check, l| {
        check.money(&[l.amount]);
        check.require(l.amount > 0, "lends nothing");
        check.require(
            (1..=3650).contains(&l.days),
            "'days' must be from 1 to 3650",
        );
        check.require(
            l.rate_bps <= MAX_LOAN_RATE_BPS,
            "'rate_bps' is out of range",
        );
        check.require(l.min_level >= 1, "'min_level' must be at least 1");
    });
    plain!(staff, |check, s| {
        check.require(
            (1..=500).contains(&s.power),
            "'power' must be from 1 to 500",
        );
        check.money(&[s.hire_fee, s.monthly]);
    });
    plain!(ticket, |check, t| {
        let said = t.cases.iter().all(|c| {
            [&c.says, &c.right, &c.wrong[0], &c.wrong[1]]
                .iter()
                .all(|text| !text.is_empty())
        });
        check.require(said, "a case has an empty line");
        check.require(!t.products.is_empty(), "goes with no product");
        check.positive(&[
            ("minutes", t.minutes.into()),
            ("due_hours", t.due_hours.into()),
        ]);
        check.require(
            t.minutes <= MAX_BUILD_MINUTES && t.late_penalty <= 1000,
            "'minutes' or 'late_penalty' is out of range",
        );
        check.money(&[t.automate_fee.unwrap_or(0), t.automate_monthly]);
        check.require(
            t.automate_fee.is_none() || !t.hands_on,
            "hands-on work cannot be automated",
        );
    });
    plain!(sla, |check, s| {
        check.require(
            (9000..10_000).contains(&s.uptime_bp),
            "'uptime_bp' must be from 9000 to 9999",
        );
        check.require(
            (1..=1000).contains(&s.pay_percent),
            "'pay_percent' is out of range",
        );
        let ordered = s.credits.windows(2).all(|w| w[0].over < w[1].over);
        let sound = s.credits.iter().all(|c| c.over >= 1 && c.percent <= 100);
        check.require(
            ordered && sound,
            "'credits' must rise by 'over' from 1, giving at most 100 percent",
        );
    });
    plain!(contract, |check, c| {
        check.require(!c.clients.is_empty(), "has no client names");
        if let Some(wanted) = &c.research {
            let found = registry.research.contains_key(wanted);
            check.reference(wanted, "research", found);
        }
        check.require(
            !c.ai || c.kind == ContractKind::Batch,
            "only batch work can be 'ai'",
        );
        check.positive(&[("weight", c.weight.into())]);
        check.money(&[c.base_cents]);
        check.rate(&[c.work_cents]);
        let range =
            |r: [u32; 2], most: u32| (1..=most).contains(&r[0]) && (r[0]..=most).contains(&r[1]);
        if c.kind == ContractKind::Batch {
            check.require(range(c.work, 100_000_000), "'work' is not a range");
            check.require(
                range(c.hours.map(u32::from), 24 * 365),
                "'hours' is not a range",
            );
        } else {
            check.require(range(c.units.map(u32::from), 500), "'units' is not a range");
            check.require(
                !c.months.is_empty() && c.months.iter().all(|m| (1..=36).contains(m)),
                "'months' needs lengths from 1 to 36",
            );
            check.require(!c.slas.is_empty(), "offers no agreement");
            check.require(c.start_days > 0, "'start_days' must be more than zero");
            check.require(
                (1..=1000).contains(&c.rate_percent) && c.peak_hour < 24,
                "'rate_percent' or 'peak_hour' is out of range",
            );
            let product = match (c.role, c.service.is_some()) {
                (_, true) => ProductKind::Service,
                (Role::BareMetal, false) => ProductKind::Dedicated,
                (Role::Hypervisor, false) => ProductKind::Vps,
                (
                    Role::Web
                    | Role::Storage
                    | Role::Game
                    | Role::Mail
                    | Role::Cloud
                    | Role::Database,
                    false,
                ) => {
                    check.fail("needs a 'service' for its role".to_owned());
                    ProductKind::Service
                }
            };
            check.service(product, c.service.as_ref());
            check.sizing(product, &c.size);
        }
        for id in &c.slas {
            let exists = registry.sla.contains_key(id);
            check.reference(id, "sla", exists);
        }
    });
    plain!(plan_template, |check, p| {
        check.service(p.product, p.service.as_ref());
        check.sizing(p.product, &p.size);
        check.rate(&[
            p.price_cents,
            p.setup_cents,
            p.overage_tb_cents,
            p.overage_mbps_cents,
            p.overage_kwh_cents,
        ]);
        for offer in &p.addons {
            let found = registry.addon.get(&offer.addon);
            check.reference(&offer.addon, "addon", found.is_some());
            check.require(
                found.is_none_or(|a| a.spec.products.contains(&p.product)),
                "offers an add-on that does not go with its product",
            );
            check.rate(&[offer.price_cents]);
        }
    });
    for (id, value) in &registry.start {
        let mut check = Checker {
            registry,
            entry: id,
            problems: &mut problems,
        };
        let s = &value.spec;
        check.reference(&s.site, "site", registry.site.contains_key(&s.site));
        check.money(&[s.cash, s.loan, s.loan_limit]);
        check.require(s.loan <= s.loan_limit, "starts above its loan limit");
        check.require(
            s.loan_rate_bps <= MAX_LOAN_RATE_BPS,
            "'loan_rate_bps' is out of range",
        );
        check_start_setup(&mut check, s);
        for gift in s.technician_cooling.iter().chain(&s.engineer_cooling) {
            let cooling = registry.cooling_unit.contains_key(&gift.part);
            let cable = registry.cable.contains_key(&gift.part);
            check.reference(&gift.part, "cooling unit or cable", cooling || cable);
            check.require(
                cable == (gift.length_m > 0) && (1..=16).contains(&gift.count),
                "a gift of cable, and only that, has a length; 'count' is 1 to 16",
            );
        }
    }
    problems
}

/// What a start has in place, running and signed.
fn check_start_setup(check: &mut Checker<'_>, s: &crate::defs::Start) {
    let registry = check.registry;
    for place in &s.places {
        check.reference(place, "place", registry.place.contains_key(place));
    }
    for percent in [s.delivery_percent, s.candidate_percent, s.leads_percent] {
        check.require(
            (10..=1000).contains(&percent),
            "a percent of usual is out of range (10 to 1000)",
        );
    }
    for run in &s.trays {
        check.reference(&run.kind, "tray", registry.tray.contains_key(&run.kind));
    }
    let mut racks = 0;
    let mut names = Vec::new();
    for fitted in &s.fitted {
        for part in &fitted.parts {
            check.reference(part, "part", registry.listing(part).is_some());
        }
        if let Some(design) = &fitted.design {
            let found = registry.server_design.contains_key(design);
            check.reference(design, "server_design", found);
            names.push(fitted.name.as_str());
        }
        check.require(
            fitted.parts.is_empty() != fitted.design.is_none(),
            "fitted equipment needs either 'parts' or a 'design'",
        );
        check.require(
            (1..=64).contains(&fitted.count),
            "'count' of fitted equipment is 1 to 64",
        );
        let rack = fitted.parts.iter().any(|p| registry.rack.contains_key(p));
        match fitted.rack {
            Some(index) => check.require(
                index < racks && fitted.at.is_none(),
                "fitted equipment goes in a rack fitted before it, and has no 'at'",
            ),
            None => check.require(
                fitted.at.is_some() && fitted.facing.is_some(),
                "fitted equipment outside a rack needs 'at' and 'facing'",
            ),
        }
        if rack {
            racks += fitted.count;
        }
    }
    for pool in &s.pools {
        check.reference(&pool.system, "os", registry.os.contains_key(&pool.system));
        check.require(
            names.contains(&pool.servers.as_str()),
            "a pool's 'servers' names no fitted servers",
        );
        for plan in &pool.plans {
            let found = registry.plan_template.contains_key(plan);
            check.reference(plan, "plan_template", found);
        }
    }
    for plan in &s.colo_plans {
        let found = registry.plan_template.contains_key(plan);
        check.reference(plan, "plan_template", found);
    }
    let servers: u16 = s
        .fitted
        .iter()
        .filter(|f| f.design.is_some())
        .map(|f| f.count)
        .sum();
    let coolers: u16 = s
        .fitted
        .iter()
        .filter(|f| {
            f.parts
                .iter()
                .any(|p| registry.cooling_unit.contains_key(p))
        })
        .map(|f| f.count)
        .sum();
    for fault in &s.faults {
        let of = match fault.kind {
            crate::defs::FaultKind::WornCooling => coolers,
            _ => servers,
        };
        check.require(
            fault.index < of,
            "a fault's 'index' is beyond what is fitted",
        );
    }
    for client in &s.clients {
        let offered = s.pools.iter().any(|p| p.plans.contains(&client.plan))
            || s.colo_plans.contains(&client.plan);
        check.require(offered, "a client's plan is not one the start offers");
        let found = registry.segment.contains_key(&client.segment);
        check.reference(&client.segment, "segment", found);
    }
}
