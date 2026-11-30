//! Putting a design together: first the case, then a board that goes in it,
//! then everything else.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use opendc_data::defs::SlotKind;
use opendc_data::{Id, Registry};
use opendc_sim::Complexity;
use opendc_sim::server::{
    Design, Report, Shop, Slot, board_fits, check, complete, delivery_minutes, fitting_order,
    report, slot_count, trusted_with,
};
use opendc_sim::{Command, MAX_NAME_CHARS};
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::words::{self, duration, fill, name_of, say, slot_name, summary};
use super::{BUTTON, TALL_ROW, Tab, action_button, blocked, locked_row, row_colors, unused_name};
use super::{Replace, board, not_sold, price_of};
use crate::catalog::{Item, money};
use crate::hud::{Action, Hud, World, finder, shelf, text_area, wrapped};
use crate::strings::Strings;

const CANDIDATES: WidgetId = WidgetId("builder.candidates", 0);
const ABOUT: WidgetId = WidgetId("builder.about", 0);
const NOTES: WidgetId = WidgetId("builder.notes", 0);
const COMPARE: WidgetId = WidgetId("builder.compare", 0);
const PANEL: i32 = 214;
const FRAME_LIST: i32 = 300;
const SMALL: i32 = 13;
const NAME_WIDTH: i32 = 200;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stage {
    #[default]
    Case,
    Board,
    Parts,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Sort {
    #[default]
    Price,
    Name,
    /// The largest, fastest or strongest first.
    Size,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Notes {
    #[default]
    Problems,
    Figures,
    Compare,
}

/// The kinds of slot, as the player thinks of them.
const GROUPS: [(&str, &[SlotKind]); 6] = [
    ("ui.group.cpu", &[SlotKind::Cpu]),
    ("ui.group.cooler", &[SlotKind::Cooler]),
    ("ui.group.memory", &[SlotKind::Memory]),
    ("ui.group.cards", &[SlotKind::Card]),
    (
        "ui.group.drives",
        &[
            SlotKind::LffBay,
            SlotKind::SffBay,
            SlotKind::U2Bay,
            SlotKind::M2Slot,
        ],
    ),
    ("ui.group.power", &[SlotKind::Psu]),
];

const FIRST_SLOT: Slot = Slot::new(SlotKind::Cpu, 0);

/// The design being worked on.
pub struct Builder {
    /// The saved design this is, once it has been saved.
    number: Option<u32>,
    pub name: String,
    /// The case chosen for a design that has no board yet.
    case: Option<Id>,
    pub design: Option<Design>,
    /// The name and design as they were opened or last saved.
    saved: Option<(String, Design)>,
    pub stage: Stage,
    pub slot: Slot,
    /// The part picked out in the list.
    pub candidate: Option<Id>,
    /// A part held for comparing others against.
    pinned: Option<Id>,
    sort: Sort,
    hide_unfit: bool,
    notes: Notes,
}

impl Default for Builder {
    fn default() -> Self {
        Self {
            number: None,
            name: String::new(),
            case: None,
            design: None,
            saved: None,
            stage: Stage::Case,
            slot: FIRST_SLOT,
            candidate: None,
            pinned: None,
            sort: Sort::default(),
            hide_unfit: false,
            notes: Notes::default(),
        }
    }
}

impl Builder {
    pub fn editing(number: Option<u32>, name: String, design: Design) -> Self {
        Self {
            number,
            saved: Some((name.clone(), design.clone())),
            name,
            candidate: design.part(FIRST_SLOT).cloned(),
            design: Some(design),
            stage: Stage::Parts,
            ..Self::default()
        }
    }

    /// Whether there is work that would be lost.
    pub fn unsaved(&self) -> bool {
        let Some(design) = &self.design else {
            return false;
        };
        match &self.saved {
            Some((name, saved)) => *name != self.name || saved != design,
            None => !design.parts().is_empty(),
        }
    }

    /// Keeps in step with the saved designs: finds the number a new design was
    /// given, and forgets one that has been deleted.
    pub fn follow(&mut self, shop: &Shop) {
        match self.number {
            Some(number) => match shop.design(number) {
                Some(found) => {
                    self.saved = Some((found.name.clone(), found.design.clone()));
                }
                None => (self.number, self.saved) = (None, None),
            },
            None => {
                let found = shop
                    .designs()
                    .iter()
                    .find(|d| d.name == self.name && Some(&d.design) == self.design.as_ref());
                if let Some(found) = found {
                    self.number = Some(found.number);
                    self.saved = Some((found.name.clone(), found.design.clone()));
                }
            }
        }
    }

    /// Turns to a slot, with the part in it picked out.
    fn turn_to(&mut self, slot: Slot) {
        if slot.kind != self.slot.kind {
            self.pinned = None;
            self.candidate = None;
        }
        self.slot = slot;
        if let Some(part) = self.design.as_ref().and_then(|d| d.part(slot)) {
            self.candidate = Some(part.clone());
        }
    }
}

/// What each offer is searched and filtered by. Offers of one kind have that
/// kind's first filter. A card slot takes several kinds, which are one.
fn offer_cards(
    registry: &Registry,
    strings: &Strings,
    offers: &[Offer],
) -> (Vec<String>, Vec<finder::Card>) {
    let ids: Vec<Id> = offers.iter().map(|o| o.id.clone()).collect();
    let kind_of = |id: &Id| {
        let kinds = Registry::PART_KINDS.iter().copied();
        let mut found = kinds.filter(|kind| id.as_str().contains(&format!(":{kind}/")));
        found.next().unwrap_or_default()
    };
    let mut kinds: Vec<&str> = ids.iter().map(kind_of).collect();
    kinds.sort_unstable();
    kinds.dedup();
    let mut cards: BTreeMap<Id, finder::Card> = BTreeMap::new();
    for kind in &kinds {
        let some: Vec<Id> = ids
            .iter()
            .filter(|id| kind_of(id) == *kind)
            .cloned()
            .collect();
        let all = shelf::cards(registry, strings, kind, &some);
        cards.extend(some.into_iter().zip(all));
    }
    let mixed = kinds.len() > 1;
    let names = kinds
        .first()
        .map_or_else(Vec::new, |kind| shelf::filters(strings, kind));
    let cards = ids
        .iter()
        .map(|id| {
            let mut card = cards.remove(id).unwrap_or_default();
            // The kind's first filter, then who made it and whether it is
            // used, which come last.
            let own = card.tags.len().saturating_sub(2);
            let tail = card.tags.split_off(own);
            if mixed {
                let label = strings.get(&format!("ui.kind.{}", kind_of(id)));
                card.tags = vec![vec![(0, label)]];
            } else {
                card.tags.truncate(1);
            }
            card.tags.extend(tail);
            card
        })
        .collect();
    let first = if mixed {
        Some(strings.get("ui.find.by.card"))
    } else {
        (names.len() > 2).then(|| names[0].clone())
    };
    let tail = names[names.len().saturating_sub(2)..].to_vec();
    let mut filters: Vec<String> = first.into_iter().collect();
    filters.extend(tail);
    (filters, cards)
}

/// A part that could go where the player is looking.
struct Offer {
    id: Id,
    name: String,
    price: i64,
    summary: String,
    size: u64,
    /// Why it cannot be used, if it cannot.
    unfit: Option<String>,
    /// Whether the company's reputation has yet to unlock it.
    locked: bool,
}

impl Hud {
    fn offers(
        &self,
        world: &World<'_>,
        ids: impl IntoIterator<Item = Id>,
        fits: impl Fn(&Id) -> Option<String>,
    ) -> Vec<Offer> {
        let registry = world.registry;
        let reputation = world.game.business().unlock_reputation();
        let (sort, hide) = self
            .servers
            .builder
            .as_ref()
            .map_or((Sort::Price, false), |b| (b.sort, b.hide_unfit));
        let mut offers: Vec<Offer> = ids
            .into_iter()
            .map(|id| {
                let unfit = not_sold(&self.strings, world, &id).or_else(|| fits(&id));
                let (summary, size) = summary(registry, &self.strings, &id);
                let listing = opendc_sim::server::part_listing(registry, &id);
                Offer {
                    name: name_of(registry, &id).to_owned(),
                    price: listing.map_or(0, |l| {
                        let list = opendc_sim::Money::from_units(l.price);
                        world.game.shop().charged(list).cents() / 100
                    }),
                    summary,
                    size,
                    unfit,
                    locked: !trusted_with(registry, &id, reputation),
                    id,
                }
            })
            .filter(|o| !hide || o.unfit.is_none())
            .collect();
        // What can be used comes first.
        match sort {
            Sort::Price => {
                offers.sort_by_cached_key(|o| (o.unfit.is_some(), o.price, o.name.clone()));
            }
            Sort::Name => offers.sort_by_cached_key(|o| (o.unfit.is_some(), o.name.clone())),
            Sort::Size => {
                offers.sort_by_cached_key(|o| (o.unfit.is_some(), Reverse(o.size), o.price));
            }
        }
        offers
    }

    /// The sort buttons, the switch that hides unfit parts and the list of
    /// parts itself. Picks out the one that is clicked.
    fn offer_list(
        &mut self,
        pass: &mut Pass<'_>,
        registry: &Registry,
        area: Rect,
        offers: &[Offer],
        candidate: Option<&Id>,
    ) {
        let strings = &self.strings;
        let (filters, cards) = offer_cards(registry, strings, offers);
        let Some(builder) = &mut self.servers.builder else {
            return;
        };
        let sorts = [
            (Sort::Price, "ui.builder.by_price"),
            (Sort::Name, "ui.builder.by_name"),
            (Sort::Size, "ui.builder.by_size"),
        ];
        for (i, (sort, key)) in sorts.into_iter().enumerate() {
            let rect = Rect::new(area.x + 40 * i as i32, area.y, 39, SMALL);
            let on = builder.sort == sort;
            let id = WidgetId("builder.sort", i as u32);
            if pass.button(id, rect, &strings.get(key), on, "") && !on {
                builder.sort = sort;
                pass.scroll_to_top(CANDIDATES);
            }
        }
        let hide = Rect::new(area.x + 122, area.y, area.w - 122, SMALL);
        let label = strings.get("ui.builder.hide_unfit");
        let id = WidgetId("builder.hide", 0);
        if pass.button(id, hide, &label, builder.hide_unfit, "") {
            builder.hide_unfit = !builder.hide_unfit;
            pass.scroll_to_top(CANDIDATES);
        }

        let rest = Rect::new(area.x, area.y + SMALL + 2, area.w, area.h - SMALL - 2);
        // The order is the buttons' to say, with what can be used first.
        let bar = finder::Bar {
            filters: &filters,
            sorts: &[],
        };
        let found = finder::find(
            pass,
            strings,
            &mut self.finds,
            "builder",
            "builder.find",
            rest,
            &bar,
            &cards,
        );
        let (shown, list) = (found.shown, found.rest);
        if found.changed {
            pass.scroll_to_top(CANDIDATES);
        }
        let chosen = candidate.and_then(|c| shown.iter().position(|&i| offers[i].id == *c));
        // A list highlights rows under the pointer only if one can be chosen.
        let marked = Some(chosen.unwrap_or(usize::MAX));
        let clicked = pass.list(
            CANDIDATES,
            list,
            TALL_ROW,
            shown.len(),
            marked,
            |pass, i, row, over| {
                let offer = &offers[shown[i]];
                let selected = chosen == Some(i);
                let mut colors = row_colors(selected);
                let mut under = offer.summary.as_str();
                if let Some(why) = &offer.unfit {
                    under = why;
                    if !selected {
                        colors = [theme::DARK, theme::WARNING];
                    }
                    if over {
                        pass.hint(why);
                    }
                }
                let cost = money(opendc_sim::Money::from_units(offer.price));
                locked_row(pass, row, colors, [&offer.name, &cost], under, offer.locked);
            },
        );
        if shown.is_empty() {
            finder::nothing(pass, strings, list);
        }
        if let Some(index) = clicked {
            builder.candidate = Some(offers[shown[index]].id.clone());
            pass.scroll_to_top(ABOUT);
            pass.scroll_to_top(COMPARE);
        }
    }

    pub(super) fn builder_tab(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        beside: Rect,
        actions: &mut Vec<Action>,
    ) {
        let Some(builder) = &self.servers.builder else {
            let hint = self.strings.get("ui.builder.nothing");
            pass.text(area.x + 3, area.y + 6, &hint, theme::TEXT);
            let rect = Rect::new(area.x, area.y + 20, 120, BUTTON);
            let label = self.strings.get("ui.servers.new");
            if pass.button(WidgetId("builder.new", 0), rect, &label, false, "") {
                self.replace_builder(world, Replace::New);
            }
            return;
        };
        if builder.design.is_some() {
            let width = (beside.w - 6).min(NAME_WIDTH);
            let field = Rect::new(beside.right() - width - 3, beside.y, width, BUTTON);
            if builder.number.is_none() || builder.unsaved() {
                let mark = self.strings.get("ui.builder.unsaved_mark");
                let x = field.x - pass.font().width(&mark) - 6;
                if x > beside.x {
                    pass.text(x, beside.y + 4, &mark, theme::HEADING);
                }
            }
            let tip = self.strings.get("ui.builder.name_help");
            if let Some(builder) = &mut self.servers.builder {
                let id = WidgetId("builder.name", 0);
                pass.text_field(id, field, &mut builder.name, MAX_NAME_CHARS, &tip);
            }
        }
        let Some(builder) = &self.servers.builder else {
            return;
        };
        match builder.stage {
            Stage::Case | Stage::Board => self.frame_stage(pass, world, area),
            Stage::Parts => self.parts_stage(pass, world, area, actions),
        }
    }

    /// Choosing the case, or the board that goes in it.
    fn frame_stage(&mut self, pass: &mut Pass<'_>, world: &World<'_>, area: Rect) {
        let registry = world.registry;
        let Some(builder) = &self.servers.builder else {
            return;
        };
        let boards = builder.stage == Stage::Board;
        let design = builder.design.as_ref();
        let case = design.map(|d| d.chassis.clone()).or(builder.case.clone());
        let current = if boards {
            design.map(|d| d.board.clone())
        } else {
            case.clone()
        };
        let offers = if boards {
            let ids: Vec<Id> = registry.motherboard.keys().cloned().collect();
            let strings = &self.strings;
            self.offers(world, ids, |id| {
                let case = case.as_ref()?;
                let reason = board_fits(registry, case, id).err()?;
                Some(say(strings, &reason))
            })
        } else {
            let ids: Vec<Id> = registry.chassis.keys().cloned().collect();
            self.offers(world, ids, |_| None)
        };
        let candidate = builder
            .candidate
            .clone()
            .or(current)
            .filter(|c| offers.iter().any(|o| o.id == *c))
            .or_else(|| offers.first().map(|o| o.id.clone()));

        let heading = match (&case, boards) {
            (Some(case), true) => self
                .strings
                .with("ui.builder.choose_board", name_of(registry, case)),
            _ => self.strings.get("ui.builder.choose_case"),
        };
        let heading = pass.font().fit(&heading, area.w - 6);
        pass.text(area.x + 3, area.y + 2, &heading, theme::HEADING);
        let left = Rect::new(area.x, area.y + 13, FRAME_LIST, area.h - 13 - BUTTON - 3);
        self.offer_list(pass, registry, left, &offers, candidate.as_ref());

        let x = left.right() + 4;
        let right = Rect::new(x, left.y, area.right() - x, left.h);
        let offer = offers.iter().find(|o| Some(&o.id) == candidate.as_ref());
        let Some(builder) = &self.servers.builder else {
            return;
        };
        let pinned = builder.pinned.clone();
        match (&pinned, &candidate) {
            (Some(pinned), Some(shown)) if pinned != shown => {
                self.compare(pass, right, shown, pinned);
            }
            _ => {
                let mut rows = Vec::new();
                if let Some(offer) = offer {
                    wrapped(pass, right, &offer.name, theme::HEADING, &mut rows);
                    if let Some(why) = &offer.unfit {
                        wrapped(pass, right, why, theme::WARNING, &mut rows);
                    }
                    if let Some(part) = self.parts.get(&offer.id) {
                        wrapped(pass, right, &part.price, theme::MONEY, &mut rows);
                        wrapped(pass, right, &part.description, theme::TEXT_SOFT, &mut rows);
                        for (label, value) in &part.details {
                            let line = format!("{label}: {value}");
                            wrapped(pass, right, &line, theme::TEXT, &mut rows);
                        }
                    }
                }
                text_area(pass, ABOUT, right, &rows);
            }
        }

        let strings = &self.strings;
        let Some(builder) = &mut self.servers.builder else {
            return;
        };
        let y = area.bottom() - BUTTON;
        // Back to where the player came from.
        let back = if builder.design.is_some() {
            Some((Stage::Parts, "ui.builder.back_to_parts"))
        } else if boards {
            Some((Stage::Case, "ui.builder.back_to_cases"))
        } else {
            None
        };
        if let Some((stage, key)) = back {
            let rect = Rect::new(area.x, y, 130, BUTTON);
            let id = WidgetId("builder.back", 0);
            if pass.button(id, rect, &strings.get(key), false, "") {
                builder.stage = stage;
                (builder.candidate, builder.pinned) = (None, None);
            }
        }
        let pin = Rect::new(right.x, y, 100, BUTTON);
        let held = pinned.is_some();
        let label = strings.get(if held {
            "ui.builder.unpin"
        } else {
            "ui.builder.pin"
        });
        let tip = strings.get("ui.builder.pin_tip");
        if pass.button(WidgetId("builder.pin", 0), pin, &label, held, &tip) {
            builder.pinned = if held { None } else { candidate.clone() };
        }
        let use_it = Rect::new(right.right() - 150, y, 150, BUTTON);
        let label = strings.get(if boards {
            "ui.builder.use_board"
        } else {
            "ui.builder.use_case"
        });
        let usable = offer.is_some_and(|o| o.unfit.is_none());
        let why = offer.and_then(|o| o.unfit.as_deref()).unwrap_or_default();
        let id = WidgetId("builder.use", 0);
        if action_button(pass, id, use_it, &label, usable, why)
            && let Some(chosen) = candidate
        {
            self.use_frame(world, chosen);
            for id in [CANDIDATES, ABOUT, COMPARE] {
                pass.scroll_to_top(id);
            }
        }
    }

    /// Takes the chosen case or board. Parts already fitted stay, and any that
    /// no longer work are pointed out.
    fn use_frame(&mut self, world: &World<'_>, chosen: Id) {
        let new_name = self.servers.builder.as_ref().and_then(|b| {
            let case = b.case.as_ref().filter(|_| b.design.is_none())?;
            let wanted = self
                .strings
                .with("ui.builder.new_name", name_of(world.registry, case));
            Some(unused_name(world, &wanted))
        });
        let Some(builder) = &mut self.servers.builder else {
            return;
        };
        if builder.stage == Stage::Case {
            let fits = builder.design.as_mut().map(|design| {
                design.chassis = chosen.clone();
                board_fits(world.registry, &design.chassis, &design.board).is_ok()
            });
            builder.case = Some(chosen);
            builder.stage = if fits == Some(true) {
                Stage::Parts
            } else {
                Stage::Board
            };
        } else {
            match (&mut builder.design, &builder.case) {
                (Some(design), _) => design.board = chosen,
                (None, Some(case)) => {
                    builder.design = Some(Design::new(case.clone(), chosen));
                    builder.name = new_name.unwrap_or_default();
                    builder.slot = FIRST_SLOT;
                }
                (None, None) => return,
            }
            builder.stage = Stage::Parts;
        }
        (builder.candidate, builder.pinned) = (None, None);
        if let Some(design) = &builder.design
            && builder.stage == Stage::Parts
        {
            builder.candidate = design.part(builder.slot).cloned();
        }
    }

    fn parts_stage(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        actions: &mut Vec<Action>,
    ) {
        let registry = world.registry;
        let main = Rect::new(area.x, area.y, area.w, area.h - BUTTON - 3);
        let right = Rect::new(
            area.x + PANEL + 4,
            area.y,
            area.w - PANEL - 4,
            board::HEIGHT,
        );
        // The server comes first, so a click on it shows in the list at once.
        let Some(builder) = &mut self.servers.builder else {
            return;
        };
        let Some(design) = builder.design.clone() else {
            builder.stage = Stage::Case;
            return;
        };
        // A new case or board may have fewer slots.
        if builder.slot.index >= slot_count(registry, &design, builder.slot.kind) {
            builder.turn_to(FIRST_SLOT);
        }
        let found = report(registry, &design);
        let clicked = board::draw(
            pass,
            registry,
            &self.strings,
            right,
            &design,
            &found,
            builder.slot,
        );
        if let Some(slot) = clicked {
            builder.turn_to(slot);
            pass.scroll_to_top(CANDIDATES);
            pass.scroll_to_top(ABOUT);
        }
        self.parts_panel(pass, world, main, &design, &found);

        let notes = Rect::new(
            right.x,
            right.bottom() + 2,
            right.w,
            main.bottom() - right.bottom() - 2,
        );
        self.notes(pass, world, notes, &design, &found);
        self.builder_bar(pass, world, area, actions);
    }

    /// The left side: kinds of slot, the parts for the chosen slot, and what
    /// fitting one would change.
    fn parts_panel(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        design: &Design,
        found: &Report,
    ) {
        let registry = world.registry;
        let Some(builder) = &mut self.servers.builder else {
            return;
        };
        for (i, (key, kinds)) in GROUPS.iter().enumerate() {
            let (column, line) = (i as i32 % 3, i as i32 / 3);
            let rect = Rect::new(area.x + 72 * column, area.y + 14 * line, 70, SMALL);
            let on = kinds.contains(&builder.slot.kind);
            let first = kinds
                .iter()
                .find(|&&kind| slot_count(registry, design, kind) > 0);
            let label = self.strings.get(key);
            let id = WidgetId("builder.group", i as u32);
            match first {
                Some(&kind) => {
                    if pass.button(id, rect, &label, on, "") && !on {
                        // The first empty slot, or failing that the first.
                        let order = fitting_order(registry, design, kind);
                        let empty = order.iter().find(|s| design.part(**s).is_none());
                        builder.turn_to(*empty.or(order.first()).unwrap_or(&FIRST_SLOT));
                        pass.scroll_to_top(CANDIDATES);
                        pass.scroll_to_top(ABOUT);
                    }
                }
                None => {
                    action_button(pass, id, rect, &label, false, "");
                }
            }
        }
        let slot = builder.slot;
        let heading = slot_name(&self.strings, registry, design, slot);
        let heading = pass.font().fit(&heading, PANEL - 6);
        pass.text(area.x + 3, area.y + 31, &heading, theme::HEADING);

        let ids: Vec<Id> = match slot.kind {
            SlotKind::Cpu => registry.cpu.keys().cloned().collect(),
            SlotKind::Cooler => registry.cooler.keys().cloned().collect(),
            SlotKind::Memory => registry.memory.keys().cloned().collect(),
            SlotKind::Card => registry
                .nic
                .keys()
                .chain(registry.controller.keys())
                .chain(registry.accelerator.keys())
                .cloned()
                .collect(),
            SlotKind::LffBay | SlotKind::SffBay | SlotKind::U2Bay | SlotKind::M2Slot => {
                registry.drive.keys().cloned().collect()
            }
            SlotKind::Psu => registry.psu.keys().cloned().collect(),
        };
        let strings = &self.strings;
        let offers = self.offers(world, ids, |id| {
            let reason = check(registry, design, slot, id).err()?;
            Some(say(strings, &reason))
        });
        let Some(builder) = &self.servers.builder else {
            return;
        };
        let candidate = builder.candidate.clone();
        let list = Rect::new(area.x, area.y + 41, PANEL, SMALL + 2 + 6 * TALL_ROW + 2);
        self.offer_list(pass, registry, list, &offers, candidate.as_ref());

        let Some(builder) = &mut self.servers.builder else {
            return;
        };
        let candidate = builder.candidate.clone();
        let fitted = design.part(slot);
        let text = Rect::new(
            area.x,
            list.bottom() + 2,
            PANEL,
            area.bottom() - list.bottom() - 2 - BUTTON - 2,
        );
        // The candidate, even if it is hidden from the list.
        let unfit = candidate.as_ref().and_then(|id| {
            not_sold(&self.strings, world, id).or_else(|| {
                let reason = check(registry, design, slot, id).err()?;
                Some(say(&self.strings, &reason))
            })
        });
        let strings = &self.strings;
        let mut rows = Vec::new();
        match &candidate {
            Some(id) => {
                wrapped(pass, text, name_of(registry, id), theme::HEADING, &mut rows);
                // What is fitted already only needs saying if it is at fault.
                let fault = found.faults.iter().find(|f| f.slot == slot);
                if fitted == Some(id) {
                    match fault {
                        Some(fault) => {
                            let why = say(strings, &fault.reason);
                            wrapped(pass, text, &why, theme::WARNING, &mut rows);
                        }
                        None => {
                            let line = strings.get("ui.builder.fitted");
                            wrapped(pass, text, &line, theme::TEXT, &mut rows);
                        }
                    }
                } else if let Some(why) = &unfit {
                    wrapped(pass, text, why, theme::WARNING, &mut rows);
                } else {
                    let mut trial = design.clone();
                    trial.set(slot, id.clone());
                    let after = report(registry, &trial);
                    let costs =
                        |d: &Design| world.game.shop().price(registry, d).unwrap_or_default();
                    let changes = words::changes(
                        strings,
                        (&found.figures, costs(design)),
                        (&after.figures, costs(&trial)),
                    );
                    let line = fill(strings, "ui.builder.with_this", &[&changes.join(", ")]);
                    wrapped(pass, text, &line, theme::TEXT, &mut rows);
                    for warning in &after.warnings {
                        if !found.warnings.contains(warning) {
                            let line =
                                strings.with("ui.builder.would_warn", &say(strings, warning));
                            wrapped(pass, text, &line, theme::WARNING, &mut rows);
                        }
                    }
                    for warning in &found.warnings {
                        if after.warnings.iter().all(|w| w.key != warning.key) {
                            let line = strings.with("ui.builder.would_fix", &say(strings, warning));
                            wrapped(pass, text, &line, theme::MONEY, &mut rows);
                        }
                    }
                }
                if let Some(part) = self.parts.get(id) {
                    if !part.description.is_empty() {
                        wrapped(pass, text, &part.description, theme::TEXT_SOFT, &mut rows);
                    }
                    wrapped(pass, text, &part.from, theme::TEXT_SOFT, &mut rows);
                }
            }
            None => {
                let line = strings.get("ui.builder.pick");
                wrapped(pass, text, &line, theme::TEXT_SOFT, &mut rows);
            }
        }
        text_area(pass, ABOUT, text, &rows);

        let y = area.bottom() - BUTTON;
        let place = |i: i32| Rect::new(area.x + 54 * i, y, 52, BUTTON);
        let usable = candidate.is_some() && unfit.is_none();
        let why = unfit.unwrap_or_default();
        let new = usable && fitted != candidate.as_ref();
        let id = WidgetId("builder.fit", 0);
        let tip = strings.get("ui.builder.fit_tip");
        let tip = if why.is_empty() { &tip } else { &why };
        if action_button(pass, id, place(0), &strings.get("ui.builder.fit"), new, tip)
            && let (Some(part), Some(design)) = (&candidate, &mut builder.design)
        {
            design.set(slot, part.clone());
            // On to the next empty slot of the kind, so a row fills quickly.
            let next = fitting_order(registry, design, slot.kind)
                .into_iter()
                .find(|s| design.part(*s).is_none());
            if let Some(next) = next {
                builder.slot = next;
            }
        }
        // Whether any free slot would take it.
        let room = candidate.as_ref().is_some_and(|part| {
            not_sold(strings, world, part).is_none()
                && design.clone().fill(registry, slot.kind, part, 1) == Ok(1)
        });
        let id = WidgetId("builder.fill", 0);
        let label = strings.get("ui.builder.fill");
        let tip = strings.get("ui.builder.fill_tip");
        if action_button(pass, id, place(1), &label, room, &tip)
            && let (Some(part), Some(design)) = (&candidate, &mut builder.design)
        {
            // There is room, so this cannot be refused.
            let _ = design.fill(registry, slot.kind, part, u8::MAX);
        }
        let id = WidgetId("builder.remove", 0);
        let label = strings.get("ui.builder.remove");
        if action_button(pass, id, place(2), &label, fitted.is_some(), "")
            && let Some(design) = &mut builder.design
        {
            design.remove(builder.slot);
        }
        let held = builder.pinned.is_some();
        let label = strings.get(if held {
            "ui.builder.unpin"
        } else {
            "ui.builder.pin"
        });
        let rect = Rect::new(area.x + 162, y, PANEL - 162, BUTTON);
        let tip = strings.get("ui.builder.pin_tip");
        if pass.button(WidgetId("builder.pin", 0), rect, &label, held, &tip) {
            builder.pinned = if held { None } else { candidate };
            if builder.pinned.is_some() {
                builder.notes = Notes::Compare;
            }
        }
    }

    /// Under the server: what is wrong with it, what it can do, or two parts
    /// side by side.
    fn notes(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        design: &Design,
        found: &Report,
    ) {
        let registry = world.registry;
        let Some(builder) = &mut self.servers.builder else {
            return;
        };
        let count = found.faults.len() + found.missing.len() + found.warnings.len();
        let tabs = [
            (
                Notes::Problems,
                self.strings.with("ui.builder.problems", &count.to_string()),
            ),
            (Notes::Figures, self.strings.get("ui.builder.figures")),
            (Notes::Compare, self.strings.get("ui.builder.compare")),
        ];
        for (i, (tab, label)) in tabs.into_iter().enumerate() {
            let rect = Rect::new(area.x + 92 * i as i32, area.y, 90, SMALL);
            let on = builder.notes == tab;
            let id = WidgetId("builder.notes_tab", i as u32);
            if pass.button(id, rect, &label, on, "") && !on {
                builder.notes = tab;
                pass.scroll_to_top(NOTES);
            }
        }
        let text = Rect::new(area.x, area.y + SMALL + 1, area.w, area.h - SMALL - 1);
        let strings = &self.strings;
        let mut rows = Vec::new();
        match builder.notes {
            Notes::Problems => {
                for fault in &found.faults {
                    let place = slot_name(strings, registry, design, fault.slot);
                    let line = format!("{place}: {}", say(strings, &fault.reason));
                    wrapped(pass, text, &line, theme::WARNING, &mut rows);
                }
                for reason in &found.missing {
                    wrapped(pass, text, &say(strings, reason), theme::HEADING, &mut rows);
                }
                for reason in &found.warnings {
                    wrapped(pass, text, &say(strings, reason), theme::TEXT, &mut rows);
                }
                if rows.is_empty() {
                    let line = strings.get("ui.builder.no_problems");
                    wrapped(pass, text, &line, theme::MONEY, &mut rows);
                }
                text_area(pass, NOTES, text, &rows);
            }
            Notes::Figures => {
                let lines = words::figures(strings, &found.figures);
                let half = lines.len().div_ceil(2);
                // Two columns.
                pass.list(
                    NOTES,
                    text,
                    opendc_ui::Font::LINE,
                    half,
                    None,
                    |pass, i, row, _| {
                        for (column, index) in [i, i + half].into_iter().enumerate() {
                            if let Some(line) = lines.get(index) {
                                let x = row.x + 3 + column as i32 * row.w / 2;
                                let line = pass.font().fit(line, row.w / 2 - 6);
                                pass.text(x, row.y + 2, &line, theme::TEXT);
                            }
                        }
                    },
                );
            }
            Notes::Compare => {
                let fitted = design.part(builder.slot);
                let against = builder.pinned.as_ref().or(fitted).cloned();
                match (builder.candidate.clone(), against) {
                    (Some(shown), Some(against)) if shown != against => {
                        self.compare(pass, text, &shown, &against);
                    }
                    _ => {
                        let line = strings.get("ui.builder.compare_how");
                        wrapped(pass, text, &line, theme::TEXT_SOFT, &mut rows);
                        text_area(pass, NOTES, text, &rows);
                    }
                }
            }
        }
    }

    /// Two parts side by side, with what differs picked out.
    fn compare(&self, pass: &mut Pass<'_>, area: Rect, left: &Id, right: &Id) {
        let (Some(a), Some(b)) = (self.parts.get(left), self.parts.get(right)) else {
            return;
        };
        let label_width = area.w * 3 / 10;
        let column = (area.w - label_width - 10) / 2;
        let mut rows: Vec<([String; 3], bool)> = Vec::new();
        let mut add = |pass: &Pass<'_>, cells: [&str; 3], differs: bool| {
            let widths = [label_width, column, column];
            let wrapped: Vec<Vec<String>> = cells
                .iter()
                .zip(widths)
                .map(|(cell, width)| pass.font().wrap(cell, width - 6))
                .collect();
            let lines = wrapped.iter().map(Vec::len).max().unwrap_or(0);
            for line in 0..lines {
                let cell = |i: usize| wrapped[i].get(line).cloned().unwrap_or_default();
                rows.push(([cell(0), cell(1), cell(2)], differs));
            }
        };
        add(pass, ["", &a.name, &b.name], false);
        let price = self.strings.get("ui.builder.price");
        add(pass, [&price, &a.price, &b.price], a.price != b.price);
        for (label, left, right) in side_by_side(a, b) {
            add(pass, [label, left, right], left != right);
        }
        pass.list(
            COMPARE,
            area,
            opendc_ui::Font::LINE,
            rows.len(),
            None,
            |pass, i, row, _| {
                let (cells, differs) = &rows[i];
                let color = if *differs {
                    theme::HEADING
                } else {
                    theme::TEXT
                };
                pass.text(row.x + 3, row.y + 2, &cells[0], theme::TEXT_SOFT);
                for (n, cell) in cells[1..].iter().enumerate() {
                    let x = row.x + 3 + label_width + column * n as i32;
                    pass.text(x, row.y + 2, cell, color);
                }
            },
        );
    }

    /// Along the bottom: power, price, delivery and what to do with it all.
    fn builder_bar(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        actions: &mut Vec<Action>,
    ) {
        let registry = world.registry;
        let strings = &self.strings;
        let Some(builder) = &mut self.servers.builder else {
            return;
        };
        let Some(design) = builder.design.clone() else {
            return;
        };
        let found = report(registry, &design);
        let y = area.bottom() - BUTTON;
        let problems = found.faults.len() + found.missing.len();
        let (status, color) = if problems > 0 {
            let count = problems.to_string();
            (strings.with("ui.builder.to_solve", &count), theme::WARNING)
        } else if found.warnings.is_empty() {
            (strings.get("ui.builder.ready"), theme::MONEY)
        } else {
            let count = found.warnings.len().to_string();
            (strings.with("ui.builder.warned", &count), theme::HEADING)
        };
        let (draws, gives) = (found.figures.max_w, found.figures.supply_w);
        let cost = price_of(world, &design);
        let wait = world
            .game
            .shop()
            .hurried(delivery_minutes(registry, &design));
        let wait = duration(strings, wait);
        let draws = draws.to_string();
        let facts = if gives == 0 {
            fill(
                strings,
                "ui.builder.facts_no_supply",
                &[&draws, &cost, &wait],
            )
        } else {
            let gives = gives.to_string();
            fill(strings, "ui.builder.facts", &[&draws, &gives, &cost, &wait])
        };
        pass.text(area.x + 3, y + 4, &facts, theme::TEXT);
        let x = area.x + 3 + pass.font().width(&facts) + 10;
        let helper = world.game.level_of(opendc_sim::Skill::Hardware) == Complexity::Technician;
        let room = if helper { 370 } else { 294 };
        let status = pass.font().fit(&status, area.right() - room - x);
        pass.text(x, y + 4, &status, color);
        if helper {
            let (date, trusted) = (world.game.date(), world.game.business().unlock_reputation());
            let finished = complete(registry, &design, date, trusted);
            let tip = strings.get(match &finished {
                Some(_) => "ui.builder.complete_tip",
                None => "ui.builder.complete_none",
            });
            let finished = finished.filter(|f| *f != design);
            let rect = Rect::new(area.right() - 366, y, 72, BUTTON);
            let label = strings.get("ui.builder.complete");
            let id = WidgetId("builder.complete", 0);
            if action_button(pass, id, rect, &label, finished.is_some(), &tip) && finished.is_some()
            {
                builder.design = finished;
            }
        }

        let place = |from: i32, w: i32| Rect::new(area.right() - from, y, w, BUTTON);
        let label = strings.get("ui.builder.arrays");
        let tip = strings.get("ui.builder.arrays_tip");
        if pass.button(
            WidgetId("builder.arrays", 0),
            place(290, 56),
            &label,
            false,
            &tip,
        ) {
            actions.push(Action::ShowArrays(None));
        }
        let label = strings.get("ui.builder.frame");
        let id = WidgetId("builder.frame", 0);
        if pass.button(id, place(232, 90), &label, false, "") {
            builder.stage = Stage::Case;
            (builder.candidate, builder.pinned) = (None, None);
            pass.scroll_to_top(CANDIDATES);
        }
        let changed =
            !builder.name.trim().is_empty() && (builder.number.is_none() || builder.unsaved());
        let id = WidgetId("builder.save", 0);
        let label = strings.get("ui.builder.save");
        if action_button(pass, id, place(140, 54), &label, changed, "") {
            actions.push(Action::Issue(Command::SaveDesign {
                number: builder.number,
                name: builder.name.clone(),
                design: design.clone(),
            }));
        }
        let stop = blocked(world, strings, &builder.name, &design, 1);
        let id = WidgetId("builder.order", 0);
        let label = strings.get("ui.builder.order");
        let tip = stop.clone().unwrap_or_default();
        if action_button(pass, id, place(84, 84), &label, stop.is_none(), &tip) {
            actions.push(Action::Issue(Command::OrderServers {
                name: builder.name.clone(),
                design,
                count: 1,
            }));
            self.servers.tab = Tab::Orders;
        }
    }
}

/// Every field either part has, with both values.
fn side_by_side<'a>(a: &'a Item, b: &'a Item) -> Vec<(&'a str, &'a str, &'a str)> {
    let find = |item: &'a Item, label: &str| {
        let found = item.details.iter().find(|(l, _)| l == label);
        found.map_or("-", |(_, value)| value.as_str())
    };
    let only_b = b
        .details
        .iter()
        .filter(|(label, _)| a.details.iter().all(|(l, _)| l != label));
    a.details
        .iter()
        .chain(only_b)
        .map(|(label, _)| (label.as_str(), find(a, label), find(b, label)))
        .collect()
}
