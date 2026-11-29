//! The job board, bids, and the contracts under way.

use opendc_data::defs::ContractKind;
use opendc_render::Rgba;
use opendc_sim::business::{
    BID_RANGE, BID_STEP, Contract, ContractState, EARLY_BONUS, Job, LATE_HOURS,
    LATE_PERCENT_AN_HOUR, Offer, Source, product_of,
};
use opendc_sim::{Command, Money};
use opendc_ui::{Font, Pass, Rect, WidgetId, theme};

use super::{BUTTON, TALL_ROW, command_button, words};
use crate::catalog::money;
use crate::gear::label_of;
use crate::hud::column::Column;
use crate::hud::finder;
use crate::hud::servers::{row_colors, tall_row};
use crate::hud::words::{duration, fill, name_of};
use crate::hud::{Action, Hud, World, text_area, wrapped};
use crate::strings::Strings;

const LIST: i32 = 270;
const OFFERS: WidgetId = WidgetId("business.offers", 0);
const HELD: WidgetId = WidgetId("business.held", 0);
const ABOUT: WidgetId = WidgetId("business.job", 0);
const DAY: u64 = 24 * 60;

#[derive(Default)]
pub struct ContractsState {
    /// Whether the player's own contracts are shown, and not the board.
    pub mine: bool,
    /// The chosen offer and contract, by number.
    pub offer: Option<u32>,
    pub contract: Option<u32>,
    /// What is set for taking the chosen offer.
    pool: Option<u32>,
    backup: bool,
    percent: u16,
    /// The contract to be walked away from, once asked twice.
    ending: Option<u32>,
}

type Lines = Vec<(String, Rgba)>;

fn count(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

fn job_name<'a>(world: &'a World<'_>, job: &'a Job) -> &'a str {
    name_of(world.registry, &job.template)
}

/// What a job pays, in a few characters.
fn pay(strings: &Strings, job: &Job) -> String {
    if job.kind == ContractKind::Batch {
        money(job.pay)
    } else {
        strings.with("ui.contracts.a_month", &money(job.pay))
    }
}

/// The name of a kind of job.
fn kind_name(strings: &Strings, kind: ContractKind) -> String {
    strings.get(match kind {
        ContractKind::Hosting => "ui.contracts.kind.hosting",
        ContractKind::Batch => "ui.contracts.kind.batch",
        ContractKind::Storage => "ui.contracts.kind.storage",
    })
}

/// What a job is searched, filtered and sorted by. `from` is where it came
/// from, for one that is on offer.
fn card(world: &World<'_>, strings: &Strings, job: &Job, from: Option<Source>) -> finder::Card {
    let mut tags = vec![vec![(job.kind as i64, kind_name(strings, job.kind))]];
    if let Some(from) = from {
        let (place, key) = if from == Source::Board {
            (1, "ui.find.from.board")
        } else {
            (0, "ui.find.from.brought")
        };
        tags.push(vec![(place, strings.get(key))]);
    }
    finder::Card {
        name: job_name(world, job).to_owned(),
        words: format!("{} {}", job.client, shape(strings, job)),
        tags,
        keys: vec![job.pay.cents()],
    }
}

fn job_orders(strings: &Strings) -> [(String, finder::By); 3] {
    [
        finder::sort(strings, "listed", finder::By::Given),
        finder::sort(strings, "name", finder::By::Name),
        finder::sort(strings, "best_pay", finder::By::High(0)),
    ]
}

/// What a job is, on one line.
fn shape(strings: &Strings, job: &Job) -> String {
    let kind = kind_name(strings, job.kind);
    if job.kind == ContractKind::Batch {
        let due = duration(strings, u64::from(job.hours) * 60);
        fill(
            strings,
            "ui.contracts.shape_batch",
            &[&kind, &count(job.work), &due],
        )
    } else {
        fill(
            strings,
            "ui.contracts.shape",
            &[&kind, &job.units.to_string(), &job.months.to_string()],
        )
    }
}

/// How a client and the company know each other.
fn history(world: &World<'_>, strings: &Strings, client: &str) -> String {
    let Some(account) = world.game.business().account(client) else {
        return strings.get("ui.contracts.new_client");
    };
    let regard = strings.get(match account.regard {
        700.. => "ui.contracts.regard.high",
        500..700 => "ui.contracts.regard.fair",
        300..500 => "ui.contracts.regard.low",
        _ => "ui.contracts.regard.poor",
    });
    fill(
        strings,
        "ui.contracts.known",
        &[
            &account.completed.to_string(),
            &account.failed.to_string(),
            &regard,
        ],
    )
}

/// What a job asks for and what comes with it.
fn terms(world: &World<'_>, strings: &Strings, job: &Job) -> Vec<(String, bool)> {
    let mut lines = Vec::new();
    let Some(entry) = world.registry.contract.get(&job.template) else {
        return lines;
    };
    let spec = &entry.spec;
    let role = words::role(strings, spec.role);
    let key = if spec.supported_os {
        "ui.contracts.pool_supported"
    } else {
        "ui.contracts.pool_needed"
    };
    lines.push((strings.with(key, &role), false));
    if job.kind == ContractKind::Batch {
        lines.push((strings.with("ui.contracts.work", &count(job.work)), false));
        let memory = words::gigabytes(spec.memory_gb.into());
        lines.push((strings.with("ui.contracts.memory", &memory), false));
        let bonus = fill(
            strings,
            "ui.contracts.early",
            &[
                &EARLY_BONUS[1].1.to_string(),
                &EARLY_BONUS[1].0.to_string(),
                &EARLY_BONUS[0].1.to_string(),
                &EARLY_BONUS[0].0.to_string(),
            ],
        );
        lines.push((bonus, false));
        let late = fill(
            strings,
            "ui.contracts.late_rule",
            &[&LATE_PERCENT_AN_HOUR.to_string(), &LATE_HOURS.to_string()],
        );
        lines.push((late, false));
        return lines;
    }
    let product = product_of(spec.role, spec.service.as_ref());
    let each = words::size(strings, product, &job.size);
    lines.push((
        fill(
            strings,
            "ui.contracts.units",
            &[&job.units.to_string(), &each],
        ),
        false,
    ));
    if let Some(sla) = job.sla.as_ref().and_then(|s| world.registry.sla.get(s)) {
        lines.push((strings.with("ui.contracts.sla", &sla.name), false));
        lines.push((sla.description.clone(), false));
        for step in &sla.spec.credits {
            let key = if step.over == 1 {
                "ui.contracts.credit_first"
            } else {
                "ui.contracts.credit"
            };
            let text = if step.over == 1 {
                strings.with(key, &step.percent.to_string())
            } else {
                fill(
                    strings,
                    key,
                    &[&step.over.to_string(), &step.percent.to_string()],
                )
            };
            lines.push((text, false));
        }
    }
    if spec.backup_required {
        lines.push((strings.get("ui.contracts.must_back_up"), true));
    }
    lines
}

fn offer_lines(world: &World<'_>, strings: &Strings, offer: &Offer) -> Vec<(String, bool)> {
    let business = world.game.business();
    let job = &offer.job;
    let mut lines = vec![(strings.with("ui.contracts.from", &job.client), false)];
    lines.push((history(world, strings, &job.client), false));
    match offer.source {
        Source::Board => {}
        Source::Direct => lines.push((strings.get("ui.contracts.direct"), false)),
        Source::Renewal(_) => {
            let months = job.months.to_string();
            lines.push((strings.with("ui.contracts.renewal", &months), false));
        }
    }
    let key = match (offer.biddable, job.kind) {
        (true, ContractKind::Batch) => "ui.contracts.guide_once",
        (true, _) => "ui.contracts.guide_monthly",
        (false, ContractKind::Batch) => "ui.contracts.pays_once",
        (false, _) => "ui.contracts.pays_monthly",
    };
    lines.push((strings.with(key, &money(job.pay)), false));
    if job.kind != ContractKind::Batch && !matches!(offer.source, Source::Renewal(_)) {
        let start = world
            .registry
            .contract
            .get(&job.template)
            .map_or(0, |t| t.spec.start_days);
        lines.push((
            fill(
                strings,
                "ui.contracts.term",
                &[&job.months.to_string(), &start.to_string()],
            ),
            false,
        ));
    }
    lines.extend(terms(world, strings, job));
    if offer.bid.is_none() {
        let days = offer.expires_day.saturating_sub(business.day()).max(1);
        lines.push((
            strings.with("ui.contracts.stands", &days.to_string()),
            false,
        ));
    }
    if let Some(entry) = world.registry.contract.get(&job.template) {
        lines.push((entry.description.clone(), false));
    }
    lines
}

/// Where a contract stands, in a few words, and whether it needs a look.
pub fn standing(world: &World<'_>, strings: &Strings, contract: &Contract) -> (String, bool) {
    let business = world.game.business();
    if contract.job.kind == ContractKind::Batch {
        let percent = contract.done * 100 / contract.job.work.max(1);
        let late = world.game.tick() > contract.due;
        let key = if late {
            "ui.contracts.state.late"
        } else if at_risk(world, contract) {
            "ui.contracts.state.at_risk"
        } else {
            "ui.contracts.state.working"
        };
        let warn = late || at_risk(world, contract);
        return (strings.with(key, &percent.to_string()), warn);
    }
    match contract.state {
        ContractState::Setup => {
            let placed = contract.placed();
            let all = contract.places.len();
            if placed < all {
                let text = fill(
                    strings,
                    "ui.contracts.state.no_room",
                    &[&placed.to_string(), &all.to_string()],
                );
                (text, true)
            } else {
                (strings.get("ui.contracts.state.setup"), false)
            }
        }
        ContractState::Active if contract.down_now > 0 => {
            let down = contract.down_now.to_string();
            (strings.with("ui.contracts.state.down", &down), true)
        }
        ContractState::Active => {
            let days = contract.ends_day.saturating_sub(business.day()).to_string();
            (strings.with("ui.contracts.state.running", &days), false)
        }
    }
}

/// How many more minutes batch work needs at its pace so far, which takes in
/// the busy hours and the quiet ones. There is none to go by at first, and no
/// end in sight for work that has not moved.
fn minutes_needed(world: &World<'_>, contract: &Contract) -> Option<u64> {
    let elapsed = world.game.tick().saturating_sub(contract.taken);
    if elapsed < 120 {
        return None;
    }
    let left = contract.job.work.saturating_sub(contract.done);
    Some(
        left.saturating_mul(elapsed)
            .checked_div(contract.done)
            .unwrap_or(u64::MAX),
    )
}

/// Whether batch work going on as it has would miss its deadline.
pub fn at_risk(world: &World<'_>, contract: &Contract) -> bool {
    let left = contract.due.saturating_sub(world.game.tick());
    minutes_needed(world, contract).is_some_and(|needed| needed > left)
}

fn contract_lines(world: &World<'_>, strings: &Strings, c: &Contract) -> Vec<(String, bool)> {
    let business = world.game.business();
    let job = &c.job;
    let now = world.game.tick();
    let mut lines = vec![(strings.with("ui.contracts.from", &job.client), false)];
    lines.push((history(world, strings, &job.client), false));
    let (stands, warn) = standing(world, strings, c);
    let mut letters = stands.chars();
    let stands = letters
        .next()
        .map(|first| first.to_uppercase().chain(letters).collect())
        .unwrap_or_default();
    lines.push((stands, warn));
    let key = if job.kind == ContractKind::Batch {
        "ui.contracts.pays_once"
    } else {
        "ui.contracts.pays_monthly"
    };
    lines.push((strings.with(key, &money(job.pay)), false));
    let pool = business.pool(c.pool).map_or("?", |p| p.name.as_str());
    lines.push((strings.with("ui.contracts.in_pool", pool), false));
    if job.kind == ContractKind::Batch {
        lines.push((
            fill(
                strings,
                "ui.contracts.done",
                &[&count(c.done), &count(job.work)],
            ),
            false,
        ));
        lines.push((
            strings.with("ui.contracts.last_hour", &count(c.last_hour)),
            c.last_hour == 0 && now >= c.taken + 120,
        ));
        if now <= c.due {
            let due = duration(strings, c.due - now);
            lines.push((strings.with("ui.contracts.due_in", &due), false));
        } else {
            let late = duration(strings, now - c.due);
            lines.push((strings.with("ui.contracts.late_by", &late), true));
        }
        if c.done > 0
            && let Some(needed) = minutes_needed(world, c)
        {
            let eta = duration(strings, needed);
            let risk = at_risk(world, c);
            lines.push((strings.with("ui.contracts.eta", &eta), risk));
        }
    } else {
        match c.state {
            ContractState::Setup => {
                let start = world
                    .registry
                    .contract
                    .get(&job.template)
                    .map_or(0, |t| u32::from(t.spec.start_days));
                let left = (c.accepted_day + start).saturating_sub(business.day());
                lines.push((
                    strings.with("ui.contracts.start_within", &left.to_string()),
                    true,
                ));
            }
            ContractState::Active => {
                if let Some(sla) = job.sla.as_ref().and_then(|s| world.registry.sla.get(s)) {
                    let allowed = 30 * DAY * u64::from(10_000 - sla.spec.uptime_bp) / 10_000;
                    let text = fill(
                        strings,
                        "ui.contracts.downtime",
                        &[
                            &duration(strings, c.downtime()),
                            &duration(strings, allowed),
                        ],
                    );
                    lines.push((text, c.downtime() * 2 > allowed));
                }
                let left = (c.period_day + 30).saturating_sub(business.day()).max(1);
                lines.push((
                    strings.with("ui.contracts.period", &left.to_string()),
                    false,
                ));
            }
        }
        if c.slow_hours > 0 {
            let hours = c.slow_hours.to_string();
            lines.push((strings.with("ui.contracts.slow_hours", &hours), true));
        }
        // Where its units are, counted by server.
        let mut servers: Vec<(u32, u32)> = Vec::new();
        for host in c.places.iter().filter_map(|u| u.host) {
            match servers.iter_mut().find(|s| s.0 == host) {
                Some(entry) => entry.1 += 1,
                None => servers.push((host, 1)),
            }
        }
        servers.sort_unstable();
        for (host, units) in servers {
            let name = label_of(strings, world.game, host);
            let text = fill(strings, "ui.contracts.on", &[&name, &units.to_string()]);
            lines.push((text, false));
        }
        if c.backup {
            let copied = c.places.iter().filter(|u| u.backup.is_some()).count();
            let text = fill(
                strings,
                "ui.contracts.copies",
                &[&copied.to_string(), &c.places.len().to_string()],
            );
            lines.push((text, copied < c.places.len()));
        }
    }
    lines.extend(terms(world, strings, job));
    lines
}

fn rows(pass: &Pass<'_>, area: Rect, name: &str, lines: Vec<(String, bool)>) -> Lines {
    let mut rows = Vec::new();
    wrapped(pass, area, name, theme::HEADING, &mut rows);
    for (line, warn) in lines {
        let color = if warn { theme::WARNING } else { theme::TEXT };
        wrapped(pass, area, &line, color, &mut rows);
    }
    rows
}

impl Hud {
    pub(super) fn contracts_tab(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        actions: &mut Vec<Action>,
    ) {
        let business = world.game.business();
        let held = business.contracts().count();
        let half = (LIST - 2) / 2;
        for (i, key, mine, number) in [
            (0, "ui.contracts.board", false, business.offers().len()),
            (1, "ui.contracts.mine", true, held),
        ] {
            let rect = Rect::new(area.x + (half + 2) * i, area.y, half, BUTTON);
            let label = self.strings.with(key, &number.to_string());
            let on = self.business.contracts.mine == mine;
            let id = WidgetId("business.contracts.view", i as u32);
            if pass.button(id, rect, &label, on, "") {
                self.business.contracts.mine = mine;
                self.business.contracts.ending = None;
                pass.scroll_to_top(ABOUT);
            }
        }
        let top = area.y + BUTTON + 3;
        let list = Rect::new(area.x, top, LIST, area.bottom() - top);
        let x = list.right() + 4;
        let side = Rect::new(x, area.y, area.right() - x, area.h);
        if self.business.contracts.mine {
            self.held(pass, world, list, side, actions);
        } else {
            self.board(pass, world, list, side, actions);
        }
    }

    fn board(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        list: Rect,
        side: Rect,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let state = &mut self.business.contracts;
        let business = world.game.business();
        let mut offers: Vec<&Offer> = business.offers().iter().collect();
        // What was brought to the company comes first.
        offers.sort_by_key(|o| (o.source == Source::Board, std::cmp::Reverse(o.number)));
        if offers.is_empty() {
            let mut column = Column::new(list);
            let text = strings.get("ui.contracts.no_offers");
            column.text(pass, &text, theme::TEXT_SOFT);
            return;
        }
        if state.offer.is_none_or(|n| business.offer(n).is_none()) {
            state.offer = Some(offers[0].number);
            state.percent = 100;
            state.pool = None;
            state.backup = false;
        }
        let cards: Vec<finder::Card> = offers
            .iter()
            .map(|o| card(world, strings, &o.job, Some(o.source)))
            .collect();
        let bar = finder::Bar {
            filters: &finder::names(strings, &["job", "from"]),
            sorts: &job_orders(strings),
        };
        let found = finder::find(
            pass,
            strings,
            &mut self.finds,
            "offers",
            "business.offers.find",
            list,
            &bar,
            &cards,
        );
        let (shown, list) = (found.shown, found.rest);
        if found.changed {
            pass.scroll_to_top(OFFERS);
            let numbers = shown.iter().map(|&i| Some(offers[i].number));
            let kept = finder::keep(state.offer, numbers);
            if kept != state.offer {
                state.offer = kept;
                state.percent = 100;
                state.pool = None;
                state.backup = false;
                pass.scroll_to_top(ABOUT);
            }
        }
        let chosen = state.offer;
        let selected = shown.iter().position(|&i| Some(offers[i].number) == chosen);
        let clicked = pass.list(
            OFFERS,
            list,
            TALL_ROW,
            shown.len(),
            selected.or(Some(usize::MAX)),
            |pass, at, row, _| {
                let offer = offers[shown[at]];
                let picked = selected == Some(at);
                let colors = row_colors(picked);
                let mut under = shape(strings, &offer.job);
                if offer.bid.is_some() {
                    under = strings.get("ui.contracts.bid_sent_short");
                } else if offer.source != Source::Board {
                    under = format!("{}: {under}", offer.job.client);
                }
                let name = job_name(world, &offer.job);
                tall_row(pass, row, colors, [name, &pay(strings, &offer.job)], &under);
            },
        );
        if shown.is_empty() {
            finder::nothing(pass, strings, list);
        }
        if let Some(i) = clicked.map(|i| shown[i]) {
            state.offer = Some(offers[i].number);
            state.percent = 100;
            state.pool = None;
            state.backup = false;
            pass.scroll_to_top(ABOUT);
        }
        let Some(offer) = state.offer.and_then(|n| business.offer(n)) else {
            return;
        };
        let number = offer.number;
        let job = &offer.job;
        let renewal = matches!(offer.source, Source::Renewal(_));
        let suitable: Vec<u32> = business
            .pools()
            .iter()
            .map(|p| p.number)
            .filter(|&p| {
                business
                    .pool_suits(world.registry, &job.template, p)
                    .is_ok()
            })
            .collect();
        if state.pool.is_none_or(|p| !suitable.contains(&p)) {
            state.pool = suitable.first().copied();
            let required = world
                .registry
                .contract
                .get(&job.template)
                .is_some_and(|t| t.spec.backup_required);
            state.backup = required;
        }

        // The controls sit at the foot, and take what they need.
        let batch = job.kind == ContractKind::Batch;
        let pending = offer.bid;
        let buttons = if pending.is_some() {
            1
        } else if renewal {
            2
        } else {
            3 + i32::from(!batch) + i32::from(offer.biddable)
        };
        let notes = if pending.is_some() {
            3
        } else if renewal {
            0
        } else {
            2 + i32::from(offer.biddable)
        };
        let foot = buttons * (BUTTON + 2) + notes * Font::LINE + 2;
        let text = Rect::new(side.x, side.y, side.w, side.h - foot);
        let lines = rows(
            pass,
            text,
            job_name(world, job),
            offer_lines(world, strings, offer),
        );
        text_area(pass, ABOUT, text, &lines);
        let mut column = Column::new(Rect::new(side.x, text.bottom() + 2, side.w, foot - 2));

        if let Some(bid) = pending {
            let offered = Money::from_cents(job.pay.cents() * i64::from(bid.percent) / 100);
            let wait = bid.answers_at.saturating_sub(world.game.tick());
            let text = fill(
                strings,
                "ui.contracts.bid_sent",
                &[&money(offered), &duration(strings, wait.max(60))],
            );
            column.text(pass, &text, theme::HEADING);
            column.y = side.bottom() - BUTTON;
            let rect = Rect::new(side.x, column.y, side.w, BUTTON);
            command_button(
                pass,
                strings,
                world,
                (WidgetId("business.job.decline", 0), rect),
                &strings.get("ui.contracts.withdraw"),
                Command::DeclineOffer { offer: number },
                actions,
            );
            return;
        }

        if !renewal {
            let label = state.pool.and_then(|p| business.pool(p)).map_or_else(
                || strings.get("ui.contracts.no_pool"),
                |p| strings.with("ui.contracts.run_in", &p.name),
            );
            let tip = strings.get("ui.contracts.run_in_help");
            let id = WidgetId("business.job.pool", 0);
            if column.button(pass, id, &label, suitable.len() > 1, &tip) {
                let at = suitable.iter().position(|&p| Some(p) == state.pool);
                let next = at.map_or(0, |i| (i + 1) % suitable.len());
                state.pool = suitable.get(next).copied();
            }
            // How the pool would cope.
            let (note, color) = match state.pool {
                None => (strings.get("ui.contracts.need_pool"), theme::WARNING),
                Some(pool) if batch => {
                    let network = world.game.network(world.registry);
                    let memory = world
                        .registry
                        .contract
                        .get(&job.template)
                        .map_or(0, |t| t.spec.memory_gb);
                    let idle = business.idle_compute(
                        world.registry,
                        world.game.plant(),
                        &network,
                        pool,
                        memory,
                    );
                    if idle == 0 {
                        (strings.get("ui.contracts.nothing_idle"), theme::WARNING)
                    } else {
                        let hours = job.work.div_ceil(idle);
                        let sharing = business
                            .contracts()
                            .filter(|c| c.pool == pool && c.job.kind == ContractKind::Batch)
                            .count();
                        let key = if sharing > 0 {
                            "ui.contracts.estimate_shared"
                        } else {
                            "ui.contracts.estimate"
                        };
                        let text = fill(
                            strings,
                            key,
                            &[&count(idle), &duration(strings, hours * 60)],
                        );
                        // Busy hours and a margin.
                        let tight = sharing > 0 || hours * 5 > u64::from(job.hours) * 4;
                        let color = if tight { theme::WARNING } else { theme::MONEY };
                        (text, color)
                    }
                }
                Some(pool) => {
                    let room = business.room_for_job(world.registry, world.game.plant(), job, pool);
                    let text = fill(
                        strings,
                        "ui.contracts.room",
                        &[&room.to_string(), &job.units.to_string()],
                    );
                    let color = if room < job.units {
                        theme::WARNING
                    } else {
                        theme::MONEY
                    };
                    (text, color)
                }
            };
            // Two lines are kept for it, however long it is.
            let below = column.y + 2 * Font::LINE;
            column.text(pass, &note, color);
            column.y = below;
            if !batch {
                let label = strings.get("ui.contracts.back_up");
                let id = WidgetId("business.job.backup", 0);
                if column.toggle(pass, id, &label, state.backup) {
                    state.backup = !state.backup;
                }
            }
        }

        if offer.biddable {
            let rect = Rect::new(side.x, column.y, side.w, BUTTON);
            let offered = Money::from_cents(job.pay.cents() * i64::from(state.percent) / 100);
            for (i, label, x, step) in [
                (0, "-", rect.x, -i32::from(BID_STEP)),
                (1, "+", rect.right() - 24, i32::from(BID_STEP)),
            ] {
                let button = Rect::new(x, rect.y, 24, BUTTON);
                let id = WidgetId("business.job.bid_step", i);
                if pass.button(id, button, label, false, "") {
                    let next = i32::from(state.percent) + step;
                    state.percent = next.clamp(BID_RANGE.0.into(), BID_RANGE.1.into()) as u16;
                }
            }
            let text = fill(
                strings,
                "ui.contracts.your_bid",
                &[&money(offered), &state.percent.to_string()],
            );
            let width = pass.font().width(&text);
            pass.text(
                rect.x + (rect.w - width) / 2,
                rect.y + (BUTTON - 7) / 2,
                &text,
                theme::TEXT,
            );
            column.y += BUTTON + 2;
            let chance = business.bid_chance(&job.client, state.percent).to_string();
            let text = strings.with("ui.contracts.chance", &chance);
            column.text(pass, &text, theme::TEXT);
        }

        let pool = state.pool.unwrap_or(0);
        let (label, command) = if offer.biddable {
            (
                "ui.contracts.send_bid",
                Command::BidOffer {
                    offer: number,
                    percent: state.percent,
                    pool,
                    backup: state.backup && !batch,
                },
            )
        } else {
            let label = if renewal {
                "ui.contracts.extend"
            } else {
                "ui.contracts.accept"
            };
            (
                label,
                Command::AcceptOffer {
                    offer: number,
                    pool,
                    backup: state.backup && !batch,
                },
            )
        };
        for (i, label, command) in [
            (0, label, command),
            (
                1,
                "ui.contracts.decline",
                Command::DeclineOffer { offer: number },
            ),
        ] {
            let rect = Rect::new(side.x, column.y, side.w, BUTTON);
            column.y += BUTTON + 2;
            command_button(
                pass,
                strings,
                world,
                (WidgetId("business.job.take", i), rect),
                &strings.get(label),
                command,
                actions,
            );
        }
    }

    fn held(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        list: Rect,
        side: Rect,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let state = &mut self.business.contracts;
        let business = world.game.business();
        let contracts: Vec<&Contract> = business.contracts().collect();
        if contracts.is_empty() {
            let mut column = Column::new(list);
            let text = strings.get("ui.contracts.none_held");
            column.text(pass, &text, theme::TEXT_SOFT);
            return;
        }
        if state
            .contract
            .is_none_or(|n| business.contract(n).is_none())
        {
            state.contract = Some(contracts[0].number);
        }
        let cards: Vec<finder::Card> = contracts
            .iter()
            .map(|c| card(world, strings, &c.job, None))
            .collect();
        let bar = finder::Bar {
            filters: &finder::names(strings, &["job"]),
            sorts: &job_orders(strings),
        };
        let found = finder::find(
            pass,
            strings,
            &mut self.finds,
            "held",
            "business.held.find",
            list,
            &bar,
            &cards,
        );
        let (shown, list) = (found.shown, found.rest);
        if found.changed {
            pass.scroll_to_top(HELD);
            let numbers = shown.iter().map(|&i| Some(contracts[i].number));
            let kept = finder::keep(state.contract, numbers);
            if kept != state.contract {
                state.contract = kept;
                state.ending = None;
                pass.scroll_to_top(ABOUT);
            }
        }
        let chosen = state.contract;
        let selected = shown
            .iter()
            .position(|&i| Some(contracts[i].number) == chosen);
        let clicked = pass.list(
            HELD,
            list,
            TALL_ROW,
            shown.len(),
            selected.or(Some(usize::MAX)),
            |pass, at, row, _| {
                let contract = contracts[shown[at]];
                let picked = selected == Some(at);
                let mut colors = row_colors(picked);
                let (text, warn) = standing(world, strings, contract);
                if warn && !picked {
                    colors[1] = theme::WARNING;
                }
                let under = format!("{}: {text}", contract.job.client);
                let name = job_name(world, &contract.job);
                let pay = pay(strings, &contract.job);
                tall_row(pass, row, colors, [name, &pay], &under);
            },
        );
        if shown.is_empty() {
            finder::nothing(pass, strings, list);
        }
        if let Some(i) = clicked.map(|i| shown[i]) {
            state.contract = Some(contracts[i].number);
            state.ending = None;
            pass.scroll_to_top(ABOUT);
        }
        let Some(contract) = state.contract.and_then(|n| business.contract(n)) else {
            return;
        };
        let number = contract.number;
        let text = Rect::new(side.x, side.y, side.w, side.h - BUTTON - 2);
        let lines = rows(
            pass,
            text,
            job_name(world, &contract.job),
            contract_lines(world, strings, contract),
        );
        text_area(pass, ABOUT, text, &lines);
        let armed = state.ending == Some(number);
        let key = if armed {
            "ui.contracts.end_sure"
        } else {
            "ui.contracts.end"
        };
        let fee = business.exit_fee(number);
        let tip = if fee > Money::ZERO {
            strings.with("ui.contracts.end_help_fee", &money(fee))
        } else {
            strings.get("ui.contracts.end_help")
        };
        let rect = Rect::new(side.x, text.bottom() + 2, side.w, BUTTON);
        let id = WidgetId("business.contract.end", 0);
        if pass.button(id, rect, &strings.get(key), armed, &tip) {
            if armed {
                actions.push(Action::Issue(Command::CancelContract { contract: number }));
                state.ending = None;
            } else {
                state.ending = Some(number);
            }
        }
    }
}
