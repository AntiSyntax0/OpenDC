//! The window for cabling many things at once: picking them, looking over and
//! changing what would be run, and unplugging or replacing cables in bulk.

use std::collections::{BTreeMap, BTreeSet};
use std::hash::{DefaultHasher, Hash, Hasher};

use opendc_data::Id;
use opendc_data::defs::Medium;
use opendc_sim::plant::{
    BulkPlan, BulkRequest, CableChange, Choice, End, Gear, Kind, Link, LinkClass, LinkSpec, Need,
    Place, Plant, device_outlets,
};
use opendc_sim::{Command, Complexity, Quote};
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::finder::{self, Bar, By, Card};
use super::rack::standing_racks;
use super::servers::action_button;
use super::words::{fill, name_of};
use super::{Action, Hud, Screen, World};
use crate::catalog::{bandwidth, money, quantity};
use crate::gear::{end_label, label, label_of, medium_of, model};
use crate::scene::Mark;
use crate::strings::Strings;

/// The color of what is picked on the map.
const PICKED: opendc_render::Rgba = [80, 210, 255, 255];
const ROW: i32 = 13;
const BUTTON: i32 = 16;
const LEFT: i32 = 190;
const PREVIEW: i32 = 152;
const PICKS: WidgetId = WidgetId("bulk.picks", 0);
const PREVIEW_LIST: WidgetId = WidgetId("bulk.preview", 0);
const TARGETS: WidgetId = WidgetId("bulk.targets", 0);
const WAYS: WidgetId = WidgetId("bulk.ways", 0);
const CABLES: WidgetId = WidgetId("bulk.cables", 0);
const STRIPS: WidgetId = WidgetId("bulk.strips", 0);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Connect,
    Unplug,
    Replace,
}

/// What the player has picked and decided. It stays while the window is
/// closed.
pub struct BulkState {
    pub picked: BTreeSet<u32>,
    pub tab: Tab,
    /// The list on the left shows switches and strips to prefer.
    preferring: bool,
    power: bool,
    network: bool,
    redo: bool,
    switches: BTreeSet<u32>,
    strips: BTreeSet<u32>,
    pub(super) choices: BTreeMap<Need, Choice>,
    /// The row of the preview being looked at.
    pub(super) row: Option<Need>,
    /// Cables left out of unplugging or replacing.
    unticked: BTreeSet<u32>,
    /// The sort of cable to change the others to.
    change_to: Option<Id>,
    cache: Option<(u64, Worked)>,
    /// The corner of a box being pulled over the rack view.
    pub(super) boxing: Option<(i32, i32)>,
}

impl Default for BulkState {
    fn default() -> Self {
        Self {
            picked: BTreeSet::new(),
            tab: Tab::Connect,
            preferring: false,
            power: true,
            network: true,
            redo: false,
            switches: BTreeSet::new(),
            strips: BTreeSet::new(),
            choices: BTreeMap::new(),
            row: None,
            unticked: BTreeSet::new(),
            change_to: None,
            cache: None,
            boxing: None,
        }
    }
}

impl BulkState {
    fn request(&self) -> BulkRequest {
        BulkRequest {
            gear: self.picked.clone(),
            power: self.power,
            network: self.network,
            switches: self.switches.clone(),
            strips: self.strips.clone(),
            redo: self.redo,
        }
    }

    /// Adds to the picks what is not among them, or takes it away.
    pub fn toggle(&mut self, gear: u32) {
        if !self.picked.remove(&gear) {
            self.picked.insert(gear);
        }
    }

    /// Picks exactly these, with nothing decided about them yet.
    pub fn pick_only(&mut self, gear: impl IntoIterator<Item = u32>) {
        self.picked = gear.into_iter().collect();
        self.choices.clear();
        self.unticked.clear();
        self.row = None;
        self.preferring = false;
    }
}

/// What takes some working out, kept until something changes.
#[derive(Clone, Default)]
struct Worked {
    plan: BulkPlan,
    quote: Option<(Command, Quote)>,
    /// For the row being looked at: where else it could go, and the other ways
    /// to run the cable it has.
    targets: Vec<LinkSpec>,
    ways: Vec<LinkSpec>,
    /// The cables that unplugging or replacing would work on.
    cables: Vec<u32>,
    /// For changing sorts: what each cable would become.
    swaps: BTreeMap<u32, LinkSpec>,
    sorts: Vec<Id>,
    renew: Option<(Command, Quote)>,
}

/// What the plan depends on in the game, as one number.
fn fingerprint(world: &World<'_>, state: &BulkState) -> u64 {
    let mut hash = DefaultHasher::new();
    let game = world.game;
    (game.tick(), format!("{:?}", game.company().cash)).hash(&mut hash);
    (game.level_of(opendc_sim::Skill::Cabling) == Complexity::Expert).hash(&mut hash);
    for (id, link) in game.plant().links() {
        (id, link.installed, link.on, &link.cable).hash(&mut hash);
    }
    for (id, waiting) in game.plant().staged() {
        (id, waiting.replaces, waiting.link.has_parts).hash(&mut hash);
    }
    for (id, gear) in game.plant().gear() {
        (id, gear.installed, format!("{:?}", gear.place)).hash(&mut hash);
    }
    game.plant()
        .jobs()
        .map(|j| j.tasks.len())
        .sum::<usize>()
        .hash(&mut hash);
    for (stock, count) in game.plant().spares() {
        (format!("{stock:?}"), count).hash(&mut hash);
    }
    (&state.picked, state.power, state.network, state.redo).hash(&mut hash);
    (&state.switches, &state.strips, &state.unticked).hash(&mut hash);
    (state.row, state.tab as u8, &state.change_to).hash(&mut hash);
    format!("{:?}", state.choices).hash(&mut hash);
    hash.finish()
}

/// The racks' equipment that can be picked: rack by rack, highest first, with
/// the strips beside the rails last.
fn pickable(world: &World<'_>) -> Vec<(u32, u32)> {
    let plant = world.game.plant();
    let mut found = Vec::new();
    for rack in standing_racks(world.game) {
        let mut here: Vec<(u8, u8, u32)> = plant
            .mounted(rack)
            .map(|(id, g)| match g.place {
                Place::Rack { unit, .. } => (0, u8::MAX - unit, id),
                Place::Side { slot, .. } => (1, slot, id),
                _ => (2, 0, id),
            })
            .collect();
        here.sort_unstable();
        found.extend(here.into_iter().map(|h| (rack, h.2)));
    }
    found
}

fn kind_key(gear: &Gear) -> &'static str {
    match gear.kind {
        Kind::Server { .. } => "ui.bulk.kind.server",
        Kind::Switch(_) => "ui.bulk.kind.switch",
        Kind::Pdu(_) => "ui.bulk.kind.pdu",
        Kind::Client(_) => "ui.bulk.kind.client",
        _ => "ui.bulk.kind.other",
    }
}

/// The cables that unplugging and replacing work on: those on the picked
/// equipment, of the sorts asked for.
fn cables_of(world: &World<'_>, state: &BulkState) -> Vec<u32> {
    let picked = |end: End| end.gear().is_some_and(|g| state.picked.contains(&g));
    let plant = world.game.plant();
    // New cables that wait to go in are listed too, so that they can be
    // called off.
    let waiting = plant
        .staged()
        .filter(|_| state.tab == Tab::Unplug)
        .map(|(id, s)| (id, &s.link));
    plant
        .links()
        .chain(waiting)
        .filter(|(_, l)| picked(l.a) || picked(l.b))
        .filter(|(_, l)| match (l.a, l.b) {
            (End::Outlet { .. }, _) | (End::Breaker { .. }, _) => state.power,
            (End::Net { .. } | End::Uplink { .. }, _) => state.network,
            _ => false,
        })
        .map(|(id, _)| id)
        .collect()
}

/// A cable that is in or on its way in, and whether it is one that waits to
/// take another's place.
fn waiting_or_in(plant: &Plant, id: u32) -> Option<(&Link, bool)> {
    plant.link(id).map(|l| (l, false)).or_else(|| {
        let mut waiting = plant.staged();
        waiting
            .find(|&(n, _)| n == id)
            .map(|(_, s)| (&s.link, true))
    })
}

/// The sorts of cable that network cables can be.
fn data_sorts(world: &World<'_>) -> Vec<Id> {
    world
        .registry
        .cable
        .iter()
        .filter(|(_, c)| LinkClass::of(c.spec.item.medium) == LinkClass::Data)
        .map(|(id, _)| id.clone())
        .collect()
}

fn work_out(world: &World<'_>, state: &BulkState) -> Worked {
    let (registry, game) = (world.registry, world.game);
    let (plant, campus) = (game.plant(), game.campus());
    let mut worked = Worked::default();
    let quoted = |command: Command| {
        let quote = game.quote(registry, &command);
        (command, quote)
    };
    if state.tab == Tab::Connect {
        let request = state.request();
        let suggest = game.level_of(opendc_sim::Skill::Cabling) != Complexity::Expert;
        let date = game.date();
        worked.plan = plant.plan_bulk(registry, campus, date, &request, &state.choices, suggest);
        worked.quote = worked.plan.command().map(quoted);
        let row = state
            .row
            .and_then(|need| worked.plan.rows.iter().find(|r| r.need == need));
        if let Some(row) = row {
            worked.targets =
                plant.bulk_targets(registry, campus, date, &request, &worked.plan, row.need);
            if let Some((spec, _)) = &row.cable {
                worked.ways = plant.bulk_alternatives(
                    registry,
                    campus,
                    date,
                    &request,
                    &worked.plan,
                    row.need,
                    spec,
                );
            }
        }
        return worked;
    }
    worked.cables = cables_of(world, state);
    let ticked: Vec<u32> = worked
        .cables
        .iter()
        .copied()
        .filter(|c| !state.unticked.contains(c))
        .collect();
    if state.tab == Tab::Unplug {
        if !ticked.is_empty() {
            worked.quote = Some(quoted(Command::Disconnect { links: ticked }));
        }
        return worked;
    }
    let renew: Vec<u32> = ticked
        .iter()
        .copied()
        .filter(|&c| plant.link(c).is_some_and(|l| l.installed) && !plant.replacing_cable(c))
        .collect();
    if !renew.is_empty() {
        worked.renew = Some(quoted(Command::ReplaceCables { links: renew }));
    }
    worked.sorts = data_sorts(world);
    if let Some(sort) = &state.change_to {
        let swaps = plant.bulk_swap(registry, campus, &ticked, sort);
        worked.swaps = swaps
            .into_iter()
            .filter_map(|(id, spec)| spec.map(|s| (id, s)))
            .collect();
        if !worked.swaps.is_empty() {
            let command = Command::Recable {
                changes: ticked
                    .iter()
                    .filter_map(|c| {
                        worked.swaps.get(c).map(|new| CableChange {
                            link: new.clone(),
                            replaces: Some(*c),
                        })
                    })
                    .collect(),
            };
            worked.quote = Some(quoted(command));
        }
    }
    worked
}

/// What a row of the preview is short of.
fn need_label(strings: &Strings, world: &World<'_>, need: Need) -> String {
    let game = world.game;
    let name = label_of(strings, game, need.gear());
    match need {
        Need::Feed { .. } => strings.with("ui.bulk.need.feed", &name),
        Need::Cord { gear, inlet } => end_label(strings, game, End::Inlet { gear, inlet }),
        Need::Uplink { .. } => strings.with("ui.bulk.need.uplink", &name),
        Need::Network { .. } => strings.with("ui.bulk.need.network", &name),
    }
}

/// The end of a cable that is away from what needs it.
fn far_end(spec: &LinkSpec, need: Need) -> End {
    if spec.a.gear() == Some(need.gear()) {
        spec.b
    } else {
        spec.a
    }
}

/// The far end of a cable, with the side and phase of anything electrical.
fn target_label(strings: &Strings, world: &World<'_>, plan: &BulkPlan, end: End) -> String {
    let (registry, game) = (world.registry, world.game);
    let plant = game.plant();
    // Sides are lettered from A.
    let letter = |side: u8| char::from(b'A' + side.min(25)).to_string();
    match end {
        End::Breaker { panel, slot } => fill(
            strings,
            "ui.bulk.space",
            &[
                &label_of(strings, game, panel),
                &(u16::from(slot) + 1).to_string(),
                &(slot % 3 + 1).to_string(),
            ],
        ),
        End::Outlet { pdu, outlet } => {
            let mut text = end_label(strings, game, end);
            let found = plant.item(pdu).and_then(|g| match &g.kind {
                Kind::Pdu(part) => device_outlets(registry, plant.region(), part)
                    .get(usize::from(outlet))
                    .copied(),
                _ => None,
            });
            // The phase on the panel follows from where the strip's breaker
            // is, or is going to be.
            let planned = plan.rows.iter().find_map(|r| match &r.cable {
                Some((spec, _)) if r.need == (Need::Feed { pdu }) => Some(spec.a),
                _ => None,
            });
            let breaker =
                planned.or_else(|| plant.link_at(End::Input { pdu }).map(|(_, feed)| feed.a));
            if let (Some(found), Some(End::Breaker { slot, .. })) = (found, breaker) {
                let phase = (u16::from(slot) + u16::from(found.phase)) % 3 + 1;
                let side = plan
                    .strips
                    .iter()
                    .find(|s| s.pdu == pdu)
                    .and_then(|s| s.side);
                let key = if side.is_some() {
                    "ui.bulk.outlet_side"
                } else {
                    "ui.bulk.outlet_phase"
                };
                let mut values = vec![text.clone()];
                values.extend(side.map(letter));
                values.push(phase.to_string());
                let values: Vec<&str> = values.iter().map(String::as_str).collect();
                text = fill(strings, key, &values);
            }
            text
        }
        End::Uplink { port, .. } => {
            strings.with("ui.bulk.uplink_port", &(u32::from(port) + 1).to_string())
        }
        _ => end_label(strings, game, end),
    }
}

/// What a cable is made of: the cable, or its breaker, and any modules.
fn way_label(world: &World<'_>, spec: &LinkSpec) -> String {
    let registry = world.registry;
    if let Some(breaker) = &spec.breaker {
        return name_of(registry, breaker).to_owned();
    }
    let mut text = name_of(registry, &spec.cable).to_owned();
    // Two modules of one kind are named once.
    let mut modules: Vec<&Id> = spec.modules.iter().collect();
    modules.dedup();
    for module in modules {
        text.push_str(" + ");
        text.push_str(name_of(registry, module));
    }
    text
}

/// How fast a drafted cable would be, in words.
fn speed_label(world: &World<'_>, link: &Link) -> Option<String> {
    if medium_of(world.registry, &link.cable) == Medium::Feed {
        return None;
    }
    world
        .game
        .plant()
        .link_speed(world.registry, world.game.campus(), link)
        .map(|mbps| bandwidth(mbps.into()))
}

/// A check box in a list.
fn tick_box(pass: &mut Pass<'_>, x: i32, y: i32, on: bool) {
    pass.bevel(Rect::new(x, y, 9, 9), theme::WELL, false);
    if on {
        pass.fill(Rect::new(x + 2, y + 2, 5, 5), theme::MONEY);
    }
}

impl Hud {
    /// Opens the cabling window on everything mounted in a rack.
    pub fn cable_rack(&mut self, world: &World<'_>, rack: u32) -> Action {
        self.bulk
            .pick_only(world.game.plant().mounted(rack).map(|g| g.0));
        self.bulk.tab = Tab::Connect;
        Action::Open(Screen::Cabling)
    }

    /// Adds the equipment of some racks to the picks. A single rack that is
    /// all picked already is taken out again.
    pub fn pick_racks(&mut self, world: &World<'_>, racks: &[u32]) -> Vec<Action> {
        let gear: Vec<u32> = racks
            .iter()
            .flat_map(|&rack| world.game.plant().mounted(rack).map(|g| g.0))
            .collect();
        if gear.is_empty() {
            return Vec::new();
        }
        if racks.len() == 1 && gear.iter().all(|g| self.bulk.picked.contains(g)) {
            for id in gear {
                self.bulk.picked.remove(&id);
            }
            return Vec::new();
        }
        self.bulk.picked.extend(gear);
        vec![Action::Open(Screen::Cabling)]
    }

    /// The tiles of the racks with something picked in them, while the
    /// cabling window is open.
    pub fn pick_marks(&self, world: &World<'_>) -> Vec<Mark> {
        let plant = world.game.plant();
        let tiles: BTreeSet<_> = self
            .bulk
            .picked
            .iter()
            .filter_map(|&g| plant.tile_of(g))
            .collect();
        tiles
            .into_iter()
            .map(|tile| Mark::Tile(tile, PICKED))
            .collect()
    }

    pub(super) fn cabling_window(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        actions: &mut Vec<Action>,
    ) {
        let title = self.strings.get("ui.window.cabling");
        let area = pass.window(Screen::Cabling.id(), &title, theme::TITLE_BLUE);
        self.forget_unpickable(world);

        for (i, (tab, key)) in [
            (Tab::Connect, "ui.bulk.tab.connect"),
            (Tab::Unplug, "ui.bulk.tab.unplug"),
            (Tab::Replace, "ui.bulk.tab.replace"),
        ]
        .into_iter()
        .enumerate()
        {
            let rect = Rect::new(area.x + 63 * i as i32, area.y, 61, BUTTON);
            let on = self.bulk.tab == tab;
            let id = WidgetId("bulk.tab", i as u32);
            if pass.button(id, rect, &self.strings.get(key), on, "") {
                self.bulk.tab = tab;
                self.bulk.preferring = false;
            }
        }
        let right = area.x + LEFT + 4;
        let connecting = self.bulk.tab == Tab::Connect;
        let state = &mut self.bulk;
        let mut toggles: Vec<(&str, &mut bool)> =
            vec![("power", &mut state.power), ("network", &mut state.network)];
        if connecting {
            toggles.push(("redo", &mut state.redo));
        }
        for (i, (name, on)) in toggles.into_iter().enumerate() {
            let rect = Rect::new(right + 82 * i as i32, area.y, 80, BUTTON);
            let label = self.strings.get(&format!("ui.bulk.{name}"));
            let tip = self.strings.get(&format!("ui.bulk.{name}_tip"));
            let id = WidgetId("bulk.what", i as u32);
            if pass.button(id, rect, &label, *on, &tip) {
                *on = !*on;
            }
        }

        let below = area.y + BUTTON + 3;
        let left = Rect::new(area.x, below, LEFT, area.bottom() - below);
        self.pick_list(pass, world, left);

        let key = fingerprint(world, &self.bulk);
        let worked = match self.bulk.cache.take() {
            Some((old, worked)) if old == key => worked,
            _ => work_out(world, &self.bulk),
        };
        let rest = Rect::new(right, below, area.right() - right, area.bottom() - below);
        if self.bulk.picked.is_empty() {
            let text = self.strings.get("ui.bulk.nothing_picked");
            for (i, line) in pass.font().wrap(&text, rest.w - 8).iter().enumerate() {
                pass.text(rest.x + 4, rest.y + 4 + 10 * i as i32, line, theme::TEXT);
            }
        } else {
            match self.bulk.tab {
                Tab::Connect => self.preview(pass, world, rest, &worked, actions),
                Tab::Unplug | Tab::Replace => {
                    self.cable_list(pass, world, rest, &worked, actions);
                }
            }
        }
        self.bulk.cache = Some((key, worked));
    }

    /// Drops picks and preferences of things that have gone.
    fn forget_unpickable(&mut self, world: &World<'_>) {
        let plant = world.game.plant();
        let there = |id: &u32| plant.rack_of(*id).is_some() && plant.item(*id).is_some();
        self.bulk.picked.retain(there);
        self.bulk.switches.retain(there);
        self.bulk.strips.retain(there);
        self.bulk
            .unticked
            .retain(|&link| waiting_or_in(plant, link).is_some());
    }

    /// The list of equipment, to pick from or to prefer.
    fn pick_list(&mut self, pass: &mut Pass<'_>, world: &World<'_>, area: Rect) {
        let strings = &self.strings;
        let (registry, plant) = (world.registry, world.game.plant());
        let mut top = area.y;
        if self.bulk.tab == Tab::Connect {
            for (i, (preferring, key)) in [(false, "ui.bulk.picking"), (true, "ui.bulk.preferring")]
                .into_iter()
                .enumerate()
            {
                let rect = Rect::new(area.x + 96 * i as i32, top, 94, BUTTON - 2);
                let on = self.bulk.preferring == preferring;
                let tip = strings.get(&format!("{key}_tip"));
                let id = WidgetId("bulk.list", i as u32);
                if pass.button(id, rect, &strings.get(key), on, &tip) {
                    self.bulk.preferring = preferring;
                }
            }
            top += BUTTON;
        }
        let preferring = self.bulk.preferring;
        let items: Vec<(u32, u32)> = pickable(world)
            .into_iter()
            .filter(|&(_, id)| {
                !preferring
                    || plant
                        .item(id)
                        .is_some_and(|g| matches!(g.kind, Kind::Switch(_) | Kind::Pdu(_)))
            })
            .collect();
        let cards: Vec<Card> = items
            .iter()
            .filter_map(|&(rack, id)| {
                let gear = plant.item(id)?;
                let alone = BulkRequest {
                    gear: BTreeSet::from([id]),
                    power: true,
                    network: true,
                    ..BulkRequest::default()
                };
                let needs = plant.bulk_needs(registry, &alone);
                let mut states = Vec::new();
                if needs.iter().any(|n| n.is_power()) {
                    states.push((0, strings.get("ui.bulk.state.power")));
                }
                if needs.iter().any(|n| !n.is_power()) {
                    states.push((1, strings.get("ui.bulk.state.network")));
                }
                if needs.is_empty() {
                    states.push((2, strings.get("ui.bulk.state.cabled")));
                }
                let rack_number = plant.item(rack).map_or(0, |r| r.number);
                Some(Card {
                    name: label(strings, gear),
                    words: model(registry, gear).to_owned(),
                    tags: vec![
                        vec![(rack_number.into(), label_of(strings, world.game, rack))],
                        vec![(0, strings.get(kind_key(gear)))],
                        states,
                    ],
                    keys: Vec::new(),
                })
            })
            .collect();
        let filters = finder::names(strings, &["rack", "kind", "cabling"]);
        let sorts = [
            finder::sort(strings, "listed", By::Given),
            finder::sort(strings, "name", By::Name),
        ];
        let bar = Bar {
            filters: &filters,
            sorts: &sorts,
        };
        let name = if preferring {
            "bulk.prefer"
        } else {
            "bulk.pick"
        };
        let upper = Rect::new(area.x, top, area.w, area.bottom() - top - BUTTON - 2);
        let found = finder::find(
            pass,
            strings,
            &mut self.finds,
            name,
            "bulk.find",
            upper,
            &bar,
            &cards,
        );
        if found.changed {
            pass.scroll_to_top(PICKS);
        }
        let shown: Vec<(u32, u32)> = found.shown.iter().map(|&i| items[i]).collect();
        let state = &self.bulk;
        let clicked = pass.list(
            PICKS,
            found.rest,
            ROW,
            shown.len(),
            Some(usize::MAX),
            |pass, i, row, _| {
                let (rack, id) = shown[i];
                let Some(gear) = plant.item(id) else {
                    return;
                };
                let on = if preferring {
                    state.switches.contains(&id) || state.strips.contains(&id)
                } else {
                    state.picked.contains(&id)
                };
                tick_box(pass, row.x + 3, row.y + 2, on);
                let rack = label_of(strings, world.game, rack);
                let rack = pass.font().fit(&rack, 56);
                let width = pass.font().width(&rack);
                pass.text(row.right() - width - 3, row.y + 3, &rack, theme::TEXT_SOFT);
                let name = pass.font().fit(&label(strings, gear), row.w - width - 22);
                pass.text(row.x + 16, row.y + 3, &name, theme::TEXT);
            },
        );
        if found.shown.is_empty() {
            finder::nothing(pass, strings, found.rest);
        }
        if let Some(i) = clicked {
            let id = shown[i].1;
            match plant.item(id).map(|g| &g.kind) {
                Some(Kind::Switch(_)) if preferring => {
                    if !self.bulk.switches.remove(&id) {
                        self.bulk.switches.insert(id);
                    }
                }
                Some(Kind::Pdu(_)) if preferring => {
                    if !self.bulk.strips.remove(&id) {
                        self.bulk.strips.insert(id);
                    }
                }
                _ => self.bulk.toggle(id),
            }
        }
        let y = area.bottom() - BUTTON;
        let every = Rect::new(area.x, y, 116, BUTTON);
        let none = Rect::new(area.x + 118, y, area.w - 118, BUTTON);
        if preferring {
            let any = !self.bulk.switches.is_empty() || !self.bulk.strips.is_empty();
            let text = strings.get("ui.bulk.prefer_any");
            let id = WidgetId("bulk.any", 0);
            if action_button(pass, id, area_row(area, y), &text, any, "") {
                self.bulk.switches.clear();
                self.bulk.strips.clear();
            }
            return;
        }
        let text = strings.with("ui.bulk.select_shown", &shown.len().to_string());
        let id = WidgetId("bulk.all", 0);
        if action_button(pass, id, every, &text, !shown.is_empty(), "") {
            self.bulk.picked.extend(shown.iter().map(|s| s.1));
        }
        let text = strings.get("ui.bulk.clear");
        let id = WidgetId("bulk.clear", 0);
        if action_button(pass, id, none, &text, !self.bulk.picked.is_empty(), "") {
            self.bulk.pick_only([]);
        }
    }

    /// What would be run, with the means to change it.
    fn preview(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        worked: &Worked,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let expert = world.game.level_of(opendc_sim::Skill::Cabling) == Complexity::Expert;
        let plan = &worked.plan;
        let list = Rect::new(area.x, area.y, area.w, PREVIEW);
        let selected = plan.rows.iter().position(|r| Some(r.need) == self.bulk.row);
        let mut ticked = None;
        let plant = world.game.plant();
        let has_cable = |need: Need| match need {
            Need::Cord { gear, inlet } => plant.link_at(End::Inlet { gear, inlet }).is_some(),
            Need::Network { gear } => !plant.needs_network_cable(world.registry, gear),
            Need::Feed { .. } | Need::Uplink { .. } => false,
        };
        let clicked = pass.list(
            PREVIEW_LIST,
            list,
            ROW,
            plan.rows.len(),
            Some(selected.unwrap_or(usize::MAX)),
            |pass, i, row, _| {
                let found = &plan.rows[i];
                let chosen = selected == Some(i);
                let ink = if chosen {
                    theme::TEXT_LIGHT
                } else {
                    theme::TEXT
                };
                let tick = Rect::new(row.x, row.y, 15, row.h);
                tick_box(pass, row.x + 3, row.y + 2, !found.left_out);
                let id = WidgetId("bulk.tick", i as u32);
                let tip = strings.get("ui.bulk.tick_tip");
                if pass.region(id, tick, &tip).1 {
                    ticked = Some(found.need);
                }
                let need = need_label(strings, world, found.need);
                let need = pass.font().fit(&need, 150);
                pass.text(row.x + 16, row.y + 3, &need, ink);
                let x = row.x + 170;
                let (text, color) = match (&found.cable, found.problem) {
                    _ if found.left_out => (strings.get("ui.bulk.left_out"), theme::TEXT_SOFT),
                    (_, Some(error)) => (strings.get(error.key()), theme::WARNING),
                    (Some((spec, _)), None) => {
                        let end = far_end(spec, found.need);
                        (target_label(strings, world, plan, end), ink)
                    }
                    (None, None) if has_cable(found.need) => {
                        (strings.get("ui.bulk.stays"), theme::TEXT_SOFT)
                    }
                    (None, None) if expert => (strings.get("ui.bulk.choose"), theme::WARNING),
                    (None, None) => (strings.get("ui.bulk.nowhere"), theme::WARNING),
                };
                let color = if chosen { theme::TEXT_LIGHT } else { color };
                let mut room = row.right() - x - 3;
                if let (Some((_, link)), false) = (&found.cable, found.left_out) {
                    let length = crate::locale::metres(link.length_m.into());
                    let width = pass.font().width(&length);
                    pass.text(row.right() - width - 3, row.y + 3, &length, color);
                    room -= width + 6;
                }
                let text = pass.font().fit(&text, room);
                pass.text(x, row.y + 3, &text, color);
            },
        );
        if plan.rows.is_empty() {
            let text = strings.get("ui.bulk.nothing_to_do");
            pass.text(list.x + 4, list.y + 4, &text, theme::TEXT_SOFT);
        }
        if let Some(need) = ticked {
            let left_out = self.bulk.choices.get(&need) == Some(&Choice::LeaveOut);
            if left_out {
                self.bulk.choices.remove(&need);
            } else {
                self.bulk.choices.insert(need, Choice::LeaveOut);
            }
        } else if let Some(i) = clicked {
            let need = plan.rows[i].need;
            self.bulk.row = (self.bulk.row != Some(need)).then_some(need);
        }

        let foot = area.bottom() - BUTTON;
        let editor = Rect::new(area.x, list.bottom() + 3, area.w, foot - list.bottom() - 17);
        match selected.map(|i| &plan.rows[i]) {
            Some(row) => self.editor(pass, world, editor, worked, row.need),
            None => self.strip_loads(pass, world, editor, plan),
        }

        let strings = &self.strings;
        let count = plan.specs().len();
        let missing = plan
            .rows
            .iter()
            .filter(|r| !r.left_out && r.cable.is_none() && !has_cable(r.need))
            .count();
        let mut summary = if plan.replaces.is_empty() {
            strings.with("ui.bulk.summary", &count.to_string())
        } else {
            fill(
                strings,
                "ui.bulk.summary_change",
                &[&count.to_string(), &plan.replaces.len().to_string()],
            )
        };
        if missing > 0 {
            summary = format!(
                "{summary} {}",
                strings.with("ui.bulk.still_missing", &missing.to_string())
            );
        }
        let error = worked.quote.as_ref().and_then(|q| q.1.error);
        let (summary, color) = match error {
            Some(error) => (strings.get(error.key()), theme::WARNING),
            None => (summary, theme::TEXT),
        };
        let summary = pass.font().fit(&summary, area.w - 4);
        pass.text(area.x + 2, foot - 11, &summary, color);

        let reset = Rect::new(area.x, foot, 130, BUTTON);
        let key = if expert {
            "ui.bulk.start_over"
        } else {
            "ui.bulk.suggest_again"
        };
        let id = WidgetId("bulk.reset", 0);
        let any = !self.bulk.choices.is_empty();
        if action_button(pass, id, reset, &strings.get(key), any, "") {
            self.bulk.choices.clear();
        }
        let run = Rect::new(area.x + 134, foot, area.w - 134, BUTTON);
        let cost = worked.quote.as_ref().map(|q| money(q.1.cost));
        let text = fill(
            strings,
            "ui.bulk.run",
            &[&count.to_string(), cost.as_deref().unwrap_or("-")],
        );
        let enabled = worked.quote.is_some() && error.is_none();
        let tip = strings.get("ui.bulk.run_tip");
        let id = WidgetId("bulk.run", 0);
        if action_button(pass, id, run, &text, enabled, &tip)
            && let Some((command, _)) = &worked.quote
        {
            actions.push(Action::Issue(command.clone()));
            self.bulk.choices.clear();
            self.bulk.row = None;
            self.bulk.redo = false;
        }
    }

    /// Where the picked row could go instead, and with what.
    fn editor(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        worked: &Worked,
        need: Need,
    ) {
        let strings = &self.strings;
        let plan = &worked.plan;
        let Some(row) = plan.rows.iter().find(|r| r.need == need) else {
            return;
        };
        let now = row.cable.as_ref().map(|c| &c.0);
        let split = area.w / 2 + 10;
        let left = Rect::new(area.x, area.y + 11, split - 2, area.h - 11);
        let right = Rect::new(area.x + split, area.y + 11, area.w - split, area.h - 11);
        let heading = strings.with("ui.bulk.goes_to", &worked.targets.len().to_string());
        pass.text(left.x + 2, area.y + 1, &heading, theme::HEADING);
        let heading = if matches!(need, Need::Feed { .. }) {
            strings.get("ui.bulk.breaker")
        } else {
            strings.get("ui.bulk.with")
        };
        pass.text(right.x + 2, area.y + 1, &heading, theme::HEADING);
        let at = now.and_then(|now| {
            worked
                .targets
                .iter()
                .position(|t| far_end(t, need) == far_end(now, need))
        });
        let target = pass.list(
            TARGETS,
            left,
            ROW,
            worked.targets.len(),
            Some(at.unwrap_or(usize::MAX)),
            |pass, i, line, _| {
                let end = far_end(&worked.targets[i], need);
                let text = target_label(strings, world, plan, end);
                let text = pass.font().fit(&text, line.w - 6);
                let ink = if at == Some(i) {
                    theme::TEXT_LIGHT
                } else {
                    theme::TEXT
                };
                pass.text(line.x + 3, line.y + 3, &text, ink);
            },
        );
        if worked.targets.is_empty() {
            let text = strings.get("ui.bulk.no_targets");
            for (i, line) in pass.font().wrap(&text, left.w - 8).iter().enumerate() {
                let y = left.y + 4 + 10 * i as i32;
                pass.text(left.x + 4, y, line, theme::TEXT_SOFT);
            }
        }
        let using = now.and_then(|now| {
            worked.ways.iter().position(|w| {
                w.cable == now.cable && w.breaker == now.breaker && {
                    let mut a: Vec<&Id> = w.modules.iter().collect();
                    let mut b: Vec<&Id> = now.modules.iter().collect();
                    a.sort_unstable();
                    b.sort_unstable();
                    a == b
                }
            })
        });
        let way = pass.list(
            WAYS,
            right,
            ROW,
            worked.ways.len(),
            Some(using.unwrap_or(usize::MAX)),
            |pass, i, line, hovered| {
                let spec = &worked.ways[i];
                let full = way_label(world, spec);
                let mut text = full.clone();
                if let Ok(link) =
                    world
                        .game
                        .plant()
                        .draft(world.registry, world.game.campus(), spec)
                    && let Some(speed) = speed_label(world, &link)
                {
                    text = format!("{speed}: {text}");
                }
                if hovered {
                    pass.hint(&full);
                }
                let text = pass.font().fit(&text, line.w - 6);
                let ink = if using == Some(i) {
                    theme::TEXT_LIGHT
                } else {
                    theme::TEXT
                };
                pass.text(line.x + 3, line.y + 3, &text, ink);
            },
        );
        if now.is_none() {
            let text = strings.get("ui.bulk.target_first");
            for (i, line) in pass.font().wrap(&text, right.w - 8).iter().enumerate() {
                let y = right.y + 4 + 10 * i as i32;
                pass.text(right.x + 4, y, line, theme::TEXT_SOFT);
            }
        }
        if let Some(i) = way {
            self.bulk
                .choices
                .insert(need, Choice::Run(worked.ways[i].clone()));
        } else if let Some(i) = target {
            let spec = worked.targets[i].clone();
            // With nothing else to decide about this one, on to the next that
            // is waiting.
            let (plant, campus) = (world.game.plant(), world.game.campus());
            let request = self.bulk.request();
            let decided = plant
                .bulk_alternatives(
                    world.registry,
                    campus,
                    world.game.date(),
                    &request,
                    plan,
                    need,
                    &spec,
                )
                .len()
                <= 1;
            self.bulk.choices.insert(need, Choice::Run(spec));
            if world.game.level_of(opendc_sim::Skill::Cabling) == Complexity::Expert && decided {
                let waiting = |r: &&opendc_sim::plant::BulkRow| {
                    r.need != need && !r.left_out && r.cable.is_none()
                };
                let next = plan
                    .rows
                    .iter()
                    .filter(waiting)
                    .find(|r| r.need > need)
                    .or_else(|| plan.rows.iter().find(waiting));
                if let Some(next) = next {
                    self.bulk.row = Some(next.need);
                    let at = plan.rows.iter().position(|r| r.need == next.need);
                    if let Some(at) = at {
                        pass.scroll_to(PREVIEW_LIST, at.saturating_sub(3));
                    }
                    pass.scroll_to_top(TARGETS);
                }
            }
        }
    }

    /// How loaded each strip would be, and how to change the preview.
    fn strip_loads(&self, pass: &mut Pass<'_>, world: &World<'_>, area: Rect, plan: &BulkPlan) {
        let strings = &self.strings;
        let hint = strings.get("ui.bulk.pick_row");
        pass.text(area.x + 2, area.y + 1, &hint, theme::TEXT_SOFT);
        if plan.strips.is_empty() {
            return;
        }
        let list = Rect::new(area.x, area.y + 11, area.w, area.h - 11);
        pass.list(
            STRIPS,
            list,
            ROW,
            plan.strips.len(),
            None,
            |pass, i, row, _| {
                let strip = &plan.strips[i];
                let rack = world.game.plant().rack_of(strip.pdu);
                let name = format!(
                    "{}, {}",
                    rack.map_or_else(String::new, |r| label_of(strings, world.game, r)),
                    label_of(strings, world.game, strip.pdu)
                );
                let side = match strip.side {
                    Some(side) => {
                        strings.with("ui.bulk.side", &char::from(b'A' + side.min(25)).to_string())
                    }
                    None => strings.get("ui.bulk.no_side"),
                };
                let watts = quantity("watts", strip.watts.into());
                let text = fill(strings, "ui.bulk.strip", &[&name, &side, &watts]);
                let text = pass.font().fit(&text, row.w - 6);
                let color = if strip.side.is_some() {
                    theme::TEXT
                } else {
                    theme::WARNING
                };
                pass.text(row.x + 3, row.y + 3, &text, color);
            },
        );
    }

    /// The cables on what is picked, to unplug or replace.
    fn cable_list(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        worked: &Worked,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let plant = world.game.plant();
        let replacing = self.bulk.tab == Tab::Replace;
        let buttons = if replacing { 3 } else { 1 };
        let foot = area.bottom() - buttons * (BUTTON + 2) - 24;
        let list = Rect::new(area.x, area.y, area.w, foot - area.y);
        let state = &self.bulk;
        let cables = &worked.cables;
        let clicked = pass.list(
            CABLES,
            list,
            ROW,
            cables.len(),
            Some(usize::MAX),
            |pass, i, row, hovered| {
                let id = cables[i];
                let Some((link, waiting)) = waiting_or_in(plant, id) else {
                    return;
                };
                let ticked = !state.unticked.contains(&id);
                tick_box(pass, row.x + 3, row.y + 2, ticked);
                let ends = fill(
                    strings,
                    "ui.bulk.between",
                    &[
                        &end_label(strings, world.game, link.a),
                        &end_label(strings, world.game, link.b),
                    ],
                );
                let mut sort = name_of(world.registry, &link.cable).to_owned();
                let mut color = theme::TEXT_SOFT;
                if waiting {
                    sort = strings.with("ui.bulk.waiting", &sort);
                    color = theme::HEADING;
                }
                if replacing && ticked && state.change_to.is_some() {
                    if let Some(new) = worked.swaps.get(&id) {
                        sort = name_of(world.registry, &new.cable).to_owned();
                        color = theme::HEADING;
                    } else {
                        sort = strings.get("ui.bulk.stays");
                    }
                }
                if hovered {
                    pass.hint(&format!("{ends}. {sort}"));
                }
                let sort = pass.font().fit(&sort, 130);
                let width = pass.font().width(&sort);
                pass.text(row.right() - width - 3, row.y + 3, &sort, color);
                let ends = pass.font().fit(&ends, row.w - width - 24);
                pass.text(row.x + 16, row.y + 3, &ends, theme::TEXT);
            },
        );
        if cables.is_empty() {
            let text = strings.get("ui.bulk.no_cables");
            pass.text(list.x + 4, list.y + 4, &text, theme::TEXT_SOFT);
        }
        if let Some(i) = clicked {
            let id = cables[i];
            if !self.bulk.unticked.remove(&id) {
                self.bulk.unticked.insert(id);
            }
        }
        let ticked = cables
            .iter()
            .filter(|c| !self.bulk.unticked.contains(c))
            .count();
        let half = area.w / 2;
        let mut y = foot + 3;
        let all = Rect::new(area.x, y, half - 1, BUTTON - 2);
        let id = WidgetId("bulk.tick_all", 0);
        let text = strings.get("ui.bulk.tick_all");
        if action_button(pass, id, all, &text, ticked < cables.len(), "") {
            self.bulk.unticked.clear();
        }
        let none = Rect::new(area.x + half + 1, y, area.w - half - 1, BUTTON - 2);
        let id = WidgetId("bulk.tick_none", 0);
        let text = strings.get("ui.bulk.tick_none");
        if action_button(pass, id, none, &text, ticked > 0, "") {
            self.bulk.unticked.extend(cables.iter().copied());
        }
        y += BUTTON + 1;

        // A button for a command that has been quoted, with why not.
        let mut offer = |pass: &mut Pass<'_>,
                         y: i32,
                         number: u32,
                         key: &str,
                         quoted: &Option<(Command, Quote)>| {
            let count = match quoted {
                Some((Command::Disconnect { links }, _))
                | Some((Command::ReplaceCables { links }, _)) => links.len(),
                Some((Command::Recable { changes }, _)) => changes.len(),
                _ => 0,
            };
            let cost = quoted.as_ref().map(|q| money(q.1.cost));
            let mut values = vec![count.to_string()];
            if replacing {
                values.push(cost.unwrap_or_else(|| "-".to_owned()));
            }
            let values: Vec<&str> = values.iter().map(String::as_str).collect();
            let text = fill(strings, key, &values);
            let error = quoted.as_ref().and_then(|q| q.1.error);
            let tip = match error {
                Some(error) => strings.get(error.key()),
                None => strings.get(&format!("{key}_tip")),
            };
            let enabled = quoted.is_some() && error.is_none();
            let id = WidgetId("bulk.do", number);
            let rect = Rect::new(area.x, y, area.w, BUTTON);
            if action_button(pass, id, rect, &text, enabled, &tip)
                && let Some((command, _)) = quoted
            {
                actions.push(Action::Issue(command.clone()));
            }
        };
        if !replacing {
            offer(pass, y, 0, "ui.bulk.unplug", &worked.quote);
            return;
        }
        offer(pass, y, 1, "ui.bulk.renew", &worked.renew);
        y += BUTTON + 2;
        let sort = self.bulk.change_to.as_ref();
        let label = sort.map_or_else(
            || strings.get("ui.bulk.change_pick"),
            |s| strings.with("ui.bulk.change_picked", name_of(world.registry, s)),
        );
        let rect = Rect::new(area.x, y, area.w, BUTTON);
        let id = WidgetId("bulk.sort", 0);
        let tip = strings.get("ui.bulk.change_pick_tip");
        if pass.button(id, rect, &label, false, &tip) {
            let at = sort.and_then(|s| worked.sorts.iter().position(|o| o == s));
            let next = at.map_or(0, |at| at + 1);
            self.bulk.change_to = worked.sorts.get(next).cloned();
        }
        y += BUTTON + 2;
        offer(pass, y, 2, "ui.bulk.change", &worked.quote);
    }
}

/// A strip across the whole of an area.
fn area_row(area: Rect, y: i32) -> Rect {
    Rect::new(area.x, y, area.w, BUTTON)
}
