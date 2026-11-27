//! What fits. Every refusal says why, and where it helps, what would fix it.

use opendc_data::defs::{
    Accelerator, Chassis, Controller, DriveForm, DriveInterface, Motherboard, SlotKind,
};
use opendc_data::{Date, Id, Listing, Registry};

use super::{Design, Slot};

/// Why something is wrong: a language file key and the values for its `{}`
/// placeholders, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reason {
    pub key: &'static str,
    pub args: Vec<String>,
}

impl Reason {
    pub fn new(key: &'static str, args: impl IntoIterator<Item = String>) -> Self {
        Self {
            key,
            args: args.into_iter().collect(),
        }
    }

    pub fn plain(key: &'static str) -> Self {
        Self::new(key, [])
    }
}

/// A fitted part that cannot work where it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fault {
    pub slot: Slot,
    pub reason: Reason,
}

fn refuse<T>(key: &'static str, args: impl IntoIterator<Item = String>) -> Result<T, Reason> {
    Err(Reason::new(key, args))
}

fn name(registry: &Registry, id: &Id) -> String {
    registry.name_of(id).unwrap_or(id.as_str()).to_owned()
}

/// How a part is sold, whatever kind it is.
pub fn part_listing<'a>(registry: &'a Registry, id: &Id) -> Option<&'a Listing> {
    macro_rules! look {
        ($($table:ident)*) => {
            None$(.or_else(|| registry.$table.get(id).map(|e| &e.spec.listing)))*
        };
    }
    look!(chassis motherboard cpu memory drive controller nic accelerator psu cooler)
}

/// Why a part cannot be bought on a date, if it cannot.
pub fn unavailable(registry: &Registry, id: &Id, date: Date) -> Option<Reason> {
    let Some(listing) = part_listing(registry, id) else {
        return Some(Reason::new("rule.unknown_part", [id.to_string()]));
    };
    if let Some(from) = listing.available_from.filter(|&from| date < from) {
        return Some(Reason::new("rule.not_yet_sold", [from.to_string()]));
    }
    listing
        .available_until
        .filter(|&until| date > until)
        .map(|until| Reason::new("rule.no_longer_sold", [until.to_string()]))
}

/// The case and board of a design, if both still exist.
pub(super) fn frame<'a>(
    registry: &'a Registry,
    design: &Design,
) -> Result<(&'a Chassis, &'a Motherboard), Reason> {
    let unknown = |id: &Id| Reason::new("rule.unknown_part", [id.to_string()]);
    let chassis = registry
        .chassis
        .get(&design.chassis)
        .ok_or_else(|| unknown(&design.chassis))?;
    let board = registry
        .motherboard
        .get(&design.board)
        .ok_or_else(|| unknown(&design.board))?;
    Ok((&chassis.spec.item, &board.spec.item))
}

/// Why a board does not go in a case, if it does not.
pub(super) fn board_fault(registry: &Registry, design: &Design) -> Option<Reason> {
    let (chassis, board) = match frame(registry, design) {
        Ok(found) => found,
        Err(reason) => return Some(reason),
    };
    if chassis.board_form_factors.contains(&board.form_factor) {
        return None;
    }
    let takes: Vec<String> = chassis
        .board_form_factors
        .iter()
        .map(|f| name(registry, f))
        .collect();
    Some(Reason::new(
        "rule.board_size",
        [name(registry, &board.form_factor), takes.join(", ")],
    ))
}

/// Whether a motherboard goes in a case.
pub fn board_fits(registry: &Registry, chassis: &Id, board: &Id) -> Result<(), Reason> {
    let design = Design::new(chassis.clone(), board.clone());
    board_fault(registry, &design).map_or(Ok(()), Err)
}

/// How many slots of a kind a design has.
pub fn slot_count(registry: &Registry, design: &Design, kind: SlotKind) -> u8 {
    let Ok((chassis, board)) = frame(registry, design) else {
        return 0;
    };
    match kind {
        SlotKind::Cpu | SlotKind::Cooler => board.cpu_sockets,
        SlotKind::Memory => board.dimm_slots,
        SlotKind::Card => u8::try_from(board.pcie_slots.len()).unwrap_or(u8::MAX),
        SlotKind::LffBay => chassis.lff_bays,
        SlotKind::SffBay => chassis.sff_bays,
        SlotKind::U2Bay => chassis.u2_bays,
        SlotKind::M2Slot => board.m2_slots,
        SlotKind::Psu => chassis.psu_bays,
    }
}

/// Memory slots that belong to each processor socket.
fn dimms_per_cpu(board: &Motherboard) -> u8 {
    (board.dimm_slots / board.cpu_sockets.max(1)).max(1)
}

/// The processor socket, counted from zero, that a memory slot is wired to.
pub fn cpu_of_dimm(board: &Motherboard, index: u8) -> u8 {
    (index / dimms_per_cpu(board)).min(board.cpu_sockets.saturating_sub(1))
}

/// The slots of a kind, in the order that is best to fill them. Memory goes
/// to each fitted processor in turn, which spreads it over their channels.
pub fn fitting_order(registry: &Registry, design: &Design, kind: SlotKind) -> Vec<Slot> {
    let count = slot_count(registry, design, kind);
    let mut slots: Vec<Slot> = (0..count).map(|i| Slot::new(kind, i)).collect();
    if kind == SlotKind::Memory
        && let Ok((_, board)) = frame(registry, design)
    {
        let per_cpu = dimms_per_cpu(board);
        slots.sort_by_key(|s| (s.index % per_cpu, s.index / per_cpu));
    }
    slots
}

/// A card of any of the three kinds, with what the rules need to know.
pub(super) struct Card<'a> {
    pub lanes: u8,
    pub generation: u8,
    /// Slot openings it takes up at the back of the case.
    pub width: u8,
    pub low_profile: bool,
    /// Zero for cards short enough to fit anywhere.
    pub length_mm: u16,
    pub max_w: u32,
    pub idle_w: u32,
    pub controller: Option<&'a Controller>,
    pub accelerator: Option<&'a Accelerator>,
    pub ports: Option<(u32, u32)>,
}

pub(super) fn card<'a>(registry: &'a Registry, id: &Id) -> Option<Card<'a>> {
    if let Some(e) = registry.nic.get(id) {
        let n = &e.spec.item;
        return Some(Card {
            lanes: n.pcie_lanes,
            generation: n.pcie_gen,
            width: 1,
            low_profile: n.low_profile,
            length_mm: n.length_mm,
            max_w: u32::from(n.power_w),
            idle_w: u32::from(n.power_w),
            controller: None,
            accelerator: None,
            ports: Some((u32::from(n.ports.count), n.ports.speed_mbps)),
        });
    }
    if let Some(e) = registry.controller.get(id) {
        let c = &e.spec.item;
        // Storage controllers are all short, low-profile cards.
        return Some(Card {
            lanes: c.pcie_lanes,
            generation: c.pcie_gen,
            width: 1,
            low_profile: true,
            length_mm: 0,
            max_w: u32::from(c.power_w),
            idle_w: u32::from(c.power_w),
            controller: Some(c),
            accelerator: None,
            ports: None,
        });
    }
    registry.accelerator.get(id).map(|e| {
        let a = &e.spec.item;
        Card {
            lanes: a.pcie_lanes,
            generation: a.pcie_gen,
            width: a.slots,
            low_profile: a.low_profile,
            length_mm: a.length_mm,
            max_w: u32::from(a.tdp_w),
            idle_w: u32::from(a.idle_w),
            controller: None,
            accelerator: Some(a),
            ports: None,
        }
    })
}

/// Ports that drives can be wired to.
struct Ports {
    /// What each kind of port accepts, and how many are free.
    groups: Vec<(Vec<DriveInterface>, u32)>,
}

impl Ports {
    fn of_board(board: &Motherboard) -> Self {
        Self {
            // The board's own ports are used first.
            groups: vec![
                (vec![DriveInterface::Sata], u32::from(board.sata_ports)),
                (vec![DriveInterface::NvmeU2], u32::from(board.u2_ports)),
            ],
        }
    }

    fn add(&mut self, controller: &Controller) {
        self.groups.push((
            controller.interfaces.clone(),
            u32::from(controller.drive_ports),
        ));
    }

    /// Takes a port for a drive. The least versatile one that will do is used,
    /// so the others stay free for drives that need them.
    fn take(&mut self, interface: DriveInterface) -> bool {
        let best = self
            .groups
            .iter_mut()
            .filter(|(accepts, free)| *free > 0 && accepts.contains(&interface))
            .min_by_key(|(accepts, _)| accepts.len());
        match best {
            Some((_, free)) => {
                *free -= 1;
                true
            }
            None => false,
        }
    }
}

/// What has been accepted so far while going through a design.
struct Fitted<'a> {
    registry: &'a Registry,
    design: &'a Design,
    chassis: &'a Chassis,
    board: &'a Motherboard,
    /// Which sockets have a processor.
    cpus: Vec<(u8, &'a Id)>,
    /// Slots covered by a wide card, with the slot of that card.
    covered: Vec<(u8, u8)>,
    openings: u32,
    ports: Ports,
    psu: Option<&'a Id>,
}

impl<'a> Fitted<'a> {
    fn has_cpu(&self, socket: u8) -> bool {
        self.cpus.iter().any(|&(i, _)| i == socket)
    }

    /// Judges one part against the case, the board and the parts before it,
    /// and takes note of it if it works.
    fn accept(&mut self, slot: Slot, id: &'a Id) -> Result<(), Reason> {
        let number = |i: u8| (u32::from(i) + 1).to_string();
        let count = slot_count(self.registry, self.design, slot.kind);
        if slot.index >= count {
            return refuse("rule.no_such_slot", []);
        }
        if part_listing(self.registry, id).is_none() {
            return refuse("rule.unknown_part", [id.to_string()]);
        }
        let registry = self.registry;
        match slot.kind {
            SlotKind::Cpu => {
                let Some(cpu) = registry.cpu.get(id).map(|e| &e.spec.item) else {
                    return refuse("rule.not_a_cpu", []);
                };
                if cpu.socket != self.board.socket {
                    return refuse(
                        "rule.cpu_socket",
                        [
                            name(registry, &cpu.socket),
                            name(registry, &self.board.socket),
                        ],
                    );
                }
                if !cpu.memory_types.contains(&self.board.memory_type) {
                    return refuse("rule.cpu_memory", [name(registry, &self.board.memory_type)]);
                }
                if slot.index >= cpu.max_sockets {
                    return refuse("rule.cpu_alone", [cpu.max_sockets.to_string()]);
                }
                if slot.index > 0 && !self.has_cpu(0) {
                    return refuse("rule.first_socket", []);
                }
                if let Some(&(_, first)) = self.cpus.first()
                    && first != id
                {
                    return refuse("rule.cpu_mixed", [name(registry, first)]);
                }
                self.cpus.push((slot.index, id));
            }
            SlotKind::Cooler => {
                let Some(cooler) = registry.cooler.get(id).map(|e| &e.spec.item) else {
                    return refuse("rule.not_a_cooler", []);
                };
                if !cooler.sockets.contains(&self.board.socket) {
                    return refuse("rule.cooler_socket", [name(registry, &self.board.socket)]);
                }
                if cooler.height_mm > self.chassis.max_cooler_height_mm {
                    return refuse(
                        "rule.cooler_height",
                        [
                            cooler.height_mm.to_string(),
                            self.chassis.max_cooler_height_mm.to_string(),
                        ],
                    );
                }
                if !self.has_cpu(slot.index) {
                    return refuse("rule.cooler_needs_cpu", [number(slot.index)]);
                }
            }
            SlotKind::Memory => {
                let Some(memory) = registry.memory.get(id).map(|e| &e.spec.item) else {
                    return refuse("rule.not_memory", []);
                };
                if memory.memory_type != self.board.memory_type {
                    return refuse(
                        "rule.memory_type",
                        [
                            name(registry, &self.board.memory_type),
                            name(registry, &memory.memory_type),
                        ],
                    );
                }
                if memory.capacity_gb > self.board.max_dimm_gb {
                    return refuse("rule.memory_size", [self.board.max_dimm_gb.to_string()]);
                }
                let socket = cpu_of_dimm(self.board, slot.index);
                if !self.has_cpu(socket) {
                    return refuse("rule.memory_needs_cpu", [number(socket)]);
                }
            }
            SlotKind::Card => self.accept_card(slot, id)?,
            SlotKind::LffBay | SlotKind::SffBay | SlotKind::U2Bay | SlotKind::M2Slot => {
                self.accept_drive(slot, id)?;
            }
            SlotKind::Psu => {
                let Some(psu) = registry.psu.get(id).map(|e| &e.spec.item) else {
                    return refuse("rule.not_a_psu", []);
                };
                if psu.form_factor != self.chassis.psu_form_factor {
                    return refuse(
                        "rule.psu_size",
                        [
                            name(registry, &self.chassis.psu_form_factor),
                            name(registry, &psu.form_factor),
                        ],
                    );
                }
                if let Some(first) = self.psu
                    && first != id
                {
                    return refuse("rule.psu_mixed", [name(registry, first)]);
                }
                self.psu = Some(id);
            }
        }
        Ok(())
    }

    fn accept_card(&mut self, slot: Slot, id: &'a Id) -> Result<(), Reason> {
        let Some(card) = card(self.registry, id) else {
            return refuse("rule.not_a_card", []);
        };
        let index = usize::from(slot.index);
        let needs = self.board.pcie_slots[index].needs_cpus;
        if self.cpus.len() < usize::from(needs) {
            return refuse("rule.slot_needs_cpus", [needs.to_string()]);
        }
        if let Some(&(_, by)) = self.covered.iter().find(|&&(i, _)| i == slot.index) {
            return refuse("rule.slot_covered", [(u32::from(by) + 1).to_string()]);
        }
        if !card.low_profile && !self.chassis.full_height_cards {
            return refuse("rule.card_height", []);
        }
        if card.length_mm > self.chassis.max_card_length_mm {
            return refuse(
                "rule.card_length",
                [
                    card.length_mm.to_string(),
                    self.chassis.max_card_length_mm.to_string(),
                ],
            );
        }
        let openings = self.openings + u32::from(card.width);
        if openings > u32::from(self.chassis.expansion_slots) {
            return refuse(
                "rule.card_openings",
                [self.chassis.expansion_slots.to_string()],
            );
        }
        let reaches = slot.index.saturating_add(card.width.saturating_sub(1));
        for other in slot.index + 1..=reaches {
            if self.design.part(Slot::new(SlotKind::Card, other)).is_some() {
                self.covered.push((other, slot.index));
            }
        }
        self.openings = openings;
        if let Some(controller) = card.controller {
            self.ports.add(controller);
        }
        Ok(())
    }

    fn accept_drive(&mut self, slot: Slot, id: &Id) -> Result<(), Reason> {
        let Some(drive) = self.registry.drive.get(id).map(|e| &e.spec.item) else {
            return refuse("rule.not_a_drive", []);
        };
        let nvme = drive.interface == DriveInterface::NvmeU2;
        match slot.kind {
            SlotKind::LffBay if drive.form != DriveForm::Lff => {
                return refuse("rule.bay_lff", []);
            }
            SlotKind::SffBay if drive.form != DriveForm::Sff => {
                return refuse("rule.bay_sff", []);
            }
            SlotKind::SffBay if nvme => return refuse("rule.bay_not_nvme", []),
            SlotKind::U2Bay if !nvme => return refuse("rule.bay_u2", []),
            SlotKind::M2Slot if drive.form != DriveForm::M2 => {
                return refuse("rule.bay_m2", []);
            }
            // M.2 sticks plug straight into the board.
            SlotKind::M2Slot => return Ok(()),
            _ => {}
        }
        if self.ports.take(drive.interface) {
            return Ok(());
        }
        refuse(
            match drive.interface {
                DriveInterface::Sata => "rule.no_sata_port",
                DriveInterface::Sas => "rule.no_sas_port",
                _ => "rule.no_u2_port",
            },
            [],
        )
    }
}

/// Every fitted part that cannot work, in order of slot. A part is judged
/// together with the ones before it, so of two that clash the later is named.
pub fn faults(registry: &Registry, design: &Design) -> Vec<Fault> {
    let Ok((chassis, board)) = frame(registry, design) else {
        return Vec::new();
    };
    let mut fitted = Fitted {
        registry,
        design,
        chassis,
        board,
        cpus: Vec::new(),
        covered: Vec::new(),
        openings: 0,
        ports: Ports::of_board(board),
        psu: None,
    };
    design
        .parts()
        .iter()
        .filter_map(|fit| {
            let reason = fitted.accept(fit.slot, &fit.part).err()?;
            Some(Fault {
                slot: fit.slot,
                reason,
            })
        })
        .collect()
}

/// Whether a part would work in a slot, in place of anything there now, without
/// stopping anything else from working.
pub fn check(registry: &Registry, design: &Design, slot: Slot, part: &Id) -> Result<(), Reason> {
    if let Some(reason) = board_fault(registry, design) {
        return Err(reason);
    }
    let mut trial = design.clone();
    trial.set(slot, part.clone());
    let after = faults(registry, &trial);
    // A wide card is blamed on itself, not on the card it would cover.
    if slot.kind == SlotKind::Card
        && let Some(card) = card(registry, part)
    {
        for other in 1..card.width {
            let next = Slot::new(SlotKind::Card, slot.index.saturating_add(other));
            if design.part(next).is_some() {
                let number = (u32::from(next.index) + 1).to_string();
                return refuse("rule.card_wide", [card.width.to_string(), number]);
            }
        }
    }
    if let Some(fault) = after.iter().find(|f| f.slot == slot) {
        return Err(fault.reason.clone());
    }
    let before = faults(registry, design);
    let broken = after
        .iter()
        .find(|f| before.iter().all(|b| b.slot != f.slot));
    match broken {
        Some(fault) => {
            let other = trial.part(fault.slot).map(|id| name(registry, id));
            refuse("rule.would_stop", [other.unwrap_or_default()])
        }
        None => Ok(()),
    }
}
