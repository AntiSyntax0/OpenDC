//! Pools of servers: making them, filling them and overselling them.

use opendc_data::Id;
use opendc_data::defs::{Media, RaidLevel};
use opendc_sim::business::{Oversell, Pool, Resources};
use opendc_sim::plant::{Fault, Kind, PowerFlow};
use opendc_sim::server::ArrayRole;
use opendc_sim::server::Goods;
use opendc_sim::{Command, MAX_NAME_CHARS};
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::{BUTTON, TALL_ROW, command_button, words};
use crate::catalog::money;
use crate::gear::label;
use crate::hud::column::Column;
use crate::hud::finder;
use crate::hud::servers::{row_colors, tall_row};
use crate::hud::words::{duration, fill, name_of};
use crate::hud::{Action, Hud, World};
use crate::strings::Strings;

const LIST: i32 = 150;
const SERVERS: i32 = 236;
const POOLS: WidgetId = WidgetId("business.pools", 0);
const MEMBERS: WidgetId = WidgetId("business.members", 0);
const SYSTEMS: WidgetId = WidgetId("business.systems", 0);
const STEP: u16 = 25;

#[derive(Default)]
pub struct PoolsState {
    /// The chosen pool. Without one, a new pool is being made.
    pub pool: Option<u32>,
    /// Whether the list of systems is shown, to make a new pool.
    pub(super) adding: bool,
    /// The system picked for a new pool.
    system: Option<Id>,
    /// The chosen server.
    pub server: Option<u32>,
    /// Whether the side shows the chosen server rather than the pool.
    pub(super) about_server: bool,
    /// A pool's name as it is being typed.
    renaming: Option<(u32, String)>,
    /// Where in the list a pool that was just asked for will be.
    expected: Option<usize>,
}

/// The first of `wanted`, `wanted 2` and so on that no pool has.
fn unused_name(pools: &[Pool], wanted: &str) -> String {
    (1_u32..)
        .map(|n| {
            let ending = if n == 1 {
                String::new()
            } else {
                format!(" {n}")
            };
            let room = MAX_NAME_CHARS - ending.len();
            let start: String = wanted.chars().take(room).collect();
            format!("{}{ending}", start.trim_end())
        })
        .find(|name| pools.iter().all(|p| &p.name != name))
        .expect("there are only so many pools")
}

fn used(strings: &Strings, key: &str, taken: u64, room: u64, show: fn(u64) -> String) -> String {
    fill(strings, key, &[&show(taken), &show(room)])
}

/// What a pool or server has sold of what it has.
fn usage(strings: &Strings, taken: Resources, room: Resources) -> Vec<String> {
    let threads = |milli: u64| format!("{}.{}", milli / 1000, milli % 1000 / 100);
    let memory = |mb: u64| words::gigabytes(mb / 1024);
    let mut lines = vec![
        used(
            strings,
            "ui.business.used.cpu",
            taken.cpu_milli,
            room.cpu_milli,
            threads,
        ),
        used(
            strings,
            "ui.business.used.memory",
            taken.memory_mb,
            room.memory_mb,
            memory,
        ),
        used(
            strings,
            "ui.business.used.ssd",
            taken.ssd_gb,
            room.ssd_gb,
            words::gigabytes,
        ),
        used(
            strings,
            "ui.business.used.hdd",
            taken.hdd_gb,
            room.hdd_gb,
            words::gigabytes,
        ),
    ];
    // NVMe space is counted among the solid state space, and again here.
    if room.nvme_gb > 0 {
        lines.push(used(
            strings,
            "ui.business.used.nvme",
            taken.nvme_gb,
            room.nvme_gb,
            words::gigabytes,
        ));
    }
    lines
}

/// One ratio that can be turned up or down: its text, its value and how to
/// set it.
type OversellRow = (&'static str, u16, fn(&mut Oversell, u16));

impl Hud {
    pub(super) fn pools_tab(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let business = world.game.business();
        let state = &mut self.business.pools;
        if let Some(index) = state.expected
            && let Some(pool) = business.pools().get(index)
        {
            state.pool = Some(pool.number);
            state.server = None;
            state.expected = None;
        }
        if state.pool.is_none_or(|n| business.pool(n).is_none()) {
            state.pool = business.pools().first().map(|p| p.number);
        }
        // With no pool there is nothing to look at but the way to make one.
        let adding = state.adding || state.pool.is_none();

        let list = Rect::new(area.x, area.y, LIST, area.h - BUTTON - 2);
        let pools = business.pools();
        let selected = pools
            .iter()
            .position(|p| Some(p.number) == state.pool)
            .filter(|_| !adding);
        let clicked = pass.list(
            POOLS,
            list,
            TALL_ROW,
            pools.len(),
            Some(selected.unwrap_or(usize::MAX)),
            |pass, i, row, _| {
                let pool = &pools[i];
                let count = business
                    .members()
                    .filter(|(_, m)| m.pool == pool.number)
                    .count();
                let system = name_of(world.registry, &pool.system);
                tall_row(
                    pass,
                    row,
                    row_colors(selected == Some(i)),
                    [&pool.name, &count.to_string()],
                    system,
                );
            },
        );
        if let Some(i) = clicked {
            state.pool = Some(pools[i].number);
            state.adding = false;
            state.server = None;
            state.about_server = false;
        }
        let new = Rect::new(area.x, list.bottom() + 2, LIST, BUTTON);
        let label = strings.get("ui.business.new_pool");
        if pass.button(WidgetId("business.new_pool", 0), new, &label, adding, "") {
            state.adding = true;
        }

        let rest = Rect::new(area.x + LIST + 4, area.y, area.w - LIST - 4, area.h);
        if adding {
            self.new_pool(pass, world, rest, actions);
        } else if let Some(number) = state.pool {
            let middle = Rect::new(rest.x, rest.y, SERVERS, rest.h);
            let x = middle.right() + 4;
            let side = Rect::new(x, rest.y, rest.right() - x, rest.h);
            self.pool_servers(pass, world, middle, number, actions);
            self.pool_side(pass, world, side, number, actions);
        }
    }

    fn new_pool(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let state = &mut self.business.pools;
        let systems: Vec<_> = world.registry.os.iter().collect();
        if systems.is_empty() {
            return;
        }
        let mut chosen = systems
            .iter()
            .position(|(id, _)| Some(*id) == state.system.as_ref())
            .unwrap_or(0);
        let column_of_systems = Rect::new(area.x, area.y, SERVERS, area.h);
        let cards: Vec<finder::Card> = systems
            .iter()
            .map(|(_, os)| finder::Card {
                name: os.name.clone(),
                words: os.description.clone(),
                tags: vec![vec![(
                    os.spec.role as i64,
                    words::role(strings, os.spec.role),
                )]],
                keys: Vec::new(),
            })
            .collect();
        let bar = finder::Bar {
            filters: &finder::names(strings, &["role"]),
            sorts: &[
                finder::sort(strings, "listed", finder::By::Given),
                finder::sort(strings, "name", finder::By::Name),
            ],
        };
        let found = finder::find(
            pass,
            strings,
            &mut self.finds,
            "systems",
            "business.systems.find",
            column_of_systems,
            &bar,
            &cards,
        );
        let (shown, list) = (found.shown, found.rest);
        if found.changed {
            pass.scroll_to_top(SYSTEMS);
            let kept = finder::keep(chosen, shown.iter().copied());
            if kept != chosen {
                chosen = kept;
                state.system = Some(systems[kept].0.clone());
            }
        }
        let at = shown.iter().position(|&i| i == chosen);
        let clicked = pass.list(
            SYSTEMS,
            list,
            TALL_ROW,
            shown.len(),
            Some(at.unwrap_or(usize::MAX)),
            |pass, i, row, _| {
                let i = shown[i];
                let os = systems[i].1;
                let fee = words::licence(strings, &os.spec);
                let under = format!("{}  -  {fee}", words::role(strings, os.spec.role));
                tall_row(pass, row, row_colors(i == chosen), [&os.name, ""], &under);
            },
        );
        if shown.is_empty() {
            finder::nothing(pass, strings, list);
        }
        if let Some(i) = clicked.map(|i| shown[i]) {
            state.system = Some(systems[i].0.clone());
        }
        let (id, os) = systems[chosen];
        let x = column_of_systems.right() + 6;
        let mut column = Column::new(Rect::new(x, area.y, area.right() - x, area.h));
        column.text(pass, &os.name, theme::HEADING);
        column.text(pass, &os.description, theme::TEXT_SOFT);
        let from = strings.with("ui.from_mod", world.registry.mod_of(id));
        column.text(pass, &from, theme::TEXT_SOFT);
        column.gap();
        let role = format!("ui.business.role_help.{}", role_key(os.spec.role));
        column.text(pass, &strings.get(&role), theme::TEXT);
        column.gap();
        let minutes = duration(strings, os.spec.install_minutes.into());
        let install = strings.with("ui.business.install_takes", &minutes);
        column.text(pass, &install, theme::TEXT);
        let kept = words::gigabytes(os.spec.memory_gb.into());
        let kept = strings.with("ui.business.keeps_memory", &kept);
        column.text(pass, &kept, theme::TEXT);
        if os.spec.supported {
            column.text(pass, &strings.get("ui.business.supported"), theme::TEXT);
        }
        let tickets = os.spec.ticket_percent;
        if tickets != 100 {
            let (key, by) = if tickets < 100 {
                ("ui.business.fewer_tickets", 100 - tickets)
            } else {
                ("ui.business.more_tickets", tickets - 100)
            };
            column.text(pass, &strings.with(key, &by.to_string()), theme::TEXT);
        }
        if os.spec.memory_percent > 100 {
            let more = (os.spec.memory_percent - 100).to_string();
            let text = strings.with("ui.business.shares_memory", &more);
            column.text(pass, &text, theme::TEXT);
        }
        let raid = words::raid_levels(&os.spec.software_raid);
        let text = if raid.is_empty() {
            strings.get("ui.business.no_software_raid")
        } else {
            strings.with("ui.business.software_raid", &raid)
        };
        column.text(pass, &text, theme::TEXT);
        column.gap();
        let fee = words::licence(strings, &os.spec);
        column.text(pass, &fee, theme::MONEY);
        if os.spec.licence_min > 1 {
            let least = os.spec.licence_min.to_string();
            let text = strings.with("ui.business.licence_min", &least);
            column.text(pass, &text, theme::TEXT_SOFT);
        }
        column.gap();
        let command = Command::CreatePool {
            name: unused_name(world.game.business().pools(), &os.name),
            system: id.clone(),
        };
        let rect = Rect::new(column.area.x, column.y, column.area.w, BUTTON);
        let label = strings.get("ui.business.create_pool");
        let before = actions.len();
        command_button(
            pass,
            strings,
            world,
            (WidgetId("business.create_pool", 0), rect),
            &label,
            command,
            actions,
        );
        if actions.len() > before {
            state.adding = false;
            // The new pool is the one to look at, once the game has made it.
            state.expected = Some(world.game.business().pools().len());
        }
    }

    /// Every server there is, those of the pool first.
    fn pool_servers(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        pool: u32,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let business = world.game.business();
        let plant = world.game.plant();
        let state = &mut self.business.pools;
        let mut servers: Vec<(u32, bool)> = plant
            .gear()
            .filter(|(_, g)| matches!(g.kind, Kind::Server { .. }))
            .map(|(id, _)| (id, business.member(id).is_some_and(|m| m.pool == pool)))
            .collect();
        servers.sort_by_key(|&(id, here)| (!here, id));
        if servers.is_empty() {
            let mut column = Column::new(area);
            column.text(
                pass,
                &strings.get("ui.business.no_servers"),
                theme::TEXT_SOFT,
            );
            return;
        }
        if state
            .server
            .is_none_or(|s| servers.iter().all(|&(id, _)| id != s))
        {
            state.server = servers.first().map(|&(id, _)| id);
        }
        let chosen = state.server;
        let selected = servers.iter().position(|&(id, _)| Some(id) == chosen);
        let list = Rect::new(area.x, area.y, area.w, area.h - BUTTON - 2);
        let online = world.game.network(world.registry).online;
        let power = world.game.power_flow(world.registry);
        let clicked = pass.list(
            MEMBERS,
            list,
            TALL_ROW,
            servers.len(),
            selected.or(Some(usize::MAX)),
            |pass, i, row, _| {
                let (id, here) = servers[i];
                let Some(gear) = plant.item(id) else {
                    return;
                };
                let picked = Some(id) == chosen;
                let (right, under, warn): (String, String, bool) = match business.member(id) {
                    Some(m) if here => {
                        let clients = business.hosted(id).count().to_string();
                        let mut right = strings.with("ui.business.on_it", &clients);
                        if m.nodes > 1 {
                            let values = [&m.wired.to_string(), &m.nodes.to_string()];
                            let cabled = fill(
                                strings,
                                "ui.business.nodes_cabled",
                                &values.map(String::as_str),
                            );
                            right = format!("{cabled}, {right}");
                        }
                        if business.faults_on(id).any(|(_, f)| !f.swapped) {
                            (right, strings.get("ui.business.has_dead_drive"), true)
                        } else if business.broken(id) && business.faults_on(id).next().is_none() {
                            (right, strings.get("ui.business.cloning"), true)
                        } else if !online.contains_key(&id) {
                            (right, offline_reason(strings, world, &power, id), true)
                        } else if m.install_left > 0 {
                            let left = duration(strings, m.install_left.into());
                            let text = strings.with("ui.business.installing", &left);
                            (right, text, false)
                        } else if let Some(load) = business.traffic().hosts.get(&id) {
                            let text = fill(
                                strings,
                                "ui.business.load",
                                &[
                                    &load.cpu.to_string(),
                                    &load.memory.to_string(),
                                    &load.peak_cpu.to_string(),
                                ],
                            );
                            (right, text, load.overloaded())
                        } else {
                            (right, strings.get("ui.business.ready"), false)
                        }
                    }
                    Some(m) => {
                        let other = business.pool(m.pool).map_or("?", |p| p.name.as_str());
                        let text = strings.with("ui.business.in_pool", other);
                        (String::new(), text, false)
                    }
                    None => (String::new(), strings.get("ui.business.free_server"), false),
                };
                let mut colors = row_colors(picked);
                if here && !picked {
                    colors[0] = theme::MONEY;
                }
                if warn && !picked {
                    colors[1] = theme::WARNING;
                }
                let name = label(strings, gear);
                tall_row(pass, row, colors, [&name, &right], &under);
            },
        );
        if let Some(i) = clicked {
            state.server = Some(servers[i].0);
            state.about_server = true;
        }
        let Some(server) = state.server else {
            return;
        };
        let here = business.member(server).is_some_and(|m| m.pool == pool);
        let (key, target) = if here {
            ("ui.business.take_out", None)
        } else {
            ("ui.business.add_server", Some(pool))
        };
        let rect = Rect::new(area.x, list.bottom() + 2, area.w, BUTTON);
        command_button(
            pass,
            strings,
            world,
            (WidgetId("business.assign", 0), rect),
            &strings.get(key),
            Command::AssignServer {
                gear: server,
                pool: target,
            },
            actions,
        );
    }

    fn pool_side(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        number: u32,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let business = world.game.business();
        let Some(pool) = business.pool(number) else {
            return;
        };
        let Some(os) = world.registry.os.get(&pool.system) else {
            return;
        };
        let mut column = Column::new(area);
        // What is typed is kept until the field is left.
        let renaming = &mut self.business.pools.renaming;
        if renaming.as_ref().is_none_or(|(n, _)| *n != number) {
            *renaming = Some((number, pool.name.clone()));
        }
        if let Some((_, name)) = renaming {
            let tip = strings.get("ui.business.rename_pool");
            let id = WidgetId("business.pool_name", number);
            if !column.field(pass, id, name, &tip) && *name != pool.name {
                let command = Command::RenamePool {
                    pool: number,
                    name: name.clone(),
                };
                if super::refusal(world, &command).is_none() {
                    actions.push(Action::Issue(command));
                } else {
                    name.clone_from(&pool.name);
                }
            }
        }
        column.text(pass, &words::role(strings, os.spec.role), theme::TEXT_SOFT);
        column.gap();

        column.text(pass, &words::licence(strings, &os.spec), theme::TEXT_SOFT);
        column.gap();

        // The server that is picked, if it is one of the pool's.
        let server = self.business.pools.server;
        let here = server
            .filter(|_| self.business.pools.about_server)
            .filter(|&s| business.member(s).is_some_and(|m| m.pool == number));
        if let Some(server) = here
            && let Some(m) = business.member(server)
        {
            let back = strings.get("ui.business.back_to_pool");
            let id = WidgetId("business.back_to_pool", 0);
            let foot = Rect::new(area.x, area.bottom() - BUTTON, area.w, BUTTON);
            if pass.button(id, foot, &back, false, "") {
                self.business.pools.about_server = false;
            }
            let mut column =
                Column::new(Rect::new(area.x, column.y, area.w, foot.y - column.y - 2));
            let has = fill(
                strings,
                "ui.business.server_has",
                &[
                    &m.cores.to_string(),
                    &m.threads.to_string(),
                    &words::gigabytes(m.memory_gb.into()),
                    &words::gigabytes(m.ssd_gb.into()),
                    &words::gigabytes(m.hdd_gb.into()),
                ],
            );
            column.text(pass, &has, theme::TEXT);
            if m.ai > 0 {
                let ai = strings.with("ui.business.server_ai", &m.ai.to_string());
                column.text(pass, &ai, theme::TEXT);
            }
            let fee = business.licence_fee(world.registry, server);
            if fee > opendc_sim::Money::ZERO {
                let text = strings.with("ui.business.licence_here", &money(fee));
                column.text(pass, &text, theme::TEXT);
            }
            if !world
                .game
                .network(world.registry)
                .online
                .contains_key(&server)
            {
                let power = world.game.power_flow(world.registry);
                let why = offline_reason(strings, world, &power, server);
                column.text(pass, &why, theme::WARNING);
            }
            column.gap();
            server_disks(pass, strings, world, &mut column, server, actions);
            return;
        }
        storage_choice(pass, strings, world, &mut column, pool, actions);
        if os.spec.role == opendc_data::defs::Role::BareMetal {
            column.text(pass, &strings.get("ui.business.whole_servers"), theme::TEXT);
            return;
        }

        let (room, taken) = business.pool_figures(world.registry, world.game.plant(), number);
        column.text(pass, &strings.get("ui.business.sold_of"), theme::HEADING);
        for line in usage(strings, taken, room) {
            column.text(pass, &line, theme::TEXT);
        }
        column.gap();
        column.text(pass, &strings.get("ui.business.oversell"), theme::HEADING);
        let now = pool.oversell;
        let rows: [OversellRow; 3] = [
            ("cpu", now.cpu, |o, v| o.cpu = v),
            ("memory", now.memory, |o, v| o.memory = v),
            ("disk", now.disk, |o, v| o.disk = v),
        ];
        for (i, (key, value, set)) in rows.into_iter().enumerate() {
            let y = column.y;
            let name = strings.get(&format!("ui.business.oversell.{key}"));
            pass.text(area.x + 2, y + 4, &name, theme::TEXT);
            let shown = format!("{value}%");
            let x = area.right() - 60 - pass.font().width(&shown) / 2;
            pass.text(x.max(area.x + 40), y + 4, &shown, theme::TEXT);
            for (j, (sign, next)) in [("-", value.saturating_sub(STEP)), ("+", value + STEP)]
                .into_iter()
                .enumerate()
            {
                let x = if j == 0 {
                    area.right() - 100
                } else {
                    area.right() - 18
                };
                let mut oversell = now;
                set(&mut oversell, next);
                command_button(
                    pass,
                    strings,
                    world,
                    (
                        WidgetId("business.oversell", (i * 2 + j) as u32),
                        Rect::new(x, y, 18, BUTTON),
                    ),
                    sign,
                    Command::SetOversell {
                        pool: number,
                        oversell,
                    },
                    actions,
                );
            }
            column.y += BUTTON + 2;
        }
        column.text(
            pass,
            &strings.get("ui.business.oversell_help"),
            theme::TEXT_SOFT,
        );

        let rect = Rect::new(area.x, area.bottom() - BUTTON, area.w, BUTTON);
        command_button(
            pass,
            strings,
            world,
            (WidgetId("business.delete_pool", 0), rect),
            &strings.get("ui.business.delete_pool"),
            Command::DeletePool { pool: number },
            actions,
        );
    }
}

/// How the drives of a pool's servers are to be joined.
fn storage_choice(
    pass: &mut Pass<'_>,
    strings: &Strings,
    world: &World<'_>,
    column: &mut Column,
    pool: &Pool,
    actions: &mut Vec<Action>,
) {
    const LEVELS: [Option<RaidLevel>; 6] = [
        None,
        Some(RaidLevel::Raid0),
        Some(RaidLevel::Raid1),
        Some(RaidLevel::Raid5),
        Some(RaidLevel::Raid6),
        Some(RaidLevel::Raid10),
    ];
    let area = column.area;
    let at = LEVELS.iter().position(|&l| l == pool.raid).unwrap_or(0);
    let name = match pool.raid {
        Some(level) => words::raid_levels(&[level]),
        None => strings.get("ui.business.raid_none"),
    };
    let y = column.y;
    pass.text(area.x + 2, y + 4, &name, theme::HEADING);
    for (j, (sign, step)) in [("<", LEVELS.len() - 1), (">", 1)].into_iter().enumerate() {
        let x = area.right() - 38 + j as i32 * 20;
        command_button(
            pass,
            strings,
            world,
            (
                WidgetId("business.raid", j as u32),
                Rect::new(x, y, 18, BUTTON),
            ),
            sign,
            Command::SetPoolStorage {
                pool: pool.number,
                raid: LEVELS[(at + step) % LEVELS.len()],
                hot_spare: pool.hot_spare,
            },
            actions,
        );
    }
    column.y += BUTTON + 1;
    let spare = strings.get("ui.business.hot_spare");
    let tip = strings.get("ui.business.hot_spare_help");
    if pool.raid.is_some_and(|r| r != RaidLevel::Raid0) {
        let id = WidgetId("business.hot_spare", 0);
        if column.button(pass, id, &spare_label(&spare, pool.hot_spare), true, &tip) {
            actions.push(Action::Issue(Command::SetPoolStorage {
                pool: pool.number,
                raid: pool.raid,
                hot_spare: !pool.hot_spare,
            }));
        }
    }
    let help = match pool.raid {
        None => "ui.business.raid_help.none",
        Some(RaidLevel::Raid0) => "ui.business.raid_help.raid0",
        Some(RaidLevel::Raid1) => "ui.business.raid_help.raid1",
        Some(RaidLevel::Raid5) => "ui.business.raid_help.raid5",
        Some(RaidLevel::Raid6) => "ui.business.raid_help.raid6",
        Some(RaidLevel::Raid10) => "ui.business.raid_help.raid10",
    };
    column.text(pass, &strings.get(help), theme::TEXT_SOFT);
    column.gap();
}

fn spare_label(name: &str, on: bool) -> String {
    format!("{name}: {}", if on { "[x]" } else { "[ ]" })
}

/// A server's arrays and its dead drives.
fn server_disks(
    pass: &mut Pass<'_>,
    strings: &Strings,
    world: &World<'_>,
    column: &mut Column,
    server: u32,
    actions: &mut Vec<Action>,
) {
    let business = world.game.business();
    let wanted = business
        .member(server)
        .and_then(|m| business.pool(m.pool))
        .and_then(|p| p.raid);
    for group in business.arrays(world.registry, world.game.plant(), server) {
        let media = strings.get(match group.media {
            Media::Hdd => "ui.business.media.hdd",
            Media::Ssd if group.nvme => "ui.business.media.nvme",
            Media::Ssd => "ui.business.media.ssd",
        });
        let how = match group.level {
            Some(level) => {
                let by = strings.get(if group.hardware {
                    "ui.business.by_card"
                } else {
                    "ui.business.by_system"
                });
                format!("{} {by}", words::raid_levels(&[level]))
            }
            None => strings.get("ui.business.raid_none"),
        };
        let mut line = fill(
            strings,
            "ui.business.array",
            &[
                &group.drives.len().to_string(),
                &media,
                &how,
                &words::gigabytes(group.usable_gb),
            ],
        );
        if group.role == ArrayRole::Backup {
            line = strings.with("ui.arrays.line_backups", &line);
        }
        column.text(pass, &line, theme::TEXT);
        let asked = match group.chosen {
            Some(n) => match world.game.plant().item(server).map(|g| &g.kind) {
                Some(Kind::Server { design, .. }) => design.arrays.get(n).and_then(|a| a.raid),
                _ => None,
            },
            None => wanted,
        };
        if asked.is_some() && group.level != asked {
            let text = strings.get("ui.business.raid_not_here");
            column.text(pass, &text, theme::WARNING);
        }
    }
    if let Some(member) = business.member(server)
        && business.keeps_backups_apart(server)
    {
        for (solid, room) in [(false, member.backup_hdd_gb), (true, member.backup_ssd_gb)] {
            if room > 0 {
                let used = business.backups_on(server, solid);
                let line = crate::hud::arrays::backup_space(strings, used, room.into());
                column.text(pass, &line, theme::TEXT);
            }
        }
    }
    let text = strings.get("ui.arrays.button");
    let tip = strings.get("ui.arrays.button_tip");
    if column.button(pass, WidgetId("business.arrays", 0), &text, true, &tip) {
        actions.push(Action::ShowArrays(Some(server)));
    }
    let drives = world.game.plant().drives_in(world.registry, server);
    if !drives.is_empty() {
        let text = strings.get("ui.drives.button");
        let tip = strings.get("ui.drives.button_tip");
        if column.button(pass, WidgetId("business.drives", 0), &text, true, &tip) {
            actions.push(Action::ShowDrives(Some(server)));
        }
    }
    for (_, _, change) in business.replacements().filter(|&(g, ..)| g == server) {
        let text = super::super::drives::progress(strings, change);
        column.text(pass, &text, theme::WARNING);
    }
    let mut offered = Vec::new();
    for (slot, fault) in business.faults_on(server) {
        column.gap();
        let drive = name_of(world.registry, &fault.part);
        let text = strings.with("ui.business.drive_dead", drive);
        column.text(pass, &text, theme::WARNING);
        let state = if fault.queued {
            strings.get("ui.business.drive.queued")
        } else if let Some(left) = fault.rebuild.filter(|&m| m > 0) {
            let to_go = duration(strings, left.into());
            match business.rebuild_percent(world.registry, world.game.plant(), server, slot) {
                Some(done) => fill(
                    strings,
                    "ui.business.drive.rebuilding_percent",
                    &[&done.to_string(), &to_go],
                ),
                None => strings.with("ui.business.drive.rebuilding", &to_go),
            }
        } else if fault.swapped {
            continue;
        } else if fault.covered {
            strings.get("ui.business.drive.covered")
        } else {
            strings.get("ui.business.drive.waiting")
        };
        column.text(pass, &state, theme::TEXT);
        if fault.rebuild.is_some_and(|m| m > 0) && !fault.stops_the_server() {
            let text = strings.get("ui.business.drive.rebuild_cost");
            column.text(pass, &text, theme::WARNING);
        }
        if !fault.queued && !fault.swapped && !offered.contains(&fault.part) {
            offered.push(fault.part.clone());
        }
    }
    for (i, part) in offered.into_iter().enumerate() {
        let price = world
            .registry
            .listing(&part)
            .map_or_else(opendc_sim::Money::default, |l| {
                let list = opendc_sim::Money::from_units(l.price);
                world.game.shop().charged(list)
            });
        let on_way = world
            .game
            .shop()
            .orders()
            .iter()
            .flat_map(|o| &o.lines)
            .any(|l| matches!(&l.goods, Goods::Part { part: p, .. } if *p == part));
        if on_way {
            let text = strings.get("ui.business.spare_coming");
            column.text(pass, &text, theme::TEXT);
            continue;
        }
        let command = Command::OrderParts {
            part,
            length_m: 0,
            count: 1,
        };
        let error = super::refusal(world, &command);
        let label = strings.with("ui.business.order_spare", &money(price));
        let tip = error.map_or_else(String::new, |e| strings.get(e.key()));
        let id = WidgetId("business.order_spare", i as u32);
        if column.button(pass, id, &label, error.is_none(), &tip) {
            actions.push(Action::Issue(command));
        }
    }
}

/// Why a server has no way to the internet, in words.
pub fn offline_reason(
    strings: &Strings,
    world: &World<'_>,
    power: &PowerFlow,
    gear: u32,
) -> String {
    let plant = world.game.plant();
    let why = plant.why_offline(world.registry, world.game.campus(), power, gear);
    let name = match why.fault {
        Fault::NotInstalled => "not_installed",
        Fault::NoPower => "no_power",
        Fault::NoCable => "no_cable",
        Fault::CableWaiting => "cable_waiting",
        Fault::DeadCable => "dead_cable",
        Fault::WrongCable => "wrong_cable",
        Fault::NoSwitch => "no_switch",
        Fault::NoUplink => "no_uplink",
        Fault::NoService => "no_service",
        Fault::NoRouter => "no_router",
        Fault::Hung => "hung",
        Fault::Repairs => "repairs",
        Fault::Restarting => "restarting",
        Fault::Loop => "loop",
        Fault::Settling => "settling",
        Fault::WrongVlan => "wrong_vlan",
        Fault::VlanBlocked => "vlan_blocked",
        Fault::NoAddress => "no_address",
        Fault::AddressClash => "address_clash",
        Fault::TakingOver => "taking_over",
        Fault::NotPaired => "not_paired",
        Fault::RuleDenied => "rule_denied",
        Fault::PoolFull => "pool_full",
        Fault::BadAddress => "bad_address",
    };
    match plant.item(why.at).filter(|_| why.at != gear) {
        Some(other) => {
            let what = strings.get(&format!("ui.business.fault_at.{name}"));
            fill(
                strings,
                "ui.business.offline_at",
                &[&label(strings, other), &what],
            )
        }
        None => {
            let what = strings.get(&format!("ui.business.fault.{name}"));
            strings.with("ui.business.offline", &what)
        }
    }
}

fn role_key(role: opendc_data::defs::Role) -> &'static str {
    use opendc_data::defs::Role;
    match role {
        Role::BareMetal => "bare_metal",
        Role::Hypervisor => "hypervisor",
        Role::Storage => "storage",
        Role::Web => "web",
        Role::Game => "game",
        Role::Mail => "mail",
        Role::Cloud => "cloud",
        Role::Database => "database",
    }
}
