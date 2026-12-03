//! The technician level's design helper: fits whatever a design still needs,
//! with parts that work together and raise no warnings.

use opendc_data::defs::SlotKind;
use opendc_data::{Date, Id, Registry};

use super::rules::{part_listing, slot_count, unavailable};
use super::{Design, Report, Trust, report, risks, trusted_with};

/// What a helper may buy: parts on sale that the company is trusted with,
/// cheapest first.
fn shelf<'a>(
    registry: &'a Registry,
    date: Date,
    reputation: Trust,
    ids: impl Iterator<Item = &'a Id>,
) -> Vec<Id> {
    let mut found: Vec<(i64, &Id)> = ids
        .filter(|id| unavailable(registry, id, date).is_none())
        .filter(|id| trusted_with(registry, id, reputation))
        .filter_map(|id| Some((part_listing(registry, id)?.price, id)))
        .collect();
    found.sort_unstable();
    found.into_iter().map(|(_, id)| id.clone()).collect()
}

fn has_warning(report: &Report, keys: &[&str]) -> bool {
    report.warnings.iter().any(|w| keys.contains(&w.key))
}

/// How far a design is from being ready: first what stops it being built,
/// then what it warns of.
fn shortfall(registry: &Registry, design: &Design) -> (usize, usize) {
    let report = report(registry, design);
    let broken = report.faults.len() + report.missing.len();
    (broken, risks(registry, design).count())
}

fn fitted(design: &Design, kind: SlotKind) -> usize {
    design
        .parts()
        .iter()
        .filter(|f| f.slot.kind == kind)
        .count()
}

/// A design with what was missing filled in, and parts that raised risks
/// changed for ones that do not. Nothing comes out if no choice of parts
/// would be free of faults and risks.
pub fn complete(
    registry: &Registry,
    design: &Design,
    date: Date,
    reputation: impl Into<Trust>,
) -> Option<Design> {
    let reputation = reputation.into();
    let mut design = design.clone();
    let offer = |ids: Vec<&Id>| shelf(registry, date, reputation, ids.into_iter());

    // A processor, and a cooler for each one.
    if fitted(&design, SlotKind::Cpu) == 0 {
        let cpus = offer(registry.cpu.keys().collect());
        cpus.iter().find(|cpu| {
            let mut trial = design.clone();
            let done = trial.fill(registry, SlotKind::Cpu, cpu, 1) == Ok(1);
            if done {
                design = trial;
            }
            done
        })?;
    }
    let processors = u8::try_from(fitted(&design, SlotKind::Cpu)).ok()?;
    let coolers = offer(registry.cooler.keys().collect());
    let warm = ["warn.weak_cooler", "warn.passive_cooler"];
    if fitted(&design, SlotKind::Cooler) < usize::from(processors)
        || has_warning(&report(registry, &design), &warm)
    {
        design = coolers.iter().find_map(|cooler| {
            let mut trial = design.clone();
            for slot in 0..slot_count(registry, &trial, SlotKind::Cooler) {
                trial.remove(super::Slot::new(SlotKind::Cooler, slot));
            }
            let done = trial.fill(registry, SlotKind::Cooler, cooler, processors);
            (done == Ok(processors) && !has_warning(&report(registry, &trial), &warm))
                .then_some(trial)
        })?;
    }

    // Memory, the same on each processor, as evenly as it goes.
    let uneven = ["warn.uneven", "warn.uneven_sockets", "warn.cpu_no_memory"];
    if fitted(&design, SlotKind::Memory) == 0 || has_warning(&report(registry, &design), &uneven) {
        let modules = offer(registry.memory.keys().collect());
        let slots = slot_count(registry, &design, SlotKind::Memory);
        // As few as will do, from one for each processor up.
        let counts = (1..=slots / processors.max(1)).map(|each| each * processors);
        design = counts
            .flat_map(|count| modules.iter().map(move |m| (count, m)))
            .find_map(|(count, module)| {
                let mut trial = design.clone();
                for slot in 0..slots {
                    trial.remove(super::Slot::new(SlotKind::Memory, slot));
                }
                let done = trial.fill(registry, SlotKind::Memory, module, count);
                (done == Ok(count) && !has_warning(&report(registry, &trial), &uneven))
                    .then_some(trial)
            })?;
    }

    // Something to keep the system on.
    if has_warning(&report(registry, &design), &["warn.no_drives"]) {
        let drives = offer(registry.drive.keys().collect());
        let bays = [
            SlotKind::SffBay,
            SlotKind::LffBay,
            SlotKind::U2Bay,
            SlotKind::M2Slot,
        ];
        let found = drives.iter().find_map(|drive| {
            bays.iter().find_map(|&bay| {
                let mut trial = design.clone();
                (trial.fill(registry, bay, drive, 1) == Ok(1)).then_some(trial)
            })
        });
        design = found.unwrap_or(design);
    }

    // Supplies: two if there is room, big enough to leave headroom, and for
    // one to carry the server if the other fails.
    let bays = slot_count(registry, &design, SlotKind::Psu);
    let strained = ["warn.busy_supply", "warn.not_redundant"];
    let supplies_do = |trial: &Design| {
        let report = report(registry, trial);
        report.complete() && !has_warning(&report, &strained)
    };
    let short = usize::from(bays.min(2));
    if fitted(&design, SlotKind::Psu) < short || !supplies_do(&design) {
        let supplies = offer(registry.psu.keys().collect());
        let wanted = u8::try_from(short.max(fitted(&design, SlotKind::Psu))).ok()?;
        design = supplies.iter().find_map(|psu| {
            let mut trial = design.clone();
            for slot in 0..bays {
                trial.remove(super::Slot::new(SlotKind::Psu, slot));
            }
            let done = trial.fill(registry, SlotKind::Psu, psu, wanted);
            (done == Ok(wanted) && supplies_do(&trial)).then_some(trial)
        })?;
    }

    (shortfall(registry, &design) == (0, 0)).then_some(design)
}
