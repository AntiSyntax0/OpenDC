//! VLAN controls: for the port of a cable in the rack window, and the words
//! for a VLAN everywhere.

use opendc_sim::plant::{End, MANAGEMENT_VLAN, MOST_VLAN, Plant, SHARED_VLAN, Trunk, VlanPurpose};
use opendc_sim::{Command, Complexity, Skill};
use opendc_ui::{Pass, WidgetId, theme};

use crate::hud::column::Column;
use crate::hud::words::fill;
use crate::hud::{Action, World};
use crate::strings::Strings;

/// The most VLANs that are listed with a switch each, in a trunk's panel.
const LISTED: usize = 10;

/// A VLAN by its number and name.
pub fn label(strings: &Strings, plant: &Plant, number: u16) -> String {
    let name = match number {
        SHARED_VLAN => strings.get("ui.vlan.shared"),
        MANAGEMENT_VLAN => strings.get("ui.vlan.management"),
        n => plant.vlan(n).map(|v| v.name).unwrap_or_default(),
    };
    if name.is_empty() {
        number.to_string()
    } else {
        format!("{number} {name}")
    }
}

/// The VLAN after this one in the list, round to the first.
pub fn next_vlan(plant: &Plant, now: u16) -> u16 {
    let all = plant.vlan_numbers();
    let at = all.iter().position(|&n| n == now);
    all[at.map_or(0, |i| (i + 1) % all.len())]
}

/// The next number that is free for a VLAN of a client.
pub fn free_number(plant: &Plant) -> Option<u16> {
    (10..=MOST_VLAN).find(|&n| plant.vlan(n).is_none())
}

/// What a cable's panel says and offers about VLANs.
pub fn about_cable(
    pass: &mut Pass<'_>,
    strings: &Strings,
    world: &World<'_>,
    column: &mut Column,
    link: u32,
    renaming: &mut Option<(u16, String)>,
    actions: &mut Vec<Action>,
) {
    let (registry, game) = (world.registry, world.game);
    let level = game.level_of(Skill::Network);
    if level == Complexity::Technician {
        return;
    }
    let plant = game.plant();
    let Some(cable) = plant.link(link) else {
        return;
    };
    let is_switch = |end: End| match end {
        End::Net { gear, .. } => plant.item(gear).is_some_and(|g| g.kind.is_switch()),
        _ => false,
    };
    let both = is_switch(cable.a) && is_switch(cable.b);
    if both {
        about_trunk(pass, strings, world, column, link, actions);
        return;
    }
    for end in [cable.a, cable.b] {
        let End::Net { gear, port } = end else {
            continue;
        };
        if !is_switch(end) || plant.management_only(registry, end) {
            continue;
        }
        column.gap();
        let now = plant.port_vlan(gear, port);
        let text = strings.with("ui.vlan.port", &label(strings, plant, now));
        column.text(pass, &text, theme::TEXT);
        let next = next_vlan(plant, now);
        let command = Command::SetPortVlan {
            gear,
            port,
            vlan: Some(next),
        };
        let tip = strings.get("ui.vlan.port_tip");
        let text = strings.with("ui.vlan.next", &label(strings, plant, next));
        if column.button(
            pass,
            WidgetId("rack.vlan_port", 0),
            &text,
            next != now,
            &tip,
        ) {
            actions.push(Action::Issue(command));
        }
        vlan_tools(pass, strings, world, column, now, renaming, actions);
    }
}

/// Making, naming and deleting VLANs, for the one that a port is in.
fn vlan_tools(
    pass: &mut Pass<'_>,
    strings: &Strings,
    world: &World<'_>,
    column: &mut Column,
    now: u16,
    renaming: &mut Option<(u16, String)>,
    actions: &mut Vec<Action>,
) {
    let (registry, game) = (world.registry, world.game);
    let plant = game.plant();
    if let Some(number) = free_number(plant) {
        let command = Command::CreateVlan {
            number,
            name: strings.with("ui.vlan.new_name", &number.to_string()),
            purpose: VlanPurpose::Client,
        };
        let error = game.quote(registry, &command).error;
        let tip = match error {
            Some(error) => strings.get(error.key()),
            None => strings.get("ui.vlan.new_tip"),
        };
        let text = strings.get("ui.vlan.new");
        if column.button(
            pass,
            WidgetId("rack.vlan_new", 0),
            &text,
            error.is_none(),
            &tip,
        ) {
            actions.push(Action::Issue(command));
        }
    }
    about_range(pass, strings, world, column, now, actions);
    let Some(vlan) = plant.vlan(now).filter(|_| now > MANAGEMENT_VLAN) else {
        return;
    };
    if renaming.as_ref().is_none_or(|(n, _)| *n != now) {
        *renaming = Some((now, vlan.name.clone()));
    }
    if let Some((_, name)) = renaming {
        let tip = strings.get("ui.vlan.rename_tip");
        if !column.field(pass, WidgetId("rack.vlan_name", u32::from(now)), name, &tip)
            && *name != vlan.name
        {
            let command = Command::RenameVlan {
                number: now,
                name: name.clone(),
            };
            if game.quote(registry, &command).error.is_none() {
                actions.push(Action::Issue(command));
            } else {
                name.clone_from(&vlan.name);
            }
        }
    }
    let command = Command::DeleteVlan { number: now };
    let error = game.quote(registry, &command).error;
    let tip = match error {
        Some(error) => strings.get(error.key()),
        None => strings.get("ui.vlan.delete_tip"),
    };
    let text = strings.get("ui.vlan.delete");
    if column.button(
        pass,
        WidgetId("rack.vlan_delete", 0),
        &text,
        error.is_none(),
        &tip,
    ) {
        actions.push(Action::Issue(command));
    }
}

/// What a cable between switches carries.
fn about_trunk(
    pass: &mut Pass<'_>,
    strings: &Strings,
    world: &World<'_>,
    column: &mut Column,
    link: u32,
    actions: &mut Vec<Action>,
) {
    let game = world.game;
    let plant = game.plant();
    let Some(cable) = plant.link(link) else {
        return;
    };
    column.gap();
    let Some(trunk) = cable.trunk.clone() else {
        let text = strings.get("ui.vlan.carries_all");
        column.text(pass, &text, theme::TEXT);
        if game.level_of(Skill::Network) == Complexity::Expert {
            let all: std::collections::BTreeSet<u16> = plant
                .vlan_numbers()
                .into_iter()
                .filter(|&n| n != SHARED_VLAN)
                .collect();
            let command = Command::SetTrunk {
                link,
                trunk: Some(Trunk {
                    allowed: all,
                    native: SHARED_VLAN,
                }),
            };
            let tip = strings.get("ui.vlan.limit_tip");
            let text = strings.get("ui.vlan.limit");
            if column.button(pass, WidgetId("rack.trunk", 0), &text, true, &tip) {
                actions.push(Action::Issue(command));
            }
        }
        return;
    };
    let native = label(strings, plant, trunk.native);
    column.text(pass, &strings.with("ui.vlan.native", &native), theme::TEXT);
    let next = next_vlan(plant, trunk.native);
    let mut with = trunk.clone();
    with.native = next;
    let tip = strings.get("ui.vlan.native_tip");
    let text = strings.with("ui.vlan.next", &label(strings, plant, next));
    let command = Command::SetTrunk {
        link,
        trunk: Some(with),
    };
    if column.button(pass, WidgetId("rack.trunk", 1), &text, true, &tip) {
        actions.push(Action::Issue(command));
    }
    for (i, number) in plant
        .vlan_numbers()
        .into_iter()
        .filter(|&n| n != SHARED_VLAN)
        .take(LISTED)
        .enumerate()
    {
        let on = trunk.allowed.contains(&number);
        let text = label(strings, plant, number);
        if column.toggle(pass, WidgetId("rack.trunk_vlan", i as u32), &text, on) {
            let mut with = trunk.clone();
            if on {
                with.allowed.remove(&number);
            } else {
                with.allowed.insert(number);
            }
            actions.push(Action::Issue(Command::SetTrunk {
                link,
                trunk: Some(with),
            }));
        }
    }
    let command = Command::SetTrunk { link, trunk: None };
    let tip = strings.get("ui.vlan.all_tip");
    let text = strings.get("ui.vlan.carry_all");
    if column.button(pass, WidgetId("rack.trunk", 2), &text, true, &tip) {
        actions.push(Action::Issue(command));
    }
}

/// What a switch, router or firewall filters out of attacks, and the holes
/// found in its software.
pub fn about_security(
    pass: &mut Pass<'_>,
    strings: &Strings,
    world: &World<'_>,
    column: &mut Column,
    id: u32,
    actions: &mut Vec<Action>,
) {
    let (registry, game) = (world.registry, world.game);
    let plant = game.plant();
    let Some(spec) = plant.switch_spec(registry, id) else {
        about_server_holes(pass, strings, world, column, id, actions);
        return;
    };
    if let Some(gbps) = spec.filter_gbps {
        let key = if spec.routing.is_some() {
            "ui.security.filters_router"
        } else {
            "ui.security.filters_firewall"
        };
        column.text(pass, &strings.with(key, &gbps.to_string()), theme::TEXT);
        let rules = plant.rules_of(id);
        let key = if opendc_sim::plant::on_guard(&rules) {
            "ui.rules.summary_guarded"
        } else {
            "ui.rules.summary_open"
        };
        let text = strings.with(key, &rules.len().to_string());
        column.text(pass, &text, theme::TEXT_SOFT);
        let tip = strings.get("ui.rules.open_tip");
        let text = strings.get("ui.rules.open_window");
        if column.button(pass, WidgetId("rack.rules", 0), &text, true, &tip) {
            actions.push(Action::Open(crate::hud::Screen::Rules));
        }
    }
    if game.level_of(Skill::Network) == Complexity::Technician {
        return;
    }
    let open = game.business().open_holes(plant, id);
    if open.is_empty() {
        return;
    }
    let days = game
        .business()
        .holes()
        .iter()
        .filter(|h| open.contains(&h.number))
        .map(|h| h.deadline.saturating_sub(game.business().day()))
        .min()
        .unwrap_or(0);
    let text = strings.with("ui.security.holes", &days.to_string());
    column.text(pass, &text, theme::WARNING);
    let command = Command::PatchDevice { gear: id };
    let error = game.quote(registry, &command).error;
    let tip = match error {
        Some(error) => strings.get(error.key()),
        None => strings.get("ui.security.patch_tip"),
    };
    let text = strings.get("ui.security.patch");
    if column.button(
        pass,
        WidgetId("rack.patch", 0),
        &text,
        error.is_none(),
        &tip,
    ) {
        actions.push(Action::Issue(command));
    }
}

/// The holes found in a server's operating system, and the button that
/// patches it, with a restart.
fn about_server_holes(
    pass: &mut Pass<'_>,
    strings: &Strings,
    world: &World<'_>,
    column: &mut Column,
    id: u32,
    actions: &mut Vec<Action>,
) {
    let (registry, game) = (world.registry, world.game);
    if game.level_of(Skill::Network) == Complexity::Technician {
        return;
    }
    let business = game.business();
    let open = business.open_holes(game.plant(), id);
    if !open.is_empty() {
        let days = business
            .holes()
            .iter()
            .filter(|h| open.contains(&h.number))
            .map(|h| h.deadline.saturating_sub(business.day()))
            .min()
            .unwrap_or(0);
        let text = strings.with("ui.security.server_holes", &days.to_string());
        column.text(pass, &text, theme::WARNING);
        let command = Command::PatchDevice { gear: id };
        let error = game.quote(registry, &command).error;
        let tip = match error {
            Some(error) => strings.get(error.key()),
            None => strings.get("ui.security.patch_server_tip"),
        };
        let text = strings.get("ui.security.patch");
        if column.button(
            pass,
            WidgetId("rack.patch", 1),
            &text,
            error.is_none(),
            &tip,
        ) {
            actions.push(Action::Issue(command));
        }
    }
    about_address(pass, strings, world, column, id, actions);
}

/// An address as four numbers.
pub fn dotted(address: u32) -> String {
    let [a, b, c, d] = address.to_be_bytes();
    format!("{a}.{b}.{c}.{d}")
}

/// At the expert level, how a machine gets its address, and buttons to give
/// it one by hand or let its VLAN's pool hand one out.
fn about_address(
    pass: &mut Pass<'_>,
    strings: &Strings,
    world: &World<'_>,
    column: &mut Column,
    id: u32,
    actions: &mut Vec<Action>,
) {
    let (registry, game) = (world.registry, world.game);
    if game.level_of(Skill::Network) != Complexity::Expert {
        return;
    }
    let plant = game.plant();
    let Some(item) = plant.item(id) else {
        return;
    };
    let network = game.network(registry);
    let Some(&vlan) = network.vlan_of.get(&id) else {
        return;
    };
    let Some(range) = plant.range(vlan) else {
        return;
    };
    let text = match item.static_address {
        Some(a) => strings.with("ui.address.static", &dotted(a)),
        None => strings.get("ui.address.dhcp"),
    };
    column.text(pass, &text, theme::TEXT);
    let command = match item.static_address {
        Some(_) => Command::SetStaticAddress {
            gear: id,
            address: None,
        },
        None => {
            // The first address that is neither in the pool nor anyone's.
            let (first, last) = range.hosts();
            let pool = plant.pool(vlan);
            let taken: Vec<u32> = plant.gear().filter_map(|(_, g)| g.static_address).collect();
            let free = (first..=last)
                .find(|a| !taken.contains(a) && pool.is_none_or(|(p, q)| !(p..=q).contains(a)));
            Command::SetStaticAddress {
                gear: id,
                address: free,
            }
        }
    };
    let error = game.quote(registry, &command).error;
    let tip = match error {
        Some(error) => strings.get(error.key()),
        None => strings.get("ui.address.tip"),
    };
    let key = if item.static_address.is_some() {
        "ui.address.to_dhcp"
    } else {
        "ui.address.to_static"
    };
    if column.button(
        pass,
        WidgetId("rack.address", 0),
        &strings.get(key),
        error.is_none(),
        &tip,
    ) {
        actions.push(Action::Issue(command));
    }
}

/// The address block of a VLAN, and buttons to change it.
pub fn about_range(
    pass: &mut Pass<'_>,
    strings: &Strings,
    world: &World<'_>,
    column: &mut Column,
    vlan: u16,
    actions: &mut Vec<Action>,
) {
    use opendc_sim::plant::{LEAST_PREFIX, MOST_PREFIX, Subnet};
    let (registry, game) = (world.registry, world.game);
    let plant = game.plant();
    let level = game.level_of(Skill::Network);
    if level == Complexity::Technician {
        return;
    }
    let now = plant.range(vlan);
    let text = match now {
        Some(r) => {
            let [a, b, c, d] = r.octets();
            strings.with(
                "ui.vlan.range",
                &format!("{a}.{b}.{c}.{d}/{} ({})", r.prefix, r.room()),
            )
        }
        None => strings.get("ui.vlan.range_auto"),
    };
    column.text(pass, &text, theme::TEXT);
    // Smaller and smaller blocks, and round to none.
    let next = match now {
        None => Some(24),
        Some(r) if r.prefix < MOST_PREFIX => Some(r.prefix + 1),
        Some(_) => None,
    }
    .filter(|p| (LEAST_PREFIX..=MOST_PREFIX).contains(p));
    let range = next.map(|p| match now {
        Some(r) if level == Complexity::Expert => Subnet {
            net: r.net & (u32::MAX << (32 - u32::from(p))),
            prefix: p,
        },
        _ => Subnet::of_vlan(vlan, p),
    });
    let command = Command::SetVlanRange { vlan, range };
    let error = game.quote(registry, &command).error;
    let tip = match error {
        Some(error) => strings.get(error.key()),
        None => strings.get("ui.vlan.range_tip"),
    };
    let key = if range.is_some() {
        "ui.vlan.range_smaller"
    } else {
        "ui.vlan.range_none"
    };
    if column.button(
        pass,
        WidgetId("rack.range", 0),
        &strings.get(key),
        error.is_none(),
        &tip,
    ) {
        actions.push(Action::Issue(command));
    }
    // The expert may put the block elsewhere: the second number goes up.
    if level == Complexity::Expert
        && let Some(r) = now
    {
        let moved = Subnet {
            net: r.net.wrapping_add(1 << 16),
            prefix: r.prefix,
        };
        let command = Command::SetVlanRange {
            vlan,
            range: Some(moved),
        };
        let error = game.quote(registry, &command).error;
        let tip = match error {
            Some(error) => strings.get(error.key()),
            None => strings.get("ui.vlan.range_move_tip"),
        };
        let text = strings.get("ui.vlan.range_move");
        if column.button(
            pass,
            WidgetId("rack.range", 1),
            &text,
            error.is_none(),
            &tip,
        ) {
            actions.push(Action::Issue(command));
        }
    }
    // The expert sets how much of the block is handed out by itself.
    if level == Complexity::Expert
        && let Some(r) = now
    {
        let (first, last) = r.hosts();
        let text = match plant.pool(vlan) {
            Some((a, b)) => fill(
                strings,
                "ui.address.pool",
                &[&dotted(a), &dotted(b), &(b - a + 1).to_string()],
            ),
            None => strings.get("ui.address.pool_all"),
        };
        column.text(pass, &text, theme::TEXT);
        // The whole block, then its first half, then a quarter, and round.
        let size = last - first + 1;
        let next = match plant.pool(vlan) {
            None if size >= 4 => Some((first, first + size / 2 - 1)),
            Some((a, b)) if a == first && b - a + 1 > size / 4 && size >= 8 => {
                Some((first, first + size / 4 - 1))
            }
            _ => None,
        };
        let command = Command::SetDhcpPool { vlan, pool: next };
        let error = game.quote(registry, &command).error;
        let tip = match error {
            Some(error) => strings.get(error.key()),
            None => strings.get("ui.address.pool_tip"),
        };
        let key = if next.is_some() {
            "ui.address.pool_smaller"
        } else {
            "ui.address.pool_whole"
        };
        if column.button(
            pass,
            WidgetId("rack.pool", 0),
            &strings.get(key),
            error.is_none(),
            &tip,
        ) {
            actions.push(Action::Issue(command));
        }
    }
}
