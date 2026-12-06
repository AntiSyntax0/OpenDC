//! The window that shows how worn each drive is, in a server or in the store,
//! and changes one before it dies.

use opendc_data::defs::Media;
use opendc_data::{Id, Registry};
use opendc_sim::business::{DriveAlert, DriveCare, Replacement};
use opendc_sim::plant::DriveWear;
use opendc_sim::server::Goods;
use opendc_sim::server::Slot;
use opendc_sim::{Command, Complexity, Money};
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::business::refusal;
use super::column::Column;
use super::finder;
use super::servers::words::{duration, fill, name_of};
use super::servers::{TALL_ROW, row_colors, tall_row};
use super::{Action, Hud, Screen, World};
use crate::catalog::money;
use crate::gear::label;
use crate::strings::Strings;

const LIST: WidgetId = WidgetId("drives.list", 0);
const LIST_WIDTH: i32 = 250;
const BUTTON: i32 = 16;
const HOURS_STEP: u32 = 5_000;
const PERCENT_STEP: u8 = 5;

/// One drive: where it is.
#[derive(Clone, Debug, PartialEq, Eq)]
enum At {
    Server(u32, Slot),
    /// A spare, by its kind and its place among them.
    Spare(Id, u32),
}

#[derive(Default)]
pub struct DrivesState {
    /// The server whose drives alone are listed.
    gear: Option<u32>,
    chosen: Option<At>,
}

impl DrivesState {
    /// Turns to one server's drives, or to all of them.
    pub fn show(&mut self, gear: Option<u32>) {
        *self = Self { gear, chosen: None };
    }
}

struct Entry {
    at: At,
    part: Id,
    media: Media,
    wear: DriveWear,
    /// Where it is, in words.
    place: String,
    /// Short for where, to filter by.
    group: String,
}

/// How far a change of drive has come.
pub(super) fn progress(strings: &Strings, change: &Replacement) -> String {
    match change.copying {
        None => strings.get("ui.drives.waiting"),
        Some(left) => {
            let key = if change.offline {
                "ui.drives.cloning"
            } else {
                "ui.drives.copying"
            };
            strings.with(key, &duration(strings, left.into()))
        }
    }
}

/// A count with commas between the thousands.
fn thousands(number: u32) -> String {
    let digits = number.to_string();
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

fn media_of(registry: &Registry, part: &Id) -> Option<Media> {
    registry.drive.get(part).map(|d| d.spec.item.media)
}

fn entries(strings: &Strings, world: &World<'_>, only: Option<u32>) -> Vec<Entry> {
    let (registry, plant) = (world.registry, world.game.plant());
    let mut all = Vec::new();
    let servers = plant.gear().filter(|(id, _)| only.is_none_or(|o| o == *id));
    for (gear, item) in servers {
        let server = label(strings, item);
        for (number, (slot, part)) in plant.drives_in(registry, gear).into_iter().enumerate() {
            let Some(media) = media_of(registry, &part) else {
                continue;
            };
            let number = (number + 1).to_string();
            all.push(Entry {
                at: At::Server(gear, slot),
                media,
                wear: plant.drive_wear(gear, slot),
                place: fill(strings, "ui.drives.place", &[&server, &number]),
                group: server.clone(),
                part,
            });
        }
    }
    if only.is_none() {
        for (part, spares) in plant.drive_shelf() {
            let Some(media) = media_of(registry, part) else {
                continue;
            };
            for (index, &wear) in (0..).zip(spares) {
                let place = strings.get("ui.drives.in_store");
                all.push(Entry {
                    at: At::Spare(part.clone(), index),
                    part: part.clone(),
                    media,
                    wear,
                    group: place.clone(),
                    place,
                });
            }
        }
    }
    all
}

/// The figure that says most about a drive, short.
fn figure(strings: &Strings, entry: &Entry) -> String {
    match entry.media {
        Media::Hdd => strings.with("ui.drives.hours_short", &thousands(entry.wear.hours)),
        Media::Ssd => strings.with("ui.drives.percent_short", &entry.wear.percent().to_string()),
    }
}

impl Hud {
    /// Turns requests to see how worn drives are into the window that shows
    /// it.
    pub(super) fn show_drives(&mut self, actions: &mut [Action]) {
        for action in actions {
            if let Action::ShowDrives(gear) = *action {
                self.drives.show(gear);
                *action = Action::Open(Screen::Drives);
            }
        }
    }

    /// Turns requests to order parts of a kind into the Servers window, open
    /// on them.
    pub(super) fn show_parts(&mut self, actions: &mut [Action]) {
        for action in actions {
            if let Action::ShowParts(kind) = *action {
                self.servers.show_parts(kind);
                *action = Action::Open(Screen::Servers);
            }
        }
    }

    pub(super) fn drives_window(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        actions: &mut Vec<Action>,
    ) {
        let title = self.strings.get("ui.window.drives");
        let area = pass.window(Screen::Drives.id(), &title, theme::TITLE_BROWN);
        let strings = &self.strings;
        let business = world.game.business();
        let expert = world.game.level_of(opendc_sim::Skill::Hardware) == Complexity::Expert;
        let found = entries(strings, world, self.drives.gear);

        let dead = |at: &At| match *at {
            At::Server(gear, slot) => business
                .faults_on(gear)
                .any(|(s, f)| s == slot && !f.swapped),
            At::Spare(..) => false,
        };
        let health: Vec<Option<DriveAlert>> = found
            .iter()
            .map(|e| business.drive_alert(e.media, &e.wear))
            .collect();
        let cards: Vec<finder::Card> = found
            .iter()
            .enumerate()
            .map(|(i, entry)| {
                let media = match entry.media {
                    Media::Hdd => "ui.drives.hdd",
                    Media::Ssd => "ui.drives.ssd",
                };
                let mut tags = vec![
                    vec![(0, entry.group.clone())],
                    vec![(i64::from(entry.media == Media::Ssd), strings.get(media))],
                ];
                // Experts get no verdicts, so there is nothing to filter by.
                if !expert {
                    let (place, key) = match health[i] {
                        None => (0, "ui.drives.sound"),
                        Some(DriveAlert::Worn) => (1, "ui.drives.is_worn"),
                        Some(DriveAlert::Failing) => (2, "ui.drives.is_failing"),
                    };
                    tags.push(vec![(place, strings.get(key))]);
                }
                finder::Card {
                    name: name_of(world.registry, &entry.part).to_owned(),
                    words: entry.place.clone(),
                    tags,
                    keys: vec![entry.wear.hours.into(), entry.wear.written_ppm.into()],
                }
            })
            .collect();
        let filters = if expert {
            finder::names(strings, &["where", "media"])
        } else {
            finder::names(strings, &["where", "media", "health"])
        };
        let bar = finder::Bar {
            filters: &filters,
            sorts: &[
                finder::sort(strings, "listed", finder::By::Given),
                finder::sort(strings, "hours", finder::By::High(0)),
                finder::sort(strings, "written", finder::By::High(1)),
                finder::sort(strings, "name", finder::By::Name),
            ],
        };
        let under_list = if self.drives.gear.is_some() {
            BUTTON + 3
        } else {
            0
        };
        let left = Rect::new(area.x, area.y, LIST_WIDTH, area.h - under_list);
        let searched = finder::find(
            pass,
            strings,
            &mut self.finds,
            "drives",
            "drives.find",
            left,
            &bar,
            &cards,
        );
        let (shown, list) = (searched.shown, searched.rest);
        let mut chosen = self
            .drives
            .chosen
            .as_ref()
            .and_then(|c| found.iter().position(|e| e.at == *c))
            .unwrap_or_else(|| shown.first().copied().unwrap_or(0));
        if searched.changed {
            pass.scroll_to_top(LIST);
            chosen = finder::keep(chosen, shown.iter().copied());
        }
        let marked = shown.iter().position(|&i| i == chosen);
        let clicked = pass.list(
            LIST,
            list,
            TALL_ROW,
            shown.len(),
            Some(marked.unwrap_or(usize::MAX)),
            |pass, i, row, _| {
                let i = shown[i];
                let entry = &found[i];
                let mut colors = row_colors(i == chosen);
                let mut right = figure(strings, entry);
                let bad = if dead(&entry.at) {
                    Some("ui.drives.dead_short")
                } else if health[i] == Some(DriveAlert::Failing) {
                    Some("ui.drives.failing_short")
                } else {
                    None
                };
                if let Some(key) = bad {
                    right = strings.get(key);
                }
                if i != chosen && (bad.is_some() || health[i].is_some()) {
                    colors[0] = theme::WARNING;
                }
                let name = name_of(world.registry, &entry.part);
                tall_row(pass, row, colors, [name, &right], &entry.place);
            },
        );
        if shown.is_empty() {
            if found.is_empty() {
                super::wrapped_text(pass, list, &strings.get("ui.drives.none"));
            } else {
                finder::nothing(pass, strings, list);
            }
        }
        if let Some(index) = clicked {
            chosen = shown[index];
        }
        self.drives.chosen = found.get(chosen).map(|e| e.at.clone());
        if self.drives.gear.is_some() {
            let rect = Rect::new(area.x, area.bottom() - BUTTON, LIST_WIDTH, BUTTON);
            let text = strings.get("ui.drives.everywhere");
            let id = WidgetId("drives.everywhere", 0);
            if pass.button(id, rect, &text, false, "") {
                self.drives.gear = None;
                pass.scroll_to_top(LIST);
            }
        }

        let x = area.x + LIST_WIDTH + 6;
        // The company's limits are at the foot, for those who are warned.
        let limits = match world.game.level_of(opendc_sim::Skill::Hardware) {
            Complexity::Technician => 3,
            Complexity::Engineer => 2,
            Complexity::Expert => 0,
        };
        let foot = limits * (BUTTON + 2);
        let side = Rect::new(x, area.y, area.right() - x, area.h - foot);
        if let Some(entry) = found.get(chosen).filter(|_| !shown.is_empty()) {
            let mut column = Column::new(side);
            about(
                pass,
                strings,
                world,
                &mut column,
                entry,
                (health[chosen], dead(&entry.at)),
                actions,
            );
        }
        if limits > 0 {
            let rect = Rect::new(x, side.bottom(), side.w, foot);
            care_buttons(pass, strings, world, rect, actions);
        }
    }
}

/// What a drive says of itself, and what can be done with it.
fn about(
    pass: &mut Pass<'_>,
    strings: &Strings,
    world: &World<'_>,
    column: &mut Column,
    entry: &Entry,
    (alert, dead): (Option<DriveAlert>, bool),
    actions: &mut Vec<Action>,
) {
    let name = name_of(world.registry, &entry.part);
    column.text(pass, name, theme::HEADING);
    column.text(pass, &entry.place, theme::TEXT_SOFT);
    column.gap();
    let wear = entry.wear;
    let hours = strings.with("ui.drives.hours", &thousands(wear.hours));
    column.text(pass, &hours, theme::TEXT);
    let tenths = wear.hours / 876;
    let age = [&(tenths / 10).to_string(), &(tenths % 10).to_string()];
    let age = fill(strings, "ui.drives.age", &age.map(String::as_str));
    column.text(pass, &age, theme::TEXT_SOFT);
    if entry.media == Media::Ssd {
        let written = strings.with("ui.drives.written", &wear.percent().to_string());
        column.text(pass, &written, theme::TEXT);
    }
    if world.game.level_of(opendc_sim::Skill::Hardware) != Complexity::Expert {
        if wear.bad_sectors > 0 {
            let bad = strings.with("ui.drives.bad", &thousands(wear.bad_sectors));
            column.text(pass, &bad, theme::WARNING);
        } else {
            column.text(pass, &strings.get("ui.drives.bad_none"), theme::TEXT);
        }
        if alert == Some(DriveAlert::Worn) {
            column.text(pass, &strings.get("ui.drives.worn"), theme::WARNING);
        }
    }
    column.gap();
    match &entry.at {
        At::Spare(part, index) => {
            let command = Command::DiscardDrive {
                part: part.clone(),
                index: *index,
            };
            let text = strings.get("ui.drives.discard");
            let tip = strings.get("ui.drives.discard_tip");
            if column.button(pass, WidgetId("drives.discard", 0), &text, true, &tip) {
                actions.push(Action::Issue(command));
            }
        }
        &At::Server(gear, slot) => {
            if dead {
                column.text(pass, &strings.get("ui.drives.dead"), theme::WARNING);
                order_drive(pass, strings, world, column, &entry.part, actions);
            } else if let Some(change) = world.game.business().replacement(gear, slot) {
                column.text(pass, &progress(strings, change), theme::TEXT);
            } else {
                offer_change(pass, strings, world, column, entry, (gear, slot), actions);
            }
        }
    }
}

fn offer_change(
    pass: &mut Pass<'_>,
    strings: &Strings,
    world: &World<'_>,
    column: &mut Column,
    entry: &Entry,
    (gear, slot): (u32, Slot),
    actions: &mut Vec<Action>,
) {
    let (registry, plant) = (world.registry, world.game.plant());
    let business = world.game.business();
    let best = plant
        .best_stand_in(registry, &entry.part)
        .map(|(kind, at)| plant.spare_drives(&kind)[at]);
    let command = Command::ReplaceDrive { gear, slot };
    let error = refusal(world, &command);
    let tip = error.map_or_else(String::new, |e| strings.get(e.key()));
    let text = strings.get("ui.drives.replace");
    let id = WidgetId("drives.replace", 0);
    if column.button(pass, id, &text, error.is_none(), &tip) {
        actions.push(Action::Issue(command));
    }
    match best {
        Some(spare) => {
            let hours = thousands(spare.hours);
            let line = match entry.media {
                Media::Hdd => strings.with("ui.drives.best_hours", &hours),
                Media::Ssd => {
                    let values = [hours.as_str(), &spare.percent().to_string()];
                    fill(strings, "ui.drives.best_written", &values)
                }
            };
            column.text(pass, &line, theme::TEXT);
        }
        None => {
            column.text(pass, &strings.get("ui.drives.no_spare"), theme::TEXT);
            order_drive(pass, strings, world, column, &entry.part, actions);
        }
    }
    column.gap();
    let minutes = business.copy_minutes(registry, plant, gear, slot);
    let (line, color) = if business.member(gear).is_none() {
        (strings.get("ui.drives.blank"), theme::TEXT_SOFT)
    } else if business.can_change_live(registry, plant, gear, slot) {
        (strings.get("ui.drives.live"), theme::TEXT_SOFT)
    } else {
        let time = duration(strings, minutes.into());
        (strings.with("ui.drives.offline", &time), theme::WARNING)
    };
    column.text(pass, &line, color);
    if !plant.changes_live(registry, gear, None) {
        let line = strings.get("ui.drives.no_hot_swap");
        column.text(pass, &line, theme::WARNING);
    }
}

/// A button that orders one spare, or word that one is coming.
pub(super) fn order_button(
    pass: &mut Pass<'_>,
    strings: &Strings,
    world: &World<'_>,
    column: &mut Column,
    part: &Id,
    actions: &mut Vec<Action>,
) {
    order_spare(
        pass,
        strings,
        world,
        column,
        (part, "ui.drives.order", 0),
        actions,
    );
}

/// Buttons that order a spare for a drive, new and used, whichever of them
/// are on sale: either stands in for it. Another button goes to the Parts
/// tab, where every drive is sold.
fn order_drive(
    pass: &mut Pass<'_>,
    strings: &Strings,
    world: &World<'_>,
    column: &mut Column,
    part: &Id,
    actions: &mut Vec<Action>,
) {
    let registry = world.registry;
    let (date, trust) = (world.game.date(), world.game.business().trust(registry));
    let on_sale = |id: &Id| {
        opendc_sim::server::unavailable(registry, id, date).is_none()
            && opendc_sim::server::trusted_with(registry, id, trust)
    };
    let kinds = opendc_sim::plant::stand_ins(registry, part);
    for (n, (used, key)) in [
        (false, "ui.drives.order_new"),
        (true, "ui.drives.order_used"),
    ]
    .into_iter()
    .enumerate()
    {
        let cheapest = kinds
            .iter()
            .filter(|id| registry.listing(id).is_some_and(|l| l.used == used) && on_sale(id))
            .min_by_key(|id| registry.listing(id).map(|l| l.price));
        if let Some(id) = cheapest {
            order_spare(pass, strings, world, column, (id, key, n as u32), actions);
        }
    }
    let text = strings.get("ui.drives.more");
    let tip = strings.get("ui.drives.more_tip");
    if column.button(pass, WidgetId("drives.more_parts", 0), &text, true, &tip) {
        actions.push(Action::ShowParts("drive"));
    }
}

fn order_spare(
    pass: &mut Pass<'_>,
    strings: &Strings,
    world: &World<'_>,
    column: &mut Column,
    (part, text, n): (&Id, &str, u32),
    actions: &mut Vec<Action>,
) {
    let coming = world
        .game
        .shop()
        .orders()
        .iter()
        .flat_map(|o| &o.lines)
        .any(|l| matches!(&l.goods, Goods::Part { part: p, .. } if p == part));
    if coming {
        column.text(pass, &strings.get("ui.drives.coming"), theme::TEXT);
        return;
    }
    let price = world
        .registry
        .listing(part)
        .map_or_else(Money::default, |l| {
            world.game.shop().charged(Money::from_units(l.price))
        });
    let command = Command::OrderParts {
        part: part.clone(),
        length_m: 0,
        count: 1,
    };
    let error = refusal(world, &command);
    let label = strings.with(text, &money(price));
    let tip = error.map_or_else(String::new, |e| strings.get(e.key()));
    let id = WidgetId("drives.order", n);
    if column.button(pass, id, &label, error.is_none(), &tip) {
        actions.push(Action::Issue(command));
    }
}

/// When a drive counts as worn, and who changes it.
fn care_buttons(
    pass: &mut Pass<'_>,
    strings: &Strings,
    world: &World<'_>,
    area: Rect,
    actions: &mut Vec<Action>,
) {
    let care = world.game.business().drive_care();
    let mut ask = |care: DriveCare| {
        let command = Command::SetDriveCare { care };
        if refusal(world, &command).is_none() {
            actions.push(Action::Issue(command));
        }
    };
    let rows = [
        (
            strings.with("ui.drives.limit_hours", &thousands(care.hours)),
            DriveCare {
                hours: care.hours.saturating_sub(HOURS_STEP),
                ..care
            },
            DriveCare {
                hours: care.hours.saturating_add(HOURS_STEP),
                ..care
            },
        ),
        (
            strings.with("ui.drives.limit_percent", &care.percent.to_string()),
            DriveCare {
                percent: care.percent.saturating_sub(PERCENT_STEP),
                ..care
            },
            DriveCare {
                percent: care.percent.saturating_add(PERCENT_STEP),
                ..care
            },
        ),
    ];
    let mut y = area.y + 2;
    for (i, (text, less, more)) in (0..).zip(rows) {
        let down = Rect::new(area.right() - 2 * BUTTON - 2, y, BUTTON, BUTTON);
        let up = Rect::new(area.right() - BUTTON, y, BUTTON, BUTTON);
        let text = pass.font().fit(&text, down.x - area.x - 4);
        pass.text(area.x + 2, y + 5, &text, theme::TEXT);
        if pass.button(WidgetId("drives.less", i), down, "-", false, "") {
            ask(less);
        }
        if pass.button(WidgetId("drives.more", i), up, "+", false, "") {
            ask(more);
        }
        y += BUTTON + 2;
    }
    if world.game.level_of(opendc_sim::Skill::Hardware) == Complexity::Technician {
        let rect = Rect::new(area.x, y, area.w, BUTTON);
        let text = strings.get("ui.drives.auto");
        let tip = strings.get("ui.drives.auto_tip");
        if pass.button(WidgetId("drives.auto", 0), rect, &text, care.auto, &tip) {
            ask(DriveCare {
                auto: !care.auto,
                ..care
            });
        }
        if care.auto {
            pass.fill(Rect::new(rect.x + 5, rect.y + 6, 4, 4), theme::MONEY);
        }
    }
}
