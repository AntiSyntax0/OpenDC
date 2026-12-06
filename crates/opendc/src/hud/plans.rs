//! The planning window: the plans, what is in the one in hand, what it would
//! take to carry it out, and the buttons that do. Also the labels on the map
//! by which a plan is found when not planning.

use std::collections::{BTreeMap, BTreeSet};

use opendc_data::defs::TrayCarries;
use opendc_render::Rgba;
use opendc_sim::planning::{Lock, PlanReview, Planned, SitePlan};
use opendc_sim::plant::{End, Kind, Place, Plant};
use opendc_sim::{Command, CommandError, GameState, MAX_NAME_CHARS};
use opendc_ui::{Font, Pass, Rect, WidgetId, theme};
use web_time::{Duration, Instant};

use super::{Action, Hud, Info, Screen, World, servers, text_area, wrapped};
use crate::catalog::money;
use crate::gear::{end_label, label_of};
use crate::hud::words::{self, name_of};
use crate::strings::Strings;

const ITEMS: WidgetId = WidgetId("plans.items", 0);
const SUMMARY: WidgetId = WidgetId("plans.summary", 0);
const BUTTON: i32 = 16;
const ROW: i32 = 12;
const SUMMARY_HEIGHT: i32 = 84;
/// How long a plan's figures are kept while only time passes.
const KEPT_TICKS: u64 = 30;
/// And how often at most they are worked out again as time passes.
const AGAIN_AFTER: Duration = Duration::from_secs(2);

/// Changes of one sort, shown as one row.
struct Row {
    label: String,
    items: Vec<u32>,
    /// What stands in the way, or how it is going.
    tag: String,
    color: Rgba,
}

/// What the figures were worked out from.
#[derive(PartialEq)]
struct Key {
    plan: u32,
    site: SitePlan,
    picked: BTreeSet<u32>,
    together: bool,
    orders: usize,
    built: (usize, usize),
}

struct Figures {
    key: Key,
    /// The game minute and the money, and when it was. These change all the
    /// time while the clock runs.
    seen: (u64, i64),
    when: Instant,
    rows: Vec<Row>,
    review: PlanReview,
}

#[derive(Default)]
pub struct PlansState {
    /// The plan in hand.
    chosen: Option<u32>,
    /// The changes picked out of it. With none, all of it is meant.
    picked: BTreeSet<u32>,
    /// Whether to touch no equipment until all of it has come.
    together: bool,
    name: String,
    naming: bool,
    /// Whether the button for deleting has been pressed once.
    deleting: bool,
    /// Whether planned things are to show faintly in the rack window.
    pub(super) faint: bool,
    /// Whether planning mode is on.
    pub(super) on: bool,
    figures: Option<Figures>,
}

impl PlansState {
    fn choose(&mut self, plan: u32) {
        if self.chosen != Some(plan) {
            self.chosen = Some(plan);
            self.picked.clear();
            self.naming = false;
            self.deleting = false;
        }
    }
}

impl Hud {
    /// The plan in hand: the one last picked, or else the newest.
    pub fn current_plan(&self, game: &GameState) -> Option<u32> {
        self.plans
            .chosen
            .filter(|&p| game.plan(p).is_some())
            .or_else(|| game.plans().last().map(|p| p.0))
    }

    pub fn choose_plan(&mut self, plan: u32) {
        self.plans.choose(plan);
    }

    /// The plan that things are being added to, while in planning mode.
    pub(super) fn plans_in_hand(&self, world: &World<'_>) -> Option<u32> {
        self.plans
            .on
            .then(|| self.current_plan(world.real))
            .flatten()
    }

    /// The command that starts another plan, which is then the one in hand.
    pub fn start_plan(&mut self, game: &GameState) -> Command {
        let number = game.next_plan();
        self.plans.choose(number);
        Command::NewSitePlan {
            name: self.strings.with("ui.plans.unnamed", &number.to_string()),
        }
    }

    /// A button under the toolbar that brings the planning window back.
    pub(super) fn plan_return(&self, pass: &mut Pass<'_>, name: &str, actions: &mut Vec<Action>) {
        let text = self.strings.with("ui.plans.return", name);
        let width = pass.font().width(&text) + 12;
        let x = (pass.screen().0 - width) / 2;
        let rect = Rect::new(x.max(0), super::TOOLBAR_HEIGHT + 3, width, 16);
        pass.float(0, rect);
        let tip = self.strings.get("ui.plans.tag_help");
        if pass.button(WidgetId("plans.return", 0), rect, &text, false, &tip) {
            actions.push(Action::Open(Screen::Plans));
        }
    }

    /// A label over each plan on the map, which opens it.
    pub(super) fn plan_tags(
        &mut self,
        pass: &mut Pass<'_>,
        info: &Info,
        world: &World<'_>,
        actions: &mut Vec<Action>,
    ) {
        let (width, height) = pass.screen();
        for (i, &(plan, (x, y))) in info.plan_tags.iter().enumerate() {
            let Some(site) = world.real.plan(plan) else {
                continue;
            };
            let key = if site.is_being_carried_out() {
                "ui.plans.tag_going"
            } else {
                "ui.plans.tag"
            };
            let text = self.strings.with(key, &site.name);
            let w = pass.font().width(&text) + 10;
            if x < 0 || y < super::TOOLBAR_HEIGHT || x > width || y > height {
                continue;
            }
            let rect = Rect::new(
                (x - w / 2).clamp(0, (width - w).max(0)),
                y.min(height - super::STATUS_HEIGHT - 14),
                w,
                14,
            );
            pass.float(i as u32, rect);
            let tip = self.strings.get("ui.plans.tag_help");
            if pass.button(WidgetId("plans.tag", plan), rect, &text, false, &tip) {
                self.plans.choose(plan);
                actions.push(Action::Open(Screen::Plans));
            }
        }
    }

    /// What plans would put in a rack, by the lowest unit each would take: a
    /// name and a height.
    pub(super) fn planned_in_rack(
        strings: &Strings,
        world: &World<'_>,
        rack: u32,
    ) -> BTreeMap<u8, (String, u8)> {
        let registry = world.registry;
        let mut found = BTreeMap::new();
        for (_, plan) in world.real.plans() {
            for (_, item) in plan.items() {
                let (place, name, height) = match &item.change {
                    Planned::New {
                        gear, name, place, ..
                    } => {
                        let name = match &**gear {
                            Kind::Server { .. } => name.clone(),
                            other => other
                                .part()
                                .map_or_else(|| name.clone(), |p| name_of(registry, p).to_owned()),
                        };
                        (*place, name, Plant::height_of_kind(registry, gear))
                    }
                    Planned::Place { gear, place } => {
                        let Some(there) = world.real.plant().item(*gear) else {
                            continue;
                        };
                        let height = Plant::height_of_kind(registry, &there.kind);
                        (*place, label_of(strings, world.real, *gear), height)
                    }
                    _ => continue,
                };
                if let Place::Rack { rack: r, unit } = place
                    && r == rack
                {
                    let text = strings.with("ui.plans.planned_here", &name);
                    found.insert(unit, (text, height.max(1)));
                }
            }
        }
        found
    }

    /// Equipment that a plan would move or take out. In planning mode, that
    /// which the plan in hand has added or moved.
    pub(super) fn planned_changes(world: &World<'_>, in_hand: Option<u32>) -> BTreeSet<u32> {
        let planning = !std::ptr::eq(world.game, world.real);
        world
            .real
            .plans()
            .filter(|(id, _)| !planning || Some(*id) == in_hand)
            .flat_map(|(_, p)| p.items())
            .filter_map(|(_, i)| match i.change {
                Planned::Place { gear, .. } => Some(gear),
                Planned::New { made, .. } if planning => Some(made),
                _ => None,
            })
            .collect()
    }

    /// The first plan with something to do in a rack, if any.
    pub(super) fn plan_for_rack(world: &World<'_>, rack: u32) -> Option<u32> {
        let concerns = |change: &Planned| {
            let here = |place: Place| matches!(place, Place::Rack { rack: r, .. } | Place::Side { rack: r, .. } if r == rack);
            let leaving = |gear: u32| world.real.plant().item(gear).is_some_and(|g| here(g.place));
            match change {
                Planned::New { place, .. } => here(*place),
                Planned::Place { gear, place } => here(*place) || leaving(*gear),
                Planned::Cable { spec, .. } => [spec.a, spec.b]
                    .iter()
                    .any(|e| e.gear().is_some_and(leaving)),
                _ => false,
            }
        };
        world
            .real
            .plans()
            .find(|(_, p)| p.items().any(|(_, i)| concerns(&i.change)))
            .map(|(id, _)| id)
    }

    pub(super) fn plans_window(
        &mut self,
        pass: &mut Pass<'_>,
        info: &Info,
        world: &World<'_>,
        actions: &mut Vec<Action>,
    ) {
        let title = self.strings.get("ui.window.plans");
        let area = pass.window(Screen::Plans.id(), &title, theme::TITLE_BLUE);
        let chosen = self.current_plan(world.real);
        let new = Rect::new(area.right() - 40, area.y, 40, BUTTON);
        let label = self.strings.get("ui.plans.new");
        let tip = self.strings.get("ui.plans.new_help");
        let make = pass.button(WidgetId("plans.new", 0), new, &label, false, &tip);
        if make {
            actions.push(Action::Issue(self.start_plan(world.real)));
        }
        let Some((chosen, site)) = chosen.and_then(|c| Some((c, world.real.plan(c)?))) else {
            let text = self.strings.get("ui.plans.none");
            for (i, line) in pass.font().wrap(&text, area.w - 8).iter().enumerate() {
                let y = area.y + BUTTON + 6 + i as i32 * Font::LINE;
                pass.text(area.x + 4, y, line, theme::TEXT);
            }
            return;
        };
        if !make {
            self.plans.choose(chosen);
        }

        // Which plan, and its name.
        let all: Vec<u32> = world.real.plans().map(|p| p.0).collect();
        let at = all.iter().position(|&p| p == chosen).unwrap_or(0);
        for (i, (arrow, x, by)) in [("<", area.x, all.len() - 1), (">", new.x - 18, 1)]
            .into_iter()
            .enumerate()
        {
            let rect = Rect::new(x, area.y, 16, BUTTON);
            let tip = self.strings.get("ui.plans.step_help");
            let id = WidgetId("plans.step", i as u32);
            if pass.button(id, rect, arrow, false, &tip) {
                self.plans.choose(all[(at + by) % all.len()]);
            }
        }
        let field = Rect::new(area.x + 18, area.y + 1, new.x - area.x - 38, 14);
        let tip = self.strings.get("ui.plans.name_help");
        let id = WidgetId("plans.name", 0);
        let typing = pass.text_field(id, field, &mut self.plans.name, MAX_NAME_CHARS, &tip);
        if typing {
            self.plans.naming = true;
        } else {
            // What was typed takes hold on leaving the box.
            if std::mem::take(&mut self.plans.naming)
                && self.plans.name != site.name
                && !self.plans.name.trim().is_empty()
            {
                actions.push(Action::Issue(Command::RenameSitePlan {
                    plan: chosen,
                    name: self.plans.name.clone(),
                }));
            }
            self.plans.name.clone_from(&site.name);
        }

        let y = area.y + BUTTON + 2;
        let half = (area.w - 2) / 2;
        let shown = info.show_plans;
        let key = if shown {
            "ui.plans.on_map"
        } else {
            "ui.plans.off_map"
        };
        let rect = Rect::new(area.x, y, half, BUTTON);
        let tip = self.strings.get("ui.plans.map_help");
        let id = WidgetId("plans.map", 0);
        if pass.button(id, rect, &self.strings.get(key), shown, &tip) {
            actions.push(Action::SetShowPlans(!shown));
        }
        let rect = Rect::new(area.x + half + 2, y, area.w - half - 2, BUTTON);
        let key = if self.plans.deleting {
            "ui.plans.delete_sure"
        } else {
            "ui.plans.delete"
        };
        let tip = self.strings.get("ui.plans.delete_help");
        let id = WidgetId("plans.delete", 0);
        if pass.button(id, rect, &self.strings.get(key), self.plans.deleting, &tip) {
            if self.plans.deleting || site.is_empty() {
                actions.push(Action::Issue(Command::DeleteSitePlan { plan: chosen }));
                self.plans.deleting = false;
            } else {
                self.plans.deleting = true;
            }
        }

        if site.is_empty() {
            let text = self.strings.get("ui.plans.empty");
            for (i, line) in pass.font().wrap(&text, area.w - 8).iter().enumerate() {
                let y = y + BUTTON + 6 + i as i32 * Font::LINE;
                pass.text(area.x + 4, y, line, theme::TEXT);
            }
            return;
        }
        self.work_out(world, chosen, site);
        let Some(figures) = &self.plans.figures else {
            return;
        };

        let top = y + BUTTON + 2;
        let foot = SUMMARY_HEIGHT + 2 * (BUTTON + 2);
        let list = Rect::new(area.x, top, area.w, area.bottom() - top - foot);
        let before = self.plans.picked.clone();
        let picked = &before;
        let rows = &figures.rows;
        let whole = |row: &Row| row.items.iter().all(|i| picked.contains(i));
        let clicked = pass.list(
            ITEMS,
            list,
            ROW,
            rows.len(),
            None,
            |pass, i, area, hover| {
                let row = &rows[i];
                let on = whole(row);
                if on {
                    pass.fill(area, theme::SELECTED);
                }
                let tag_width = pass.font().width(&row.tag).min(area.w / 2);
                let tag = pass.font().fit(&row.tag, tag_width);
                let width = pass.font().width(&tag);
                let mut label = row.label.clone();
                if row.items.len() > 1 {
                    label = format!("{label} ({})", row.items.len());
                }
                let fitted = pass.font().fit(&label, area.w - width - 10);
                let ink = if on { theme::TEXT_LIGHT } else { theme::TEXT };
                pass.text(area.x + 3, area.y + 2, &fitted, ink);
                let color = if on { theme::TEXT_LIGHT } else { row.color };
                pass.text(area.right() - width - 3, area.y + 2, &tag, color);
                if hover {
                    let tip = if row.tag.is_empty() {
                        label
                    } else {
                        format!("{label}. {}", row.tag)
                    };
                    pass.hint(&tip);
                }
            },
        );
        if let Some(row) = clicked.and_then(|i| rows.get(i)) {
            let was = whole(row);
            let alone = picked.len() == row.items.len() && was;
            if !info.picking {
                self.plans.picked.clear();
            }
            for &item in &row.items {
                // Picking more takes a row out again, and so does a second
                // click on the only one picked.
                if was && (info.picking || alone) {
                    self.plans.picked.remove(&item);
                } else {
                    self.plans.picked.insert(item);
                }
            }
        }

        let summary = Rect::new(area.x, list.bottom() + 2, area.w, SUMMARY_HEIGHT - 2);
        let mut text = Vec::new();
        let marked = &self.plans.picked;
        for (line, color) in summary_lines(&self.strings, world.registry, site, marked, figures) {
            wrapped(pass, summary, &line, color, &mut text);
        }
        text_area(pass, SUMMARY, summary, &text);

        let review = &figures.review;
        let y = summary.bottom() + 2;
        let label = self.strings.get("ui.plans.when");
        pass.text(area.x + 3, y + 4, &label, theme::TEXT);
        let left = area.x + 62;
        let each = (area.right() - left) / 2;
        for (i, (together, key)) in [(false, "ui.plans.stages"), (true, "ui.plans.together")]
            .into_iter()
            .enumerate()
        {
            let rect = Rect::new(left + i as i32 * each, y, each - 1, BUTTON);
            let tip = self.strings.get(&format!("{key}_help"));
            let id = WidgetId("plans.when", i as u32);
            let on = self.plans.together == together;
            if pass.button(id, rect, &self.strings.get(key), on, &tip) {
                self.plans.together = together;
            }
        }

        let y = y + BUTTON + 2;
        let third = (area.w - 4) / 3;
        let rect = Rect::new(area.x, y, third + 20, BUTTON);
        let (key, tip) = if self.plans.picked.is_empty() {
            ("ui.plans.carry_all", "ui.plans.carry_all_help")
        } else {
            ("ui.plans.carry_some", "ui.plans.carry_some_help")
        };
        let enabled = review.error.is_none() && !review.usable.is_empty();
        let tip = match review.error {
            Some(error) => self.strings.get(error.key()),
            None => self.strings.get(tip),
        };
        let id = WidgetId("plans.carry", 0);
        let text = self.strings.get(key);
        if servers::action_button(pass, id, rect, &text, enabled, &tip) {
            actions.push(Action::Issue(Command::CarryOut {
                plan: chosen,
                items: self.plans.picked.iter().copied().collect(),
                together: self.plans.together,
            }));
            self.plans.picked.clear();
        }
        let rect = Rect::new(rect.right() + 2, y, third - 8, BUTTON);
        let text = self.strings.get("ui.plans.take_out");
        let tip = self.strings.get("ui.plans.take_out_help");
        let id = WidgetId("plans.take_out", 0);
        let some = !self.plans.picked.is_empty();
        if servers::action_button(pass, id, rect, &text, some, &tip) {
            actions.push(Action::Issue(Command::Unplan {
                plan: chosen,
                items: self.plans.picked.iter().copied().collect(),
            }));
            self.plans.picked.clear();
        }
        let rect = Rect::new(rect.right() + 2, y, area.right() - rect.right() - 2, BUTTON);
        let text = self.strings.get("ui.plans.stop");
        let tip = self.strings.get("ui.plans.stop_help");
        let id = WidgetId("plans.stop", 0);
        let going = site.is_being_carried_out();
        if servers::action_button(pass, id, rect, &text, going, &tip) {
            actions.push(Action::Issue(Command::HoldPlan { plan: chosen }));
        }
    }

    /// Works out the rows and figures again if what they came from changed.
    fn work_out(&mut self, world: &World<'_>, chosen: u32, site: &SitePlan) {
        self.plans.picked.retain(|&i| site.item(i).is_some());
        let game = world.real;
        let key = Key {
            plan: chosen,
            site: site.clone(),
            picked: self.plans.picked.clone(),
            together: self.plans.together,
            orders: game.shop().orders().len(),
            built: (game.plant().gear().count(), game.plant().links().count()),
        };
        let seen = (game.tick() / KEPT_TICKS, game.company().cash.cents());
        let now = Instant::now();
        let fresh = self.plans.figures.as_ref().is_some_and(|f| {
            f.key == key && (f.seen == seen || now.duration_since(f.when) < AGAIN_AFTER)
        });
        if fresh {
            return;
        }
        let picked: Vec<u32> = key.picked.iter().copied().collect();
        let (Some(whole), Some(shown)) = (
            game.review_plan(world.registry, chosen, &[], key.together),
            game.planned_world(world.registry, chosen),
        ) else {
            self.plans.figures = None;
            return;
        };
        let review = if picked.is_empty() {
            whole.clone()
        } else {
            game.review_plan(world.registry, chosen, &picked, key.together)
                .unwrap_or_default()
        };
        let waits = if site.is_being_carried_out() {
            game.plan_waits(world.registry, chosen)
        } else {
            BTreeMap::new()
        };
        let rows = rows(&self.strings, world, &shown.game, site, &whole, &waits);
        self.plans.figures = Some(Figures {
            key,
            seen,
            when: now,
            rows,
            review,
        });
    }
}

/// What one change does, in words. `shown` is the site with the plan.
fn describe(strings: &Strings, world: &World<'_>, shown: &GameState, change: &Planned) -> String {
    let registry = world.registry;
    fn kind_of(registry: &opendc_data::Registry, id: &opendc_data::Id) -> String {
        name_of(registry, id).to_owned()
    }
    let kind = |id: &opendc_data::Id| kind_of(registry, id);
    let built = |add: &str, take: &str, what: &Option<opendc_data::Id>| match what {
        Some(id) => strings.with(add, &kind(id)),
        None => strings.get(take),
    };
    let gear = |id| {
        if world.real.plant().item(id).is_some() {
            label_of(strings, world.real, id)
        } else {
            label_of(strings, shown, id)
        }
    };
    let end = |game: &GameState, at: End| end_label(strings, game, at);
    let cable = |game: &GameState, key: &str, id: &opendc_data::Id, a: End, b: End| {
        let values = [kind(id), end(game, a), end(game, b)];
        let mut text = strings.get(key);
        for value in &values {
            text = text.replacen("{}", value, 1);
        }
        text
    };
    match change {
        Planned::Land { .. } => strings.get("ui.plans.item.land"),
        Planned::Floor { kind, .. } => built("ui.plans.item.floor", "ui.plans.item.no_floor", kind),
        Planned::Wall { kind, .. } => built("ui.plans.item.wall", "ui.plans.item.no_wall", kind),
        Planned::Tray { slot, kind: what } => {
            let take = match slot.carries {
                TrayCarries::Power => "ui.plans.item.no_power_tray",
                TrayCarries::Data => "ui.plans.item.no_data_tray",
                TrayCarries::Pipe => "ui.plans.item.no_pipe_tray",
                TrayCarries::ColdDuct => "ui.plans.item.no_cold_duct",
                TrayCarries::HotDuct => "ui.plans.item.no_hot_duct",
            };
            built("ui.plans.item.tray", take, what)
        }
        Planned::Shelf { kind, .. } => {
            built("ui.plans.item.shelving", "ui.plans.item.no_shelving", kind)
        }
        Planned::NewLine { plan, .. } => strings.with("ui.plans.item.new_line", &kind(plan)),
        Planned::MoveLine { .. } => strings.get("ui.plans.item.move_line"),
        Planned::ChangeLine { plan, .. } => strings.with("ui.plans.item.change_line", &kind(plan)),
        Planned::DropLine { .. } => strings.get("ui.plans.item.drop_line"),
        Planned::New {
            made,
            gear: new,
            name,
            place,
            ..
        } => {
            let what = if matches!(**new, Kind::Server { .. }) {
                name.clone()
            } else {
                label_of(strings, shown, *made)
            };
            let key = if *place == Place::Store {
                "ui.plans.item.buy"
            } else {
                "ui.plans.item.new"
            };
            strings.with(key, &what)
        }
        Planned::Place { gear: id, place } => {
            let there = world.real.plant().item(*id).map(|g| g.place);
            let key = match (there, place) {
                (_, Place::Store) => "ui.plans.item.to_store",
                (Some(Place::Store), _) => "ui.plans.item.install",
                _ => "ui.plans.item.move",
            };
            strings.with(key, &gear(*id))
        }
        Planned::Cable { spec, .. } => {
            cable(shown, "ui.plans.item.cable", &spec.cable, spec.a, spec.b)
        }
        Planned::Pull { link } => world.real.plant().link(*link).map_or_else(
            || strings.get("ui.plans.item.gone"),
            |l| cable(world.real, "ui.plans.item.unplug", &l.cable, l.a, l.b),
        ),
        Planned::Slot { .. } => strings.get("ui.plans.item.circuit"),
        Planned::Join { gear: id, pool } => {
            let pool = shown
                .business()
                .pool(*pool)
                .map_or("?", |p| p.name.as_str());
            words::fill(strings, "ui.plans.item.join", &[&gear(*id), pool])
        }
        Planned::Rent { rack } => strings.with("ui.plans.item.rent", &gear(*rack)),
        Planned::Group { cables } => strings.with("ui.plans.item.group", &cables.len().to_string()),
        Planned::TreeOff { gear: id } => strings.with("ui.plans.item.tree_off", &gear(*id)),
        Planned::Root { gear: id } => strings.with("ui.plans.item.root", &gear(*id)),
        Planned::Pair { a, b } => {
            words::fill(strings, "ui.plans.item.pair", &[&gear(*a), &gear(*b)])
        }
        Planned::BackupHour { hour } => {
            strings.with("ui.plans.item.backup_hour", &format!("{hour:02}"))
        }
    }
}

/// The changes of a plan as rows, with those that read the same together.
fn rows(
    strings: &Strings,
    world: &World<'_>,
    shown: &GameState,
    site: &SitePlan,
    review: &PlanReview,
    waits: &BTreeMap<u32, CommandError>,
) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    for (id, item) in site.items() {
        let label = describe(strings, world, shown, &item.change);
        let (tag, color) = if let Some(error) = review.blocked.get(&id) {
            (strings.get(error.key()), theme::WARNING)
        } else if let Some(lock) = review.locked.get(&id) {
            let tag = match lock {
                Lock::Reputation(needed) => {
                    strings.with("ui.plans.locked_reputation", &needed.to_string())
                }
                Lock::Research => strings.get("ui.plans.locked_research"),
                Lock::Land => strings.get("ui.plans.locked_land"),
            };
            (tag, theme::WARNING)
        } else if !item.carried {
            (String::new(), theme::TEXT_SOFT)
        } else {
            match waits.get(&id) {
                Some(CommandError::NotInStore) => (strings.get("ui.plans.coming"), theme::HEADING),
                Some(error) => (strings.get(error.key()), theme::WARNING),
                None => (strings.get("ui.plans.ordered"), theme::MONEY),
            }
        };
        match rows.iter_mut().find(|r| r.label == label && r.tag == tag) {
            Some(row) => row.items.push(id),
            None => rows.push(Row {
                label,
                items: vec![id],
                tag,
                color,
            }),
        }
    }
    rows
}

/// What carrying out would take, in words.
fn summary_lines(
    strings: &Strings,
    registry: &opendc_data::Registry,
    site: &SitePlan,
    picked: &BTreeSet<u32>,
    figures: &Figures,
) -> Vec<(String, Rgba)> {
    let review = &figures.review;
    let mut lines = Vec::new();
    let chosen = review.usable.len().to_string();
    if picked.is_empty() {
        let all = site.items().count().to_string();
        let text = strings
            .get("ui.plans.whole")
            .replacen("{}", &chosen, 1)
            .replacen("{}", &all, 1);
        lines.push((text, theme::HEADING));
    } else {
        let text = strings
            .get("ui.plans.part")
            .replacen("{}", &picked.len().to_string(), 1)
            .replacen("{}", &chosen, 1);
        lines.push((text, theme::HEADING));
    }
    if let Some(error) = review.error {
        let mut text = strings.get(error.key());
        if error == CommandError::NotEnoughCash {
            text = strings.with("ui.plans.short", &money(review.cost));
        }
        lines.push((text, theme::WARNING));
    } else {
        let text = super::utilities::charge(strings, review.cost);
        lines.push((strings.with("ui.plans.cost", &text), theme::MONEY));
    }
    let list = |entries: Vec<(String, u32)>| {
        entries
            .into_iter()
            .map(|(name, count)| format!("{count} x {name}"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    if !review.gear_to_order.is_empty() {
        let text = list(review.gear_to_order.clone());
        lines.push((strings.with("ui.plans.order_gear", &text), theme::TEXT));
    }
    if !review.parts_to_order.is_empty() {
        let parts = review.parts_to_order.iter().map(|(stock, count)| {
            let mut name = name_of(registry, &stock.part).to_owned();
            if stock.length_m > 0 {
                name = format!("{name} {}", crate::locale::metres(stock.length_m.into()));
            }
            (name, *count)
        });
        let text = list(parts.collect());
        lines.push((strings.with("ui.plans.order_parts", &text), theme::TEXT));
    }
    let left = review.chosen.len() - review.usable.len();
    if left > 0 {
        let text = strings.with("ui.plans.left", &left.to_string());
        lines.push((text, theme::WARNING));
    }
    lines
}
