//! The money, the name the company has made and the shoppers it lost.

use opendc_render::Rgba;
use opendc_sim::business::{
    ClientState, DEBT_DAYS, Event, LEVEL_POINTS, Leaving, Ledger, Lost, News, RECONNECT_FEE,
};
use opendc_sim::{Command, Complexity, Money, Skill};
use opendc_ui::{Font, Pass, Rect, WidgetId, theme};

use super::words;
use crate::catalog::{bandwidth, money};
use crate::hud::words::{fill, name_of};
use crate::hud::{Action, Hud, World, text_area, wrapped};
use crate::strings::Strings;

const LEFT: i32 = 330;
const FEED: WidgetId = WidgetId("business.feed", 0);

/// A line of the accounts: its text, its figure, and whether it is money in.
type Line = (&'static str, fn(&Ledger) -> Money, bool);

const LINES: [Line; 21] = [
    ("sales", |l| l.sales, true),
    ("setup", |l| l.setup, true),
    ("overage", |l| l.overage, true),
    ("contracts", |l| l.contracts, true),
    ("late_fees", |l| l.late_fees, true),
    ("resale", |l| l.resale, true),
    // Only shown once a mod has paid or charged something.
    ("mods", |l| l.mods, true),
    ("power", |l| l.power, false),
    ("utilities", |l| l.utilities, false),
    ("licences", |l| l.licences, false),
    ("addons", |l| l.addons, false),
    ("automation", |l| l.automation, false),
    ("wages", |l| l.wages, false),
    ("interest", |l| l.interest, false),
    ("credits", |l| l.credits, false),
    ("bounced", |l| l.bounced, false),
    ("fuel", |l| l.fuel, false),
    ("upkeep", |l| l.upkeep, false),
    ("water", |l| l.water, false),
    ("lab", |l| l.lab, false),
    ("ads", |l| l.ads, false),
];

pub(in crate::hud) fn news_line(strings: &Strings, news: &News) -> (String, Rgba) {
    let (key, color) = match news.event {
        Event::Asked => ("asked", theme::HEADING),
        Event::Signed => ("signed", theme::TEXT),
        Event::Started => ("started", theme::MONEY),
        Event::Upgraded => ("upgraded", theme::MONEY),
        Event::Left(Leaving::Cancelled) => ("cancelled", theme::TEXT_SOFT),
        Event::Left(Leaving::Unhappy) => ("left_unhappy", theme::WARNING),
        Event::Left(Leaving::GaveUp) => ("gave_up", theme::WARNING),
        Event::Left(Leaving::Declined) => ("declined", theme::TEXT_SOFT),
        Event::Left(Leaving::Dropped) => ("dropped", theme::TEXT_SOFT),
        Event::Left(Leaving::Unpaid) => ("unpaid", theme::WARNING),
        Event::Left(Leaving::Rival) => ("left_rival", theme::WARNING),
        Event::RivalCut => ("rival_cut", theme::WARNING),
        Event::RivalOutage => ("rival_outage", theme::TEXT),
        Event::RivalLaunch => ("rival_launch", theme::WARNING),
        Event::LoanMissed => ("loan_missed", theme::WARNING),
        Event::LoanDefault => ("loan_default", theme::WARNING),
        Event::SaleBegins => ("sale_begins", theme::MONEY),
        Event::WonBack => ("won_back", theme::MONEY),
        Event::WinBackRefused => ("win_back_refused", theme::TEXT_SOFT),
        Event::PaymentLate => ("payment_late", theme::WARNING),
        Event::Suspended => ("suspended", theme::TEXT),
        Event::Resumed => ("resumed", theme::TEXT),
        Event::PaidUp => ("paid_up", theme::MONEY),
        Event::CutOff => ("cut_off", theme::WARNING),
        Event::Reconnected => ("reconnected", theme::MONEY),
        Event::DriveFailed => ("drive_failed", theme::WARNING),
        Event::DriveFailing => ("drive_failing", theme::WARNING),
        Event::DriveReplaced => ("drive_replaced", theme::MONEY),
        Event::ServerHung => ("server_hung", theme::WARNING),
        Event::RemoteRestart => ("remote_restart", theme::TEXT),
        Event::SupplyFailing => ("supply_failing", theme::WARNING),
        Event::FanFailing => ("fan_failing", theme::WARNING),
        Event::SupplyFailed => ("supply_failed", theme::WARNING),
        Event::FanFailed => ("fan_failed", theme::WARNING),
        Event::Dusty => ("dusty", theme::WARNING),
        Event::MemoryErrors => ("memory_errors", theme::WARNING),
        Event::CpuErrors => ("cpu_errors", theme::WARNING),
        Event::SupplySags => ("supply_sags", theme::WARNING),
        Event::ResearchDone => ("research_done", theme::MONEY),
        Event::PartReplaced => ("part_replaced", theme::MONEY),
        Event::HardwareArrives => ("hardware_arrives", theme::HEADING),
        Event::AirflowChanges => ("airflow_changes", theme::HEADING),
        Event::RoutersArrive => ("routers_arrive", theme::HEADING),
        Event::VlanLeak => ("vlan_leak", theme::WARNING),
        Event::AttackBegan => ("attack_began", theme::WARNING),
        Event::AttackEnded => ("attack_ended", theme::TEXT),
        Event::HoleFound => ("hole_found", theme::WARNING),
        Event::HoleFoundMakers => ("hole_found_makers", theme::WARNING),
        Event::Breach => ("breach", theme::WARNING),
        Event::AbuseBegan => ("abuse_began", theme::WARNING),
        Event::AbuseBlocked => ("abuse_blocked", theme::TEXT),
        Event::HoleFoundServers => ("hole_found_servers", theme::WARNING),
        Event::IntrusionBlocked => ("intrusion_blocked", theme::TEXT),
        Event::Intrusion => ("intrusion", theme::WARNING),
        Event::Sold => ("sold", theme::MONEY),
        Event::MachinesOff => ("machines_off", theme::WARNING),
        Event::MachinesOn => ("machines_on", theme::TEXT),
        Event::Quit => ("quit", theme::WARNING),
        Event::Learned => ("learned", theme::MONEY),
        Event::SoldForLess => ("sold_for_less", theme::WARNING),
        Event::HeatWaveForecast => ("heat_wave_forecast", theme::WARNING),
        Event::HeatWaveBegins => ("heat_wave_begins", theme::WARNING),
        Event::HeatWaveEnds => ("heat_wave_ends", theme::TEXT),
        Event::ColdSnapForecast => ("cold_snap_forecast", theme::WARNING),
        Event::ColdSnapBegins => ("cold_snap_begins", theme::WARNING),
        Event::ColdSnapEnds => ("cold_snap_ends", theme::TEXT),
        Event::DisasterForecast => ("disaster_forecast", theme::WARNING),
        Event::DisasterStruck => ("disaster_struck", theme::WARNING),
        Event::DisasterOver => ("disaster_over", theme::TEXT),
        Event::DisasterBill => ("disaster_bill", theme::WARNING),
        Event::WaterFailed => ("water_failed", theme::WARNING),
        Event::WaterBack => ("water_back", theme::MONEY),
        Event::AirTooDry => ("air_too_dry", theme::WARNING),
        Event::AirTooDamp => ("air_too_damp", theme::WARNING),
        Event::Rebuilt => ("rebuilt", theme::MONEY),
        Event::Restored => ("restored", theme::WARNING),
        Event::DataLost => ("data_lost", theme::WARNING),
        Event::BidWon => ("bid_won", theme::MONEY),
        Event::BidLost => ("bid_lost", theme::TEXT_SOFT),
        Event::JobStarted => ("job_started", theme::MONEY),
        Event::JobDone => ("job_done", theme::MONEY),
        Event::JobLate => ("job_late", theme::WARNING),
        Event::JobEnded => ("job_ended", theme::TEXT),
        Event::JobRenewed => ("job_renewed", theme::MONEY),
        Event::JobFailed => ("job_failed", theme::WARNING),
        Event::JobWithdrawn => ("job_withdrawn", theme::WARNING),
        Event::JobLost => ("job_lost", theme::WARNING),
        Event::JobCancelled => ("job_cancelled", theme::TEXT_SOFT),
        Event::SlaMissed => ("sla_missed", theme::WARNING),
        Event::RenewalOffered => ("renewal_offered", theme::HEADING),
        Event::DirectOffer => ("direct_offer", theme::HEADING),
        Event::PowerFailed => ("power_failed", theme::WARNING),
        Event::PowerBack => ("power_back", theme::MONEY),
        Event::LineFailed => ("line_failed", theme::WARNING),
        Event::LineBack => ("line_back", theme::MONEY),
        Event::FuelArrived => ("fuel_arrived", theme::TEXT),
        Event::OutagesComing => ("outages_coming", theme::WARNING),
        Event::GearFault => ("gear_fault", theme::WARNING),
        Event::VendorFixed => ("vendor_fixed", theme::MONEY),
        Event::LineCut => ("line_cut", theme::WARNING),
        Event::LevelUp => ("level_up", theme::MONEY),
        Event::RunningHot => ("running_hot", theme::WARNING),
        Event::Overheated => ("overheated", theme::WARNING),
        Event::CoolingArrives => ("cooling_arrives", theme::HEADING),
        Event::CoolerBroke => ("cooler_broke", theme::WARNING),
        Event::UpkeepArrives => ("upkeep_arrives", theme::HEADING),
    };
    // A disaster's bill says whether insurance paid.
    let key = if news.event == Event::DisasterBill && news.plan == "1" {
        "disaster_bill_paid"
    } else {
        key
    };
    let key = format!("ui.business.news.{key}");
    // Disasters are named in the "client" place.
    let named = matches!(
        news.event,
        Event::DisasterForecast | Event::DisasterStruck | Event::DisasterOver | Event::DisasterBill
    );
    let client = if named {
        strings.get(&format!("ui.hazard.{}", news.client))
    } else {
        strings.data_name(&news.client).to_owned()
    };
    // Names the simulation took from the data are shown in this language.
    let plan = strings.data_name(&news.plan);
    // What is not about a client has only the one thing to name.
    let text = if client.is_empty() {
        strings.with(&key, plan)
    } else {
        fill(strings, &key, &[&client, plan])
    };
    (format!("{}  {text}", news.date), color)
}

/// The hour the night's backup jobs start, and how they are doing.
fn backup_row(
    strings: &Strings,
    pass: &mut Pass<'_>,
    world: &World<'_>,
    x: i32,
    y: i32,
    actions: &mut Vec<Action>,
) {
    let business = world.game.business();
    let hour = business.backup_hour();
    let text = strings.with("ui.business.backup_hour", &format!("{hour:02}"));
    pass.text(x, y + 3, &text, theme::TEXT);
    let mut at = x + pass.font().width(&text) + 6;
    for (i, (label, to)) in [("-", (hour + 23) % 24), ("+", (hour + 1) % 24)]
        .into_iter()
        .enumerate()
    {
        let rect = Rect::new(at, y, 22, 18);
        at += 24;
        let tip = strings.get("ui.business.backup_hour_tip");
        if pass.button(
            WidgetId("business.backup_hour", i as u32),
            rect,
            label,
            false,
            &tip,
        ) {
            actions.push(Action::Issue(Command::SetBackupHour { hour: to }));
        }
    }
    let jobs = business.backup_jobs();
    let (left, speed) = jobs
        .iter()
        .fold((0u64, 0u64), |(l, s), j| (l + j.left_mb, s + j.kbps));
    let text = if jobs.is_empty() {
        strings.get("ui.business.backup_idle")
    } else {
        fill(
            strings,
            "ui.business.backup_jobs",
            &[
                &jobs.len().to_string(),
                &(left / 1000).to_string(),
                &bandwidth(speed / 1000),
            ],
        )
    };
    pass.text(at + 6, y + 3, &text, theme::TEXT_SOFT);
}

impl Hud {
    pub(super) fn overview_tab(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let business = world.game.business();
        let in_service = business
            .clients()
            .filter(|c| c.state == ClientState::Active)
            .count();
        let mut reputation = fill(
            strings,
            "ui.business.reputation",
            &[
                &business.level().to_string(),
                &business.level_progress().to_string(),
                &LEVEL_POINTS.to_string(),
            ],
        );
        if business.recovery_percent() < 100 {
            let percent = business.recovery_percent().to_string();
            reputation.push_str(&strings.with("ui.business.recovering", &percent));
        }
        pass.text(area.x + 2, area.y + 2, &reputation, theme::TEXT);
        let selling = fill(
            strings,
            "ui.business.selling",
            &[&in_service.to_string(), &money(business.monthly_sales())],
        );
        pass.text(area.x + 2, area.y + 2 + Font::LINE, &selling, theme::TEXT);

        // The books, a column each for today, this month and the last one.
        let columns = [area.x + 190, area.x + 258, area.x + LEFT - 4];
        let mut y = area.y + 2 + 2 * Font::LINE + 4;
        let right = |pass: &mut Pass<'_>, x: i32, y: i32, text: &str, color| {
            let width = pass.font().width(text);
            pass.text(x - width, y, text, color);
        };
        for (x, key) in columns.into_iter().zip(["today", "month", "last_month"]) {
            let heading = strings.get(&format!("ui.business.books.{key}"));
            right(pass, x, y, &heading, theme::HEADING);
        }
        y += Font::LINE + 2;
        let today = *business.today();
        let mut month = *business.this_month();
        month.add(&today);
        let last = business.months().next_back().map(|m| m.ledger);
        for (key, amount, income) in LINES {
            let unused = |l: &Ledger| amount(l) == Money::ZERO;
            if matches!(key, "mods" | "lab")
                && unused(&today)
                && unused(&month)
                && last.is_none_or(|l| unused(&l))
            {
                continue;
            }
            let label = strings.get(&format!("ui.business.books.{key}"));
            pass.text(area.x + 2, y, &label, theme::TEXT);
            let color = if income { theme::MONEY } else { theme::TEXT };
            for (x, ledger) in columns.into_iter().zip([Some(today), Some(month), last]) {
                let text = ledger.map_or_else(|| "-".to_owned(), |l| money(amount(&l)));
                right(pass, x, y, &text, color);
            }
            y += Font::LINE;
        }
        pass.fill(Rect::new(area.x, y, LEFT, 1), theme::DARK);
        y += 3;
        pass.text(
            area.x + 2,
            y,
            &strings.get("ui.business.books.net"),
            theme::TEXT,
        );
        for (x, ledger) in columns.into_iter().zip([Some(today), Some(month), last]) {
            let net = ledger.map(|l| l.net());
            let color = if net.is_some_and(|n| n < Money::ZERO) {
                theme::WARNING
            } else {
                theme::MONEY
            };
            right(
                pass,
                x,
                y,
                &net.map_or_else(|| "-".to_owned(), money),
                color,
            );
        }
        y += Font::LINE + 6;

        let warning = if world.game.campus().suspended() {
            Some(strings.with("ui.business.cut_off", &money(RECONNECT_FEE)))
        } else if business.days_in_debt() > 0 {
            let left = DEBT_DAYS.1.saturating_sub(business.days_in_debt());
            Some(strings.with("ui.business.in_debt", &left.to_string()))
        } else {
            None
        };
        if let Some(warning) = warning {
            for line in pass.font().wrap(&warning, LEFT - 4) {
                pass.text(area.x + 2, y, &line, theme::WARNING);
                y += Font::LINE;
            }
        }
        let internet = business.traffic().internet;
        if internet.capacity_mbps > 0 {
            let color = if internet.peak_percent() > 100 {
                theme::WARNING
            } else {
                theme::TEXT_SOFT
            };
            let text = fill(
                strings,
                "ui.business.internet",
                &[
                    &bandwidth(internet.capacity_mbps.into()),
                    &internet.percent().to_string(),
                    &internet.peak_percent().to_string(),
                ],
            );
            pass.text(area.x + 2, y, &text, color);
            y += Font::LINE;
        }
        if world.game.level_of(Skill::Network) == Complexity::Expert {
            backup_row(strings, pass, world, area.x + 2, y, actions);
        }

        // The side tells who was turned away and what has happened.
        let rect = Rect::new(area.x + LEFT + 6, area.y, area.w - LEFT - 6, area.h);
        let mut rows = Vec::new();
        let lost: Vec<(Lost, u32)> = business.lost().collect();
        if !lost.is_empty() {
            let heading = strings.get("ui.business.lost");
            wrapped(pass, rect, &heading, theme::HEADING, &mut rows);
            for (why, count) in lost {
                let reason = strings.get(&format!("ui.business.lost.{}", lost_key(why)));
                let line = format!("{reason}: {count}");
                wrapped(pass, rect, &line, theme::TEXT, &mut rows);
            }
            for unmet in business.unmet().rev().take(4) {
                let who = name_of(world.registry, &unmet.segment);
                let what = words::kind(
                    world.registry,
                    strings,
                    unmet.product,
                    unmet.service.as_ref(),
                );
                let why = strings.get(&format!("ui.business.lost.{}", lost_key(unmet.why)));
                let line = fill(
                    strings,
                    "ui.business.wanted",
                    &[
                        who,
                        &what,
                        &why,
                        &words::size(strings, unmet.product, &unmet.size),
                    ],
                );
                wrapped(pass, rect, &line, theme::TEXT_SOFT, &mut rows);
            }
            rows.push((String::new(), theme::TEXT));
        }
        if business.without_backups() > 0 {
            let count = business.without_backups().to_string();
            let text = strings.with("ui.business.without_backups", &count);
            wrapped(pass, rect, &text, theme::WARNING, &mut rows);
            rows.push((String::new(), theme::TEXT));
        }
        let heading = strings.get("ui.business.news");
        wrapped(pass, rect, &heading, theme::HEADING, &mut rows);
        if business.news().next().is_none() {
            let text = strings.get("ui.business.no_news");
            wrapped(pass, rect, &text, theme::TEXT_SOFT, &mut rows);
        }
        for news in business.news().rev() {
            let (text, color) = news_line(strings, news);
            wrapped(pass, rect, &text, color, &mut rows);
        }
        text_area(pass, FEED, rect, &rows);
    }
}

fn lost_key(why: Lost) -> &'static str {
    match why {
        Lost::NoPlan => "no_plan",
        Lost::Price => "price",
        Lost::SoldOut => "sold_out",
        Lost::NoRoom => "no_room",
        Lost::NoManagement => "no_management",
    }
}
