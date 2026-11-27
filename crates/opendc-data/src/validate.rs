//! Checks that need the whole registry: references and sensible values.

use crate::defs::{FormFactorUse, Media, NetPorts};
use crate::{Id, Registry};

/// Upper bound for money amounts, in whole currency units. It keeps all
/// arithmetic far from overflow.
const MAX_MONEY: i64 = 1_000_000_000_000;
const MAX_LOAN_RATE_BPS: u32 = 100_000;
const MAX_SPRITE_SIDE: u32 = 256;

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
                if let (Some(from), Some(until)) = (listing.available_from, listing.available_until)
                {
                    $check.require(from <= until, "is withdrawn before it is available");
                }
                let $item = &value.spec.item;
                $body
            }
        };
    }

    each!(chassis, |check, c| {
        check.positive(&[
            ("rack_units", c.rack_units.into()),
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
    for (id, value) in &registry.start {
        let mut check = Checker {
            registry,
            entry: id,
            problems: &mut problems,
        };
        let s = &value.spec;
        check.require(
            [s.cash, s.loan, s.loan_limit]
                .iter()
                .all(|m| (0..=MAX_MONEY).contains(m)),
            "money amounts are out of range",
        );
        check.require(s.loan <= s.loan_limit, "starts above its loan limit");
        check.require(
            s.loan_rate_bps <= MAX_LOAN_RATE_BPS,
            "'loan_rate_bps' is out of range",
        );
    }
    problems
}
