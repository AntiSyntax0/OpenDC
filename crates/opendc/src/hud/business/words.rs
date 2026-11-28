//! Plans, sizes and figures in words.

use opendc_data::defs::{ProductKind, Role, Sizing};
use opendc_data::{Id, Registry};

use crate::catalog::{bandwidth, quantity};
use crate::hud::words::{fill, name_of};
use crate::strings::Strings;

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
    if size.ssd_gb > 0 {
        let disk = gigabytes(size.ssd_gb.into());
        parts.push(strings.with("ui.business.size.ssd", &disk));
    }
    if size.hdd_gb > 0 {
        let disk = gigabytes(size.hdd_gb.into());
        parts.push(strings.with("ui.business.size.hdd", &disk));
    }
    if size.port_mbps > 0 {
        parts.push(bandwidth(size.port_mbps.into()));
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
