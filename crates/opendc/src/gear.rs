//! Equipment, cables and what they are waiting for, in words and colors.

use opendc_data::Registry;
use opendc_data::defs::{Medium, PortType};
use opendc_render::Rgba;
use opendc_sim::GameState;
use opendc_sim::plant::{Component, End, Gear, Kind, ROUTER, Task, Wait};

use crate::hud::words::{fill, name_of};
use crate::strings::Strings;

const fn rgb(value: u32) -> Rgba {
    let [_, r, g, b] = value.to_be_bytes();
    [r, g, b, 255]
}

/// The color of a cable's jacket, which tells what it is.
pub fn cable_color(medium: Medium) -> Rgba {
    match medium {
        Medium::Copper => rgb(0x70cc38),
        Medium::Dac => rgb(0xb0b4bc),
        Medium::Multimode => rgb(0x30d0c0),
        Medium::Singlemode => rgb(0xf0d030),
        Medium::Cord => rgb(0x808890),
        Medium::Feed => rgb(0x3c3844),
        Medium::Feeder => rgb(0x2c2830),
        Medium::Refrigerant => rgb(0xb87850),
        Medium::Pipe => rgb(0x3880d8),
    }
}

pub fn medium_of(registry: &Registry, cable: &opendc_data::Id) -> Medium {
    registry
        .cable
        .get(cable)
        .map_or(Medium::Copper, |c| c.spec.item.medium)
}

/// The dark inside of an empty port, tinted by its shape.
pub fn cage_color(port: PortType) -> Rgba {
    match port {
        PortType::Rj45 => rgb(0x20242c),
        PortType::SfpPlus | PortType::Sfp28 => rgb(0x24344c),
        PortType::Qsfp28 | PortType::Qsfp56 | PortType::Qsfp112 => rgb(0x3c2c50),
    }
}

/// What a piece of gear is called: a server by the name it was ordered
/// under, and anything else by its sort. Both are numbered.
pub fn label(strings: &Strings, gear: &Gear) -> String {
    let number = gear.number.to_string();
    let key = match &gear.kind {
        Kind::Server { .. } | Kind::Client(_) => {
            return format!("{} {number}", strings.data_name(&gear.name));
        }
        Kind::Rack(_) if !gear.name.is_empty() => return gear.name.clone(),
        Kind::Rack(_) => "ui.gear.rack",
        Kind::Switch(_) | Kind::Chassis(_) if gear.name == ROUTER => "ui.gear.router",
        Kind::Switch(_) | Kind::Chassis(_) => "ui.gear.switch",
        Kind::Pdu(_) => "ui.gear.pdu",
        Kind::Panel(_) if number == "1" => return strings.get("ui.gear.panel"),
        Kind::Panel(_) => "ui.gear.panel_numbered",
        // Named by its role.
        Kind::Unit(_) | Kind::Cooler(_) => {
            return strings.with(&format!("ui.gear.{}", gear.name), &number);
        }
    };
    strings.with(key, &number)
}

/// The make and model.
pub fn model<'a>(registry: &'a Registry, gear: &'a Gear) -> &'a str {
    match &gear.kind {
        Kind::Server { design, .. } => name_of(registry, &design.chassis),
        // Whose it is says more than what it is.
        Kind::Client(_) => &gear.name,
        Kind::Rack(part)
        | Kind::Switch(part)
        | Kind::Pdu(part)
        | Kind::Panel(part)
        | Kind::Unit(part)
        | Kind::Cooler(part) => name_of(registry, part),
        Kind::Chassis(build) => name_of(registry, &build.chassis),
    }
}

pub fn label_of(strings: &Strings, game: &GameState, id: u32) -> String {
    game.plant()
        .item(id)
        .map_or_else(|| "?".to_owned(), |g| label(strings, g))
}

/// One end of a cable, such as `web 1, port 2`.
pub fn end_label(strings: &Strings, game: &GameState, end: End) -> String {
    let name = |id| label_of(strings, game, id);
    let counted = |n: u16| (u32::from(n) + 1).to_string();
    match end {
        End::Net { gear, port } => fill(strings, "ui.end.port", &[&name(gear), &counted(port)]),
        End::Uplink { port, .. } => strings.with("ui.end.uplink", &counted(port)),
        End::Outlet { pdu, outlet } => {
            fill(strings, "ui.end.outlet", &[&name(pdu), &counted(outlet)])
        }
        End::Inlet { gear, inlet } => fill(
            strings,
            "ui.end.inlet",
            &[&name(gear), &counted(inlet.into())],
        ),
        End::Breaker { slot, .. } => strings.with("ui.end.breaker", &counted(slot.into())),
        End::Input { pdu } => strings.with("ui.end.input", &name(pdu)),
        End::Coil { gear } => strings.with("ui.end.coil", &name(gear)),
        End::Condenser { gear, port } => fill(
            strings,
            "ui.end.condenser",
            &[&name(gear), &counted(port.into())],
        ),
        End::Utility { hookup } => strings.with("ui.end.utility", &hookup.to_string()),
        End::Pipe { gear, back, .. } => {
            let key = if back {
                "ui.end.pipe_back"
            } else {
                "ui.end.pipe_out"
            };
            strings.with(key, &name(gear))
        }
        End::PowerOut { gear } => name(gear),
        End::PowerIn { gear, input: 0 } => name(gear),
        End::PowerIn { gear, input } => fill(
            strings,
            "ui.end.second_input",
            &[&name(gear), &counted(input.into())],
        ),
    }
}

pub fn wait_label(strings: &Strings, wait: Wait) -> String {
    strings.get(match wait {
        Wait::Parts => "ui.wait.parts",
        Wait::Equipment => "ui.wait.equipment",
        Wait::Builders => "ui.wait.builders",
        Wait::Provider => "ui.wait.provider",
    })
}

/// What a task is, in a few words.
fn task_label(strings: &Strings, game: &GameState, task: Task) -> Option<String> {
    Some(match task {
        Task::Install(id) => strings.with("ui.tech.installing", &label_of(strings, game, id)),
        Task::Ticket { gear, .. } => {
            strings.with("ui.tech.helping", &label_of(strings, game, gear))
        }
        Task::Swap { gear, .. } => strings.with("ui.tech.swapping", &label_of(strings, game, gear)),
        Task::Restart(gear) => strings.with("ui.tech.restarting", &label_of(strings, game, gear)),
        Task::Repair { gear, part } => {
            let key = match part {
                Component::Psu(_) => "ui.tech.supply",
                Component::Fan => "ui.tech.fan",
                Component::Dust => "ui.tech.dust",
                Component::Memory => "ui.tech.memory",
                Component::Cpu => "ui.tech.cpu",
                Component::Sag => "ui.tech.sag",
            };
            strings.with(key, &label_of(strings, game, gear))
        }
        Task::Refit(gear) => strings.with("ui.tech.refitting", &label_of(strings, game, gear)),
        Task::Upkeep { gear, .. } => strings.with("ui.tech.upkeep", &label_of(strings, game, gear)),
        Task::Replace(id) | Task::TestCable(id) => {
            let link = game.plant().link(id)?;
            let key = if matches!(task, Task::Replace(_)) {
                "ui.tech.replacing"
            } else {
                "ui.tech.testing"
            };
            strings.with(key, &end_label(strings, game, link.b))
        }
        Task::Recable(id) => {
            let (_, waiting) = game.plant().staged().find(|&(n, _)| n == id)?;
            let end = end_label(strings, game, waiting.link.b);
            strings.with("ui.tech.recabling", &end)
        }
        Task::Cable(id) => {
            let link = game.plant().link(id)?;
            // The far end says most about which cable it is.
            strings.with("ui.tech.cabling", &end_label(strings, game, link.b))
        }
    })
}

/// What the technician is up to, if there is any work.
pub fn tech_status(strings: &Strings, game: &GameState) -> Option<String> {
    let plant = game.plant();
    let campus = game.campus();
    let tasks: usize = plant.jobs().map(|j| j.tasks.len()).sum();
    if tasks == 0 {
        return None;
    }
    let left = tasks.to_string();
    if let Some(task) = plant.current_task(campus)
        && let Some(what) = task_label(strings, game, task)
    {
        return Some(fill(strings, "ui.tech.working", &[&what, &left]));
    }
    let waits: Vec<Wait> = plant
        .jobs()
        .flat_map(|j| &j.tasks)
        .map(|&(task, _)| plant.waits_for(campus, task))
        .collect::<Option<_>>()
        .unwrap_or_default();
    Some(match waits.first() {
        Some(&wait) => fill(
            strings,
            "ui.tech.waiting",
            &[&wait_label(strings, wait), &left],
        ),
        None => strings.with("ui.tech.coming", &left),
    })
}
