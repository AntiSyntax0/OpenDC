//! Plans, sizes and figures in words.

use opendc_data::defs::{LicenceUnit, Os, ProductKind, RaidLevel, Role, Sizing};
use opendc_data::{Id, Registry};
use opendc_sim::Money;

use crate::catalog::{bandwidth, money, quantity};
use crate::hud::words::{fill, name_of};
use crate::strings::Strings;

/// What a system's licence costs and what it is counted by.
pub fn licence(strings: &Strings, os: &Os) -> String {
    if os.fee_cents == 0 {
        return strings.get("ui.business.licence_free");
    }
    let unit = match os.licence {
        LicenceUnit::Server => "server",
        LicenceUnit::Core => "core",
        LicenceUnit::Client => "client",
        LicenceUnit::Terabyte => "terabyte",
    };
    let fee = money(Money::from_cents(os.fee_cents));
    strings.with(&format!("ui.business.licence.{unit}"), &fee)
}

/// RAID levels by their numbers, such as "0, 1, 10".
pub fn raid_levels(levels: &[RaidLevel]) -> String {
    let number = |level: &RaidLevel| match level {
        RaidLevel::Raid0 => "0",
        RaidLevel::Raid1 => "1",
        RaidLevel::Raid5 => "5",
        RaidLevel::Raid6 => "6",
        RaidLevel::Raid10 => "10",
    };
    levels.iter().map(number).collect::<Vec<_>>().join(", ")
}

pub fn product(strings: &Strings, kind: ProductKind) -> String {
    let name = match kind {
        ProductKind::Dedicated => "dedicated",
        ProductKind::Vps => "vps",
        ProductKind::Service => "service",
        ProductKind::Colo => "colo",
    };
    strings.get(&format!("ui.business.product.{name}"))
}

pub fn role(strings: &Strings, role: Role) -> String {
    let name = match role {
        Role::BareMetal => "bare_metal",
        Role::Hypervisor => "hypervisor",
        Role::Storage => "storage",
        Role::Web => "web",
        Role::Game => "game",
        Role::Mail => "mail",
        Role::Cloud => "cloud",
        Role::Database => "database",
    };
    strings.get(&format!("ui.business.role.{name}"))
}

/// What is being sold: the product, or for a service which one.
pub fn kind(
    registry: &Registry,
    strings: &Strings,
    of: ProductKind,
    service: Option<&Id>,
) -> String {
    match service {
        Some(id) => name_of(registry, id).to_owned(),
        None => product(strings, of),
    }
}

pub fn gigabytes(gb: u64) -> String {
    quantity("gb", i64::try_from(gb).unwrap_or(i64::MAX))
}

/// How much of everything, on one line.
pub fn size(strings: &Strings, of: ProductKind, size: &Sizing) -> String {
    let mut parts = Vec::new();
    let number = |n: u32| n.to_string();
    if of == ProductKind::Colo {
        if size.cage_racks > 0 {
            let racks = size.cage_racks.to_string();
            parts.push(strings.with("ui.business.size.cage", &racks));
        } else {
            parts.push(strings.with("ui.business.size.units", &size.units.to_string()));
        }
        parts.push(quantity("w", size.watts.into()));
    }
    if size.cores > 0 {
        let key = if of == ProductKind::Vps {
            "ui.business.size.vcpus"
        } else {
            "ui.business.size.cores"
        };
        parts.push(strings.with(key, &number(size.cores)));
    }
    if size.memory_gb > 0 {
        let memory = gigabytes(size.memory_gb.into());
        parts.push(strings.with("ui.business.size.memory", &memory));
    }
    if size.nvme_gb > 0 {
        let disk = gigabytes(size.nvme_gb.into());
        parts.push(strings.with("ui.business.size.nvme", &disk));
    }
    if size.ssd_gb > 0 {
        let disk = gigabytes(size.ssd_gb.into());
        parts.push(strings.with("ui.business.size.ssd", &disk));
    }
    if size.hdd_gb > 0 {
        let disk = gigabytes(size.hdd_gb.into());
        parts.push(strings.with("ui.business.size.hdd", &disk));
    }
    if size.ai_score > 0 {
        parts.push(strings.with("ui.business.size.ai", &number(size.ai_score)));
    }
    if size.port_mbps > 0 {
        parts.push(bandwidth(size.port_mbps.into()));
    }
    if size.commit_mbps > 0 {
        let commit = bandwidth(size.commit_mbps.into());
        parts.push(strings.with("ui.business.size.commit", &commit));
    }
    if size.traffic_gb > 0 {
        let traffic = gigabytes(size.traffic_gb.into());
        parts.push(strings.with("ui.business.size.traffic", &traffic));
    }
    parts.join(", ")
}

/// Satisfaction, of 1000, as a percentage and a word.
pub fn mood(strings: &Strings, satisfaction: u16) -> String {
    let word = match satisfaction {
        700.. => "happy",
        500..700 => "content",
        300..500 => "unhappy",
        _ => "furious",
    };
    let word = strings.get(&format!("ui.business.mood.{word}"));
    let percent = (satisfaction / 10).to_string();
    fill(strings, "ui.business.mood", &[&word, &percent])
}
