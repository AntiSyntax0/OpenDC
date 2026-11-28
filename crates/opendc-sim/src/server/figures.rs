//! What a design can do, what holds it back, and what stops it from being
//! built. All in whole numbers.

use opendc_data::defs::{Airflow, DriveInterface, Media, Psu, SlotKind};
use opendc_data::{Id, Registry};

use super::rules::{self, Fault, Reason};
use super::{Design, Slot, cpu_of_dimm};

/// Shares are in parts of a thousand.
const FULL: u64 = 1000;
/// How much of its rating a heatsink without a fan manages in a quiet case.
const PASSIVE_IN_LOW_AIRFLOW: u64 = 600;
/// Accelerator speed in a quiet case, if it draws more than this.
const HOT_CARD_W: u32 = 75;
const HOT_CARD_IN_LOW_AIRFLOW: u64 = 700;
/// The share of a processor's work that does not wait for memory.
const COMPUTE_WITHOUT_MEMORY: u64 = 700;
/// Memory bandwidth kept when channels are loaded unevenly.
const UNEVEN_MEMORY: u64 = 800;
/// The share of an accelerator's work that does not wait for its slot.
const ACCELERATOR_WITHOUT_LINK: u64 = 800;
/// A supply loaded beyond this has little to spare.
const BUSY_SUPPLY: u64 = 800;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Figures {
    pub cores: u32,
    pub threads: u32,
    pub compute: u32,
    /// What the compute score would be with nothing holding it back.
    pub compute_best: u32,
    pub memory_gb: u32,
    pub memory_mbs: u64,
    pub memory_best_mbs: u64,
    pub hdd_gb: u64,
    pub ssd_gb: u64,
    pub read_mbs: u64,
    pub iops: u64,
    pub network_mbps: u64,
    pub network_ports: u32,
    pub ai: u32,
    pub video: u32,
    pub idle_w: u32,
    /// The most the parts can draw from the supplies.
    pub max_w: u32,
    /// The same, as drawn from the wall, which is also the heat given off.
    pub wall_w: u32,
    /// The most the fitted supplies can deliver together.
    pub supply_w: u32,
    pub rack_units: u8,
    /// Servers in the case. Power is for them all; every other figure is for
    /// one.
    pub nodes: u8,
}

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub figures: Figures,
    /// Fitted parts that cannot work.
    pub faults: Vec<Fault>,
    /// What stops the design from being built, apart from the faults.
    pub missing: Vec<Reason>,
    /// Things that work, but not as well as they might.
    pub warnings: Vec<Reason>,
}

impl Report {
    /// Whether the design can be built as it is.
    pub fn complete(&self) -> bool {
        self.faults.is_empty() && self.missing.is_empty()
    }
}

/// Bytes a PCIe lane carries each second, in megabytes.
fn lane_mbs(generation: u8) -> u64 {
    match generation {
        0 | 1 => 250,
        2 => 500,
        3 => 985,
        4 => 1969,
        5 => 3938,
        _ => 7877,
    }
}

fn share(value: u64, permille: u64) -> u64 {
    value * permille / FULL
}

fn number(value: u64) -> String {
    value.to_string()
}

/// Power taken from the wall to deliver `load` watts from `count` supplies
/// sharing it evenly.
pub(crate) fn from_the_wall(psu: &Psu, count: u64, load: u64) -> u64 {
    // Each supply's load, in parts of a thousand of its rating.
    let busy = load * FULL / (count * u64::from(psu.watts)).max(1);
    let between = |low: u16, high: u16, from: u64, to: u64| {
        let (low, high) = (i64::from(low), i64::from(high));
        let along = (busy.clamp(from, to) - from) as i64;
        (low + (high - low) * along / (to - from) as i64) as u64
    };
    let efficiency = if busy <= 500 {
        between(psu.efficiency_20, psu.efficiency_50, 200, 500)
    } else {
        between(psu.efficiency_50, psu.efficiency_100, 500, 1000)
    };
    (load * FULL).div_ceil(efficiency.max(1))
}

/// A card's link, in megabytes a second: what it wants and what it gets.
struct Link {
    wanted: u64,
    given: u64,
    lanes: u8,
    generation: u8,
}

/// Warnings about things that make a server run slower than it should or leave
/// its supplies strained. At the expert level such a design cannot be ordered.
const RISKS: [&str; 8] = [
    "warn.passive_cooler",
    "warn.weak_cooler",
    "warn.cpu_no_memory",
    "warn.uneven",
    "warn.uneven_sockets",
    "warn.slow_slot",
    "warn.hot_card",
    "warn.busy_supply",
];

/// The warnings about a design that count as risks.
pub fn risks(registry: &Registry, design: &Design) -> impl Iterator<Item = Reason> {
    report(registry, design)
        .warnings
        .into_iter()
        .filter(|w| RISKS.contains(&w.key))
}

pub fn report(registry: &Registry, design: &Design) -> Report {
    let mut report = Report {
        faults: rules::faults(registry, design),
        ..Report::default()
    };
    let (chassis, board) = match rules::frame(registry, design) {
        Ok(found) => found,
        Err(reason) => {
            report.missing.push(reason);
            return report;
        }
    };
    report.missing.extend(rules::board_fault(registry, design));
    let faulty: Vec<Slot> = report.faults.iter().map(|f| f.slot).collect();
    // Only parts that work count toward the figures.
    let working = |kind: SlotKind| {
        let faulty = &faulty;
        design
            .parts()
            .iter()
            .filter(move |f| f.slot.kind == kind && !faulty.contains(&f.slot))
    };
    let name = |id: &Id| registry.name_of(id).unwrap_or(id.as_str()).to_owned();
    let low_airflow = chassis.airflow == Airflow::Low;

    let mut figures = Figures {
        rack_units: chassis.rack_units,
        nodes: chassis.nodes.max(1),
        ..Figures::default()
    };
    // Power in thousandths of a watt, so small parts add up.
    let board_mw = u64::from(board.power_w) * 1000;
    let fans_mw = u64::from(chassis.fan_power_w) * 1000;
    let mut max_mw = board_mw + fans_mw;
    // At rest the board and fans ease off to about half.
    let mut idle_mw = (board_mw + fans_mw) / 2;

    // Processors, each with its cooling.
    let cpus: Vec<_> = working(SlotKind::Cpu)
        .filter_map(|f| Some((f.slot.index, &f.part, registry.cpu.get(&f.part)?)))
        .collect();
    if cpus.is_empty() {
        report.missing.push(Reason::plain("need.cpu"));
    }
    // Compute of each socket, after cooling.
    let mut cooled = Vec::new();
    let mut cpu_generation = u8::MAX;
    for &(socket, id, entry) in &cpus {
        let cpu = &entry.spec.item;
        figures.cores += u32::from(cpu.cores);
        figures.threads += u32::from(cpu.threads);
        figures.compute_best += cpu.compute_score;
        max_mw += u64::from(cpu.tdp_w) * 1000;
        idle_mw += u64::from(cpu.idle_w) * 1000;
        cpu_generation = cpu_generation.min(cpu.pcie_gen);

        let slot = Slot::new(SlotKind::Cooler, socket);
        let cooler = working(SlotKind::Cooler)
            .find(|f| f.slot == slot)
            .and_then(|f| Some((&f.part, registry.cooler.get(&f.part)?)));
        let Some((cooler_id, cooler)) = cooler else {
            let args = [number(u64::from(socket) + 1)];
            report.missing.push(Reason::new("need.cooler", args));
            cooled.push((socket, id, u64::from(cpu.compute_score)));
            continue;
        };
        let cooler = &cooler.spec.item;
        max_mw += u64::from(cooler.power_mw);
        idle_mw += u64::from(cooler.power_mw) / 2;
        let mut rating = u64::from(cooler.max_tdp_w);
        let starved = cooler.passive && low_airflow;
        if starved {
            rating = share(rating, PASSIVE_IN_LOW_AIRFLOW);
        }
        let tdp = u64::from(cpu.tdp_w).max(1);
        let speed = (rating * FULL / tdp).min(FULL);
        if speed < FULL {
            let key = if starved {
                "warn.passive_cooler"
            } else {
                "warn.weak_cooler"
            };
            let args = [name(cooler_id), number(speed / 10)];
            report.warnings.push(Reason::new(key, args));
        }
        cooled.push((socket, id, share(u64::from(cpu.compute_score), speed)));
    }

    // Memory, and how it is spread over each processor's channels.
    let dimms: Vec<_> = working(SlotKind::Memory)
        .filter_map(|f| Some((f.slot.index, registry.memory.get(&f.part)?)))
        .collect();
    if dimms.is_empty() {
        report.missing.push(Reason::plain("need.memory"));
    }
    for (_, entry) in &dimms {
        let memory = &entry.spec.item;
        figures.memory_gb += memory.capacity_gb;
        max_mw += u64::from(memory.power_mw);
        idle_mw += u64::from(memory.power_mw) / 2;
    }
    // All memory runs at the speed of the slowest module.
    let speed = dimms
        .iter()
        .map(|(_, e)| u64::from(e.spec.item.speed_mt))
        .min()
        .unwrap_or(0);
    let mut per_socket_gb = Vec::new();
    for &(socket, id, compute) in &cooled {
        let Some(cpu) = registry.cpu.get(id).map(|e| &e.spec.item) else {
            continue;
        };
        let channels = board.channels_per_cpu.min(cpu.memory_channels).max(1);
        let mut load = vec![0_u32; usize::from(channels)];
        let per_cpu = (board.dimm_slots / board.cpu_sockets.max(1)).max(1);
        for (index, entry) in &dimms {
            if cpu_of_dimm(board, *index) == socket {
                // Slots take turns between the channels.
                let channel = (index % per_cpu) % channels;
                load[usize::from(channel)] += entry.spec.item.capacity_gb;
            }
        }
        per_socket_gb.push(load.iter().sum::<u32>());
        let used = load.iter().filter(|&&gb| gb > 0).count() as u64;
        // One channel moves eight bytes with each transfer.
        let best = u64::from(channels) * speed * 8;
        let mut bandwidth = used * speed * 8;
        let socket_name = number(u64::from(socket) + 1);
        let mut filled = load.iter().filter(|&&gb| gb > 0);
        let first = filled.next();
        let uneven = first.is_some_and(|first| filled.any(|gb| gb != first));
        if dimms.is_empty() {
        } else if used == 0 {
            let args = [socket_name];
            report
                .warnings
                .push(Reason::new("warn.cpu_no_memory", args));
        } else if used < u64::from(channels) {
            let args = [
                socket_name,
                number(used),
                number(u64::from(channels)),
                number(u64::from(channels)),
            ];
            report.warnings.push(Reason::new("warn.channels", args));
        }
        if uneven {
            bandwidth = share(bandwidth, UNEVEN_MEMORY);
            let args = [number(u64::from(socket) + 1)];
            report.warnings.push(Reason::new("warn.uneven", args));
        }
        figures.memory_mbs += bandwidth;
        figures.memory_best_mbs += best;
        let fed = (bandwidth * FULL).checked_div(best).unwrap_or(0);
        let factor = COMPUTE_WITHOUT_MEMORY + share(FULL - COMPUTE_WITHOUT_MEMORY, fed);
        figures.compute += u32::try_from(share(compute, factor)).unwrap_or(u32::MAX);
    }
    if per_socket_gb.windows(2).any(|w| w[0] != w[1]) && !dimms.is_empty() {
        report.warnings.push(Reason::plain("warn.uneven_sockets"));
    }

    // Network ports on the board.
    for ports in &board.onboard_nics {
        figures.network_ports += u32::from(ports.count);
        figures.network_mbps += u64::from(ports.count) * u64::from(ports.speed_mbps);
    }
    // Expansion cards, each limited by its slot.
    let mut controller_links = Vec::new();
    for fit in working(SlotKind::Card) {
        let Some(card) = rules::card(registry, &fit.part) else {
            continue;
        };
        let slot = &board.pcie_slots[usize::from(fit.slot.index)];
        let lanes = slot.lanes.min(card.lanes);
        let generation = slot.generation.min(card.generation).min(cpu_generation);
        let link = Link {
            wanted: u64::from(card.lanes) * lane_mbs(card.generation),
            given: u64::from(lanes) * lane_mbs(generation),
            lanes,
            generation,
        };
        max_mw += u64::from(card.max_w) * 1000;
        idle_mw += u64::from(card.idle_w) * 1000;
        let slowed = |report: &mut Report, percent: u64| {
            let args = [
                name(&fit.part),
                number(u64::from(link.lanes)),
                number(u64::from(link.generation)),
                number(percent),
            ];
            report.warnings.push(Reason::new("warn.slow_slot", args));
        };
        if let Some((count, port_mbps)) = card.ports {
            let ports = u64::from(count) * u64::from(port_mbps);
            // Eight bits to the byte.
            let reaches = ports.min(link.given * 8);
            if reaches < ports {
                slowed(&mut report, reaches * 100 / ports);
            }
            figures.network_ports += count;
            figures.network_mbps += reaches;
        }
        if card.controller.is_some() {
            controller_links.push((fit.part.clone(), link));
        } else if let Some(accelerator) = card.accelerator {
            let reached = (link.given * FULL / link.wanted.max(1)).min(FULL);
            let mut factor =
                ACCELERATOR_WITHOUT_LINK + share(FULL - ACCELERATOR_WITHOUT_LINK, reached);
            if reached < FULL {
                slowed(&mut report, factor / 10);
            }
            if low_airflow && card.max_w > HOT_CARD_W {
                factor = share(factor, HOT_CARD_IN_LOW_AIRFLOW);
                let args = [name(&fit.part), number(HOT_CARD_IN_LOW_AIRFLOW / 10)];
                report.warnings.push(Reason::new("warn.hot_card", args));
            }
            let scaled = |score: u32| u32::try_from(share(u64::from(score), factor)).unwrap_or(0);
            figures.ai += scaled(accelerator.ai_score);
            figures.video += scaled(accelerator.video_score);
        }
    }

    // Drives.
    let mut drives = 0;
    // Throughput of drives that may run through a controller.
    let mut behind_controller = 0;
    let bays = [
        SlotKind::LffBay,
        SlotKind::SffBay,
        SlotKind::U2Bay,
        SlotKind::M2Slot,
    ];
    let onboard_sata = u32::from(board.sata_ports);
    let mut sata_seen = 0;
    for fit in bays.into_iter().flat_map(working) {
        let Some(drive) = registry.drive.get(&fit.part).map(|e| &e.spec.item) else {
            continue;
        };
        drives += 1;
        match drive.media {
            Media::Hdd => figures.hdd_gb += u64::from(drive.capacity_gb),
            Media::Ssd => figures.ssd_gb += u64::from(drive.capacity_gb),
        }
        figures.read_mbs += u64::from(drive.read_mbs);
        figures.iops += u64::from(drive.iops);
        max_mw += u64::from(drive.active_mw);
        idle_mw += u64::from(drive.idle_mw);
        let through = match drive.interface {
            DriveInterface::Sas => true,
            DriveInterface::Sata => {
                sata_seen += 1;
                sata_seen > onboard_sata
            }
            _ => false,
        };
        if through {
            behind_controller += u64::from(drive.read_mbs);
        }
    }
    if drives == 0 {
        report.warnings.push(Reason::plain("warn.no_drives"));
    }
    // A controller in a slow slot holds its drives back.
    let carried: u64 = controller_links.iter().map(|(_, l)| l.given).sum();
    if !controller_links.is_empty() && behind_controller > carried {
        let (id, link) = &controller_links[0];
        let args = [
            name(id),
            number(u64::from(link.lanes)),
            number(u64::from(link.generation)),
            number(carried * 100 / behind_controller),
        ];
        report.warnings.push(Reason::new("warn.slow_slot", args));
        figures.read_mbs -= behind_controller - carried;
    }

    // Power.
    let supplies: Vec<_> = working(SlotKind::Psu)
        .filter_map(|f| registry.psu.get(&f.part))
        .collect();
    let to_watts = |mw: u64| u32::try_from(mw.div_ceil(1000)).unwrap_or(u32::MAX);
    // The fans belong to the case. Everything else is in each server.
    let extra = u64::from(figures.nodes) - 1;
    max_mw += (max_mw - fans_mw) * extra;
    idle_mw += (idle_mw - fans_mw / 2) * extra;
    figures.max_w = to_watts(max_mw);
    figures.idle_w = to_watts(idle_mw);
    if let Some(first) = supplies.first() {
        let psu = &first.spec.item;
        let count = supplies.len() as u64;
        let max = u64::from(figures.max_w);
        let one = u64::from(psu.watts);
        figures.supply_w = u32::try_from(one * count).unwrap_or(u32::MAX);
        figures.wall_w = u32::try_from(from_the_wall(psu, count, max)).unwrap_or(u32::MAX);
        if max > one * count {
            let args = [number(max), number(one * count)];
            report.missing.push(Reason::new("need.more_power", args));
        } else if count == 1 && chassis.psu_bays > 1 {
            report.warnings.push(Reason::plain("warn.one_supply"));
        } else if count > 1 && max > one * (count - 1) {
            let args = [number(max), number(one * (count - 1))];
            report
                .warnings
                .push(Reason::new("warn.not_redundant", args));
        } else if max * FULL > one * count * BUSY_SUPPLY {
            let args = [number(max * 100 / (one * count))];
            report.warnings.push(Reason::new("warn.busy_supply", args));
        }
    } else {
        figures.wall_w = figures.max_w;
        report.missing.push(Reason::plain("need.psu"));
    }

    report.figures = figures;
    report
}
