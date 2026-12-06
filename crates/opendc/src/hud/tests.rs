use opendc_render::Frame;
use opendc_ui::{Event, TOOLTIP_DELAY_MS};

use super::mods as mods_tab;
use super::*;
use crate::clock::Clock;
use crate::{art, mods};

pub(super) struct Harness {
    pub ui: Ui,
    pub hud: Hud,
    art: Interface,
    pub registry: Registry,
    pub clock: Clock,
    tool: Option<Tool>,
    pub picking: bool,
    /// The tile that the pointer is over on the heat map.
    heat_over: Option<(i32, i32)>,
    jukebox: crate::audio::Jukebox,
}

impl Harness {
    pub fn new() -> Self {
        let (outcome, unreadable) = mods::load_bundled().unwrap();
        let art = art::build(&outcome.registry).unwrap().interface;
        let mut ui = Ui::new(TOOLBAR_HEIGHT, STATUS_HEIGHT);
        ui.set_screen((640, 360));
        let hud = Hud::new(&outcome, &unreadable);
        let registry = outcome.registry;
        let start = starts(&registry)[0].clone();
        let region = crate::usual_region();
        let clock = Clock::new(&registry, &start, &region, Default::default(), 8 * 60).unwrap();
        Self {
            ui,
            hud,
            art,
            registry,
            clock,
            tool: None,
            picking: false,
            heat_over: None,
            jukebox: Default::default(),
        }
    }

    fn sound(&self) -> crate::settings::SoundSettings {
        Default::default()
    }

    pub fn pass(&mut self, event: Event, now: u64) -> Vec<Action> {
        let info = plain_info(self);
        let world = World {
            registry: &self.registry,
            game: self.clock.game(),
            real: self.clock.game(),
        };
        let mut frame = Frame::new([0; 4], 1);
        let (hud, art) = (&mut self.hud, &self.art);
        self.ui.pass(event, now, &art.skin, &mut frame, |pass| {
            hud.build(pass, art, &info, &world)
        })
    }

    pub fn click(&mut self, at: (i32, i32)) -> Vec<Action> {
        self.ui.pointer_moved(Some(at));
        self.pass(Event::Press, 0);
        self.pass(Event::Release, 0)
    }
}

/// What the interface is told when nothing in particular is going on.
fn plain_info(h: &Harness) -> Info {
    Info {
        jukebox: h.jukebox.clone(),
        date: "2027-01-01   08:00".into(),
        cash: "$40,000".into(),
        levels: Default::default(),
        to_separate: 0,
        currency_choice: None,
        units_choice: None,
        speed: Speed::Normal,
        walls: WallMode::Cutaway,
        day_night: true,
        heat: h.heat_over.is_some(),
        scale_choice: None,
        turn_with: crate::settings::TurnWith::default(),
        menu: None,
        can_continue: true,
        language: None,
        pause_on_join: false,
        graphics: Default::default(),
        autosave: Default::default(),
        alerts: Default::default(),
        money: opendc_sim::Money::from_units(40_000),
        vision: Default::default(),
        fps: None,
        screen_sizes: Vec::new(),
        room_names: crate::settings::RoomNames::default(),
        room_tags: Vec::new(),
        rack_names: None,
        scale_percent: 100,
        scale_trial: Some(9),
        tile: h.heat_over,
        tool: h.tool.clone(),
        remove: false,
        shown: None,
        quote: None,
        moving: None,
        refused: None,
        planning: None,
        show_plans: true,
        show_weather: true,
        global_notes: Vec::new(),
        keys: Default::default(),
        plan_tags: Vec::new(),
        notice: None,
        picking: h.picking,
        pointer: h.heat_over.map(|_| (200, 100)),
    }
}

/// What each toolbar button asks for, left to right.
fn toolbar_actions(h: &mut Harness) -> Vec<Action> {
    let width = h.ui.screen().0;
    let mut found: Vec<Action> = Vec::new();
    for x in (0..width).step_by(3) {
        for action in h.click((x, 11)) {
            if found.last() != Some(&action) {
                found.push(action);
            }
        }
    }
    found
}

#[test]
fn toolbar_buttons_ask_for_their_actions() {
    let mut h = Harness::new();
    let open = Action::Toggle;
    let expected = [
        open(Screen::Settings),
        Action::SetSpeed(Speed::Paused),
        Action::SetSpeed(Speed::Normal),
        Action::SetSpeed(Speed::Fast),
        Action::SetSpeed(Speed::Fastest),
        open(Screen::Build),
        Action::TogglePlanning,
        open(Screen::Utilities),
        open(Screen::Power),
        open(Screen::Cooling),
        open(Screen::Servers),
        open(Screen::Rack),
        open(Screen::Blueprints),
        open(Screen::Inventory),
        open(Screen::Business),
        open(Screen::Staff),
        open(Screen::Finance),
        open(Screen::Research),
        open(Screen::Company),
        open(Screen::Map),
        open(Screen::Monitor),
        open(Screen::Problems),
        open(Screen::Drives),
        open(Screen::Log),
        open(Screen::Catalog),
        open(Screen::Notes),
        open(Screen::Tutorial),
        open(Screen::Glossary),
        Action::RotateLeft,
        Action::RotateRight,
        Action::ZoomIn,
        Action::ZoomOut,
    ];
    // Every button fits the smallest screen, and a wide one.
    for width in [640, 1280] {
        h.ui.set_screen((width, 360));
        let found = toolbar_actions(&mut h);
        assert_eq!(found[..expected.len()], expected, "{width}");
        assert_eq!(found.len(), expected.len() + 2, "{width}");
        // New game, saves and mods are on the menus instead.
        for gone in [Screen::NewGame, Screen::Saves, Screen::Mods] {
            assert!(!found.contains(&open(gone)), "{gone:?}");
        }
    }
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

#[test]
fn the_drive_window_can_send_you_to_the_drives_for_sale() {
    let mut h = Harness::new();
    let mut actions = vec![Action::ShowParts("drive")];
    h.hud.show_parts(&mut actions);
    assert_eq!(actions, vec![Action::Open(Screen::Servers)]);
    assert_eq!(h.hud.servers.tab, super::servers::Tab::Parts);
    Screen::Servers.open(&mut h.ui);
    h.pass(Event::Idle, 0);
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

#[test]
fn every_window_fits_the_smallest_screen_and_draws() {
    let mut h = Harness::new();
    for screen in Screen::ALL {
        screen.open(&mut h.ui);
        let rect = h.ui.window_rect(screen.id()).unwrap();
        assert!(rect.x >= 0 && rect.right() <= 640, "{screen:?}");
        assert!(rect.y >= TOOLBAR_HEIGHT, "{screen:?}");
        assert!(rect.bottom() <= 360 - STATUS_HEIGHT, "{screen:?}");
    }
    h.pass(Event::Idle, TOOLTIP_DELAY_MS);
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

#[test]
fn every_window_has_all_of_its_text() {
    let mut h = Harness::new();
    // An order and a change, so every kind of connection is shown.
    let orders = include_str!("../../../../docs/examples/campus.toml");
    let steps = crate::script::parse(orders).unwrap();
    crate::script::apply(&h.registry, &mut h.clock, &steps).unwrap();
    Screen::Utilities.open(&mut h.ui);
    for tab in [Tab::Power, Tab::Internet, Tab::Connections] {
        h.hud.utilities.tab = tab;
        h.pass(Event::Idle, 0);
    }
    let numbers: Vec<u32> = h.clock.game().campus().hookups().map(|(n, _)| n).collect();
    for number in numbers {
        h.hud.utilities.select(number);
        h.pass(Event::Idle, 0);
    }
    Screen::Build.open(&mut h.ui);
    let items = h.hud.build_items.iter().map(|i| i.tool.clone());
    for tool in items.collect::<Vec<_>>() {
        h.tool = Some(tool);
        h.pass(Event::Idle, 0);
    }
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

#[test]
fn the_sound_tab_has_all_of_its_text_and_changes_the_sound() {
    let mut h = Harness::new();
    h.jukebox = crate::audio::Desk::open(Vec::new(), Some("/music".as_ref()), &h.sound(), true)
        .view(&h.sound());
    h.hud.settings.show(SettingsTab::Sound);
    h.hud.music.tab = super::music::Tab::Sound;
    Screen::Settings.open(&mut h.ui);
    h.pass(Event::Idle, 0);
    let window = h.ui.window_rect(Screen::Settings.id()).unwrap();
    // The master volume is the first bar, and a click in the middle of it
    // gives half.
    let mut found = Vec::new();
    for y in (window.y + 40..window.y + 100).step_by(2) {
        found.extend(h.click((window.x + 4 + 150 + 2 + 115, y)));
    }
    assert!(
        found
            .iter()
            .any(|a| matches!(a, Action::SetSound(s) if s.master == 50)),
        "{found:?}"
    );
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

#[test]
fn the_build_window_picks_tools_and_modes() {
    let mut h = Harness::new();
    Screen::Build.open(&mut h.ui);
    let window = h.ui.window_rect(Screen::Build.id()).unwrap();
    let area = (window.x + 4, window.y + 16);
    assert_eq!(
        h.click((area.0 + 120, area.1 + 8)),
        [Action::SetRemove(true)]
    );
    // The land page, whose only row is land.
    assert_eq!(h.click((area.0 + 10, area.1 + 19 + 6)), []);
    let first = (area.0 + 40, area.1 + 50 + 1 + 6);
    assert_eq!(h.click(first), [Action::PickTool(Some(Tool::Land))]);
    h.tool = Some(Tool::Land);
    assert_eq!(h.click(first), [Action::PickTool(None)]);
}

#[test]
fn ordering_a_plan_hands_over_to_the_map() {
    let mut h = Harness::new();
    Screen::Utilities.open(&mut h.ui);
    let window = h.ui.window_rect(Screen::Utilities.id()).unwrap();
    // The upper of the two order buttons of the first power plan.
    let at = (window.right() - 60, window.bottom() - 4 - 12 - 2 - 16 - 10);
    let actions = h.click(at);
    assert!(
        matches!(
            &actions[..],
            [
                Action::PickTool(Some(Tool::Hookup { .. })),
                Action::Close(Screen::Utilities)
            ]
        ),
        "{actions:?}"
    );
}

#[test]
fn a_utility_box_leads_to_its_connection_which_can_be_moved() {
    let mut h = Harness::new();
    let game = h.clock.game();
    let (number, edge) = game
        .campus()
        .hookups()
        .map(|(n, hookup)| (n, hookup.edge))
        .next()
        .unwrap();
    let tile = game.campus().box_tile(number).unwrap();
    // A point on the box's tile, towards its wall.
    let middle = (tile.0 as f32 + 0.5, tile.1 as f32 + 0.5);
    let ends = edge.tiles();
    let other = if ends[0] == tile { ends[1] } else { ends[0] };
    let at = (
        middle.0 + (other.0 - tile.0) as f32 * 0.3,
        middle.1 + (other.1 - tile.1) as f32 * 0.3,
    );
    let world = World {
        registry: &h.registry,
        game: h.clock.game(),
        real: h.clock.game(),
    };
    assert_eq!(
        h.hud.world_click(&world, at, (0.0, 0.0)),
        [Action::Open(Screen::Utilities)]
    );
    Screen::Utilities.open(&mut h.ui);
    h.pass(Event::Idle, 0);
    let window = h.ui.window_rect(Screen::Utilities.id()).unwrap();
    // The row above the buttons that end the connection.
    let mut found = false;
    for y in (window.bottom() - 70..window.bottom() - 10).step_by(4) {
        let actions = h.click((window.right() - 60, y));
        if let [Action::PickTool(Some(Tool::MoveHookup { hookup })), ..] = actions[..] {
            assert_eq!(hookup, number);
            found = true;
            break;
        }
    }
    assert!(found);
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
    for key in [
        "ui.utilities.move",
        "ui.utilities.move_tip",
        "ui.utilities.move_live_tip",
        "ui.utilities.unplug_first",
        "ui.status.move_hookup",
        "error.hookup_busy",
    ] {
        assert_ne!(h.hud.strings.get(key), key, "{key}");
    }
}

/// Where the list of starts begins in the new game window: under the boxes
/// for the names and the seed.
const STARTS_TOP: i32 = 16 + 46;

#[test]
fn choosing_a_start_asks_for_a_new_game() {
    let mut h = Harness::new();
    h.hud.naming = super::new_game::Naming::fixed(7);
    Screen::NewGame.open(&mut h.ui);
    h.pass(Event::Idle, 0);
    let window = h.ui.window_rect(Screen::NewGame.id()).unwrap();
    let second = starts(&h.registry)[1].clone();
    let naming = h.hud.naming.clone();
    let names = (naming.company_name(), naming.site_name());
    assert!(!names.0.is_empty() && !names.1.is_empty(), "{names:?}");
    assert_eq!(
        h.click((window.x + 100, window.y + STARTS_TOP + 52 + 20)),
        [Action::NewGame {
            start: second,
            region: usual_region(),
            place: None,
            setup: Setup {
                seed: naming.seed(),
                ..Default::default()
            },
            names,
        }]
    );
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

#[test]
fn the_new_game_names_and_seed_are_typed_or_rolled() {
    let mut h = Harness::new();
    h.hud.naming = super::new_game::Naming::fixed(3);
    Screen::NewGame.open(&mut h.ui);
    h.pass(Event::Idle, TOOLTIP_DELAY_MS);
    let window = h.ui.window_rect(Screen::NewGame.id()).unwrap();
    let field = |row: i32| (window.x + 120, window.y + 16 + 2 + row * 14 + 6);
    let roll = |row: i32| (window.right() - 20, window.y + 16 + 2 + row * 14 + 6);
    // Each name is suggested in two words from the language file.
    let first = h.hud.naming.company_name();
    assert_eq!(first.split(' ').count(), 2, "{first}");
    let seed = h.hud.naming.seed();
    assert!(seed >= 100_000_000, "{seed}");
    // Rolling gives another suggestion, sooner or later.
    let mut rolled = first.clone();
    for _ in 0..8 {
        h.click(roll(0));
        rolled = h.hud.naming.company_name();
        if rolled != first {
            break;
        }
    }
    assert_ne!(rolled, first);
    h.click(roll(2));
    assert_ne!(h.hud.naming.seed(), seed);
    // A typed name and seed are what the game gets.
    h.click(field(0));
    for c in "Acme Racks".chars() {
        h.pass(Event::Type(c), 0);
    }
    h.click(field(1));
    for c in "Dock 9".chars() {
        h.pass(Event::Type(c), 0);
    }
    h.click(field(2));
    for _ in 0..20 {
        h.pass(Event::Backspace, 0);
    }
    // Only digits go in the seed's box.
    for c in "12x345".chars() {
        h.pass(Event::Type(c), 0);
    }
    h.pass(Event::Done, 0);
    assert_eq!(h.hud.naming.seed(), 12345);
    let actions = h.click((window.x + 100, window.y + STARTS_TOP + 20));
    let [Action::NewGame { setup, names, .. }] = actions.as_slice() else {
        panic!("{actions:?}");
    };
    assert_eq!(setup.seed, 12345);
    assert_eq!(names, &("Acme Racks".to_owned(), "Dock 9".to_owned()));
    // An empty box goes back to the seed rolled.
    h.click(field(2));
    for _ in 0..20 {
        h.pass(Event::Backspace, 0);
    }
    h.pass(Event::Done, 0);
    assert!(h.hud.naming.seed() >= 100_000_000);
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

#[test]
fn a_new_game_takes_the_seed_and_names_it_is_given() {
    let h = Harness::new();
    let start = starts(&h.registry)[0].clone();
    let names = ("Acme Racks".to_owned(), "Dock 9".to_owned());
    let begin = |seed: u64| {
        let setup = Setup {
            seed,
            ..Default::default()
        };
        let region = usual_region();
        Clock::named(&h.registry, &start, &region, None, setup, 8 * 60, &names).unwrap()
    };
    let (a, b, c) = (begin(41), begin(41), begin(42));
    assert_eq!(a.game().hash(), b.game().hash());
    assert_ne!(a.game().hash(), c.game().hash());
    let game = a.game();
    assert_eq!(game.company().name, "Acme Racks");
    assert_eq!(game.site_name(&h.registry, 0), "Dock 9");
    // Empty names are the usual ones.
    let plain = (String::new(), String::new());
    let setup = Setup::default();
    let region = usual_region();
    let clock = Clock::named(&h.registry, &start, &region, None, setup, 8 * 60, &plain).unwrap();
    assert_eq!(clock.game().company().name, "OpenDC");
}

#[test]
fn every_start_is_shown_with_its_city_and_text() {
    let mut h = Harness::new();
    Screen::NewGame.open(&mut h.ui);
    let window = h.ui.window_rect(Screen::NewGame.id()).unwrap();
    // Scrolling the list through every start.
    for _ in 0..6 {
        h.ui.pointer_moved(Some((window.x + 100, window.y + STARTS_TOP + 20)));
        h.pass(Event::Scroll(-1), 0);
    }
    h.hud.region = "base:region/eu".parse().unwrap();
    h.pass(Event::Idle, 0);
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

#[test]
fn catalog_clicks_change_what_is_shown() {
    let mut h = Harness::new();
    Screen::Catalog.open(&mut h.ui);
    let window = h.ui.window_rect(Screen::Catalog.id()).unwrap();
    let area = (window.x + 4, window.y + 16);
    // The third category button, then the second part.
    h.click((area.0 + 40, area.1 + 1 + 2 * 12 + 6));
    assert_eq!(h.hud.category, 2);
    // The list is under a search box and two rows of filters.
    let bar = 3 * 16;
    h.click((area.0 + 150, area.1 + bar + 1 + 12 + 6));
    assert_eq!(h.hud.chosen[2], 1);
}

#[test]
fn the_catalog_can_be_searched() {
    let mut h = Harness::new();
    Screen::Catalog.open(&mut h.ui);
    // Every kind of part has the words for its filters and orders.
    for category in 0..h.hud.categories.len() {
        h.hud.category = category;
        h.pass(Event::Idle, 0);
    }
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());

    h.hud.category = 0;
    let window = h.ui.window_rect(Screen::Catalog.id()).unwrap();
    let wanted = h.hud.categories[0].parts.len() - 1;
    let name = h.hud.categories[0].parts[wanted].name.clone();
    // The search box is at the top of the list.
    h.click((window.x + 4 + 130, window.y + 16 + 7));
    h.pass(Event::Idle, 0);
    assert!(h.ui.typing());
    for c in name.chars() {
        h.pass(Event::Type(c), 0);
    }
    h.pass(Event::Idle, 0);
    // What is chosen follows what is still in the list.
    let chosen = &h.hud.categories[0].parts[h.hud.chosen[0]].name;
    assert!(chosen.contains(&name), "{chosen} for {name}");
}

#[test]
fn settings_buttons_ask_for_changes() {
    let mut h = Harness::new();
    Screen::Settings.open(&mut h.ui);
    let window = h.ui.window_rect(Screen::Settings.id()).unwrap();
    h.pass(Event::Idle, 0);
    // Down the left of the choices of the General tab, one of which is Pause
    // on Join.
    let mut asked = Vec::new();
    for y in (window.y + 40..window.bottom()).step_by(3) {
        asked.extend(h.click((window.x + 4 + 150 + 5, y)));
    }
    assert!(asked.contains(&Action::SetPauseOnJoin(true)), "{asked:?}");
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

#[test]
fn the_demo_has_no_quit_button() {
    let mut h = Harness::new();
    h.hud.demo = true;
    Screen::Settings.open(&mut h.ui);
    h.pass(Event::Idle, 0);
    let window = h.ui.window_rect(Screen::Settings.id()).unwrap();
    // No tab of a browser tab's settings asks to quit.
    let mut asked = Vec::new();
    for y in (window.y + 16..window.bottom()).step_by(3) {
        asked.extend(h.click((window.right() - 20, y)));
    }
    assert!(!asked.contains(&Action::Quit), "{asked:?}");
}

#[test]
fn a_mod_is_turned_on_in_the_mods_window() {
    let mut h = Harness::new();
    let found = mods::load_chosen(&Default::default(), &[]).unwrap();
    let offered = found.installed;
    h.hud.offer_mods(offered, Default::default(), "mods".into());
    Screen::Mods.open(&mut h.ui);
    let window = h.ui.window_rect(Screen::Mods.id()).unwrap();
    h.pass(Event::Idle, 0);
    assert!(!h.hud.mods.needs_restart());
    // Click down the left of the list for the first of the examples.
    let x = window.x + 60;
    let rows = (window.y + 40..window.y + 120).step_by(4);
    let mut turned_on = None;
    for y in rows {
        h.click((x, y));
        // The button that turns the picked mod on or off.
        for dy in (20..70).step_by(8) {
            let actions = h.click((window.x + 280, window.y + dy));
            if let [Action::SetMods(choice)] = actions.as_slice()
                && !choice.on.is_empty()
            {
                turned_on = Some(choice.clone());
                break;
            }
        }
        if turned_on.is_some() {
            break;
        }
    }
    let choice = turned_on.expect("an example was turned on");
    assert!(choice.is_on("painted-walls"));
    assert!(h.hud.mods.needs_restart());
    for tab in [mods_tab::Tab::Messages, mods_tab::Tab::Report] {
        h.hud.mods.tab = tab;
        h.pass(Event::Idle, 0);
    }
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

/// A game with a campus built, orders in and everything left as it stands.
fn built(orders: &str, minutes: u32) -> Harness {
    let mut h = Harness::new();
    let steps = crate::script::parse(orders).unwrap();
    crate::script::apply(&h.registry, &mut h.clock, &steps).unwrap();
    h.clock.skip(&h.registry, minutes);
    h
}

#[test]
fn a_rack_can_be_named_and_goes_back_to_its_number() {
    use opendc_sim::Command;
    let racks = include_str!("../../../../docs/examples/racks.toml");
    let mut h = built(racks, 3 * 24 * 60);
    let plant = h.clock.game().plant();
    let (rack, _) = plant
        .gear()
        .find(|(_, g)| matches!(g.kind, opendc_sim::plant::Kind::Rack(_)))
        .unwrap();
    let called = |h: &Harness| crate::gear::label_of(&h.hud.strings, h.clock.game(), rack);
    let numbered = called(&h);
    let rename = |name: &str| Command::RenameRack {
        rack,
        name: name.to_owned(),
    };
    h.clock.apply(&h.registry, &rename("Edge row A")).unwrap();
    assert_eq!(called(&h), "Edge row A");
    let long = "x".repeat(opendc_sim::MAX_NAME_CHARS + 1);
    assert!(h.clock.apply(&h.registry, &rename(&long)).is_err());
    h.clock.apply(&h.registry, &rename("")).unwrap();
    assert_eq!(called(&h), numbered);
}

#[test]
fn the_problems_window_lists_what_is_wrong_and_why() {
    let racks = include_str!("../../../../docs/examples/racks.toml");
    // Soon after the orders, much is still on its way.
    for minutes in [0, 3 * 24 * 60] {
        let mut h = built(racks, minutes);
        let world = World {
            registry: &h.registry,
            game: h.clock.game(),
            real: h.clock.game(),
        };
        let found = trouble::find(&world, &h.hud.strings);
        let ids: Vec<u32> = world.game.plant().gear().map(|(id, _)| id).collect();
        let mut broken = 0;
        for &id in &ids {
            let steps = trouble::chain(&world, &h.hud.strings, id);
            assert!(!steps.is_empty(), "{id}");
            broken += steps
                .iter()
                .filter(|s| s.mark == trouble::Mark::Bad)
                .count();
        }
        // Whatever the list says is broken, some chain shows too.
        let gear_broken = found
            .iter()
            .any(|p| p.level == trouble::Level::Broken && p.gear.is_some());
        assert!(!gear_broken || broken > 0, "{found:?}");
        assert!(found.windows(2).all(|p| p[0].level <= p[1].level));

        for screen in [Screen::Problems, Screen::Why, Screen::Monitor] {
            screen.open(&mut h.ui);
            h.pass(Event::Idle, 0);
        }
        for &id in &ids {
            h.hud.trouble.why = Some(id);
            h.pass(Event::Idle, 0);
        }
        assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
    }
}

#[test]
fn a_new_game_has_nothing_wrong_with_it() {
    let h = Harness::new();
    let world = World {
        registry: &h.registry,
        game: h.clock.game(),
        real: h.clock.game(),
    };
    assert_eq!(trouble::find(&world, &h.hud.strings), []);
}

#[test]
fn toggling_closes_only_the_front_window() {
    let mut h = Harness::new();
    Screen::Catalog.toggle(&mut h.ui);
    Screen::Mods.toggle(&mut h.ui);
    // Behind another window, it comes forward instead of closing.
    Screen::Catalog.toggle(&mut h.ui);
    assert_eq!(h.ui.windows().last(), Some(&Screen::Catalog.id()));
    Screen::Catalog.toggle(&mut h.ui);
    assert_eq!(h.ui.windows(), [Screen::Mods.id()]);
}

#[test]
fn the_interface_scale_follows_the_display_but_keeps_windows_on_screen() {
    assert_eq!(scale(None, 1.0, (1280, 800)), 1.0);
    assert_eq!(scale(None, 1.0, (1920, 1017)), 2.0);
    assert_eq!(scale(None, 1.5, (1920, 1017)), 2.0);
    assert_eq!(scale(None, 2.0, (2560, 1600)), 2.0);
    assert_eq!(scale(None, 3.0, (640, 360)), 1.0);
    // A size that is asked for is had, whether or not the windows fit.
    assert_eq!(scale(Some(150), 2.0, (1280, 800)), 1.5);
    assert_eq!(scale(Some(500), 1.0, (1280, 800)), 5.0);
    assert!(!risky(200, (1280, 800)));
    assert!(risky(210, (1280, 800)));
    assert!(risky(90, (3840, 2160)));
}

/// The rack and power windows, looking at everything in two cabled racks.
#[test]
fn racks_and_the_panel_have_all_of_their_text() {
    use super::rack::Selection;
    use opendc_sim::plant::{End, Kind};

    let mut h = Harness::new();
    let script = include_str!("../../../../docs/examples/racks.toml");
    let steps = crate::script::parse(script).unwrap();
    crate::script::apply(&h.registry, &mut h.clock, &steps).unwrap();
    Screen::Rack.open(&mut h.ui);
    let plant = h.clock.game().plant();
    let gear: Vec<u32> = plant.gear().map(|(n, _)| n).collect();
    let links: Vec<u32> = plant.links().map(|(n, _)| n).collect();
    let racks = super::rack::standing_racks(h.clock.game());
    let server = plant
        .gear()
        .find(|(_, g)| matches!(g.kind, Kind::Server { .. }))
        .map(|(n, _)| n)
        .unwrap();
    for front in [true, false] {
        for &rack in &racks {
            h.hud.show_rack(rack);
            h.hud.racks.front = front;
            let mut selections = vec![Selection::Rack, Selection::Unit(30), Selection::Side(0)];
            selections.extend(gear.iter().map(|&g| Selection::Gear(g)));
            selections.extend(links.iter().map(|&l| Selection::Link(l)));
            for selection in selections {
                h.hud.racks.selection = selection;
                h.pass(Event::Idle, 0);
            }
        }
    }
    // One port picked, then two, with every kind of far end.
    let free = |gear, port| End::Net { gear, port };
    h.hud.racks.first = Some(free(server, 1));
    h.pass(Event::Idle, 0);
    for other in [free(server + 1, 1), free(4, 25)] {
        h.hud.racks.second = Some(other);
        h.pass(Event::Idle, 0);
    }
    h.hud.racks.via = vec![(22, 33)];
    h.pass(Event::Idle, 0);
    h.hud.racks.cancel_cable();

    // Something being moved, before and after a new place is picked.
    h.hud.racks.moving = Some(server);
    for selection in [Selection::Rack, Selection::Unit(30), Selection::Side(0)] {
        h.hud.racks.selection = selection;
        h.pass(Event::Idle, 0);
    }
    assert_eq!(h.hud.racks.moving, Some(server));
    Screen::Rack.open(&mut h.ui);
    h.ui.close(Screen::Rack.id());
    h.pass(Event::Idle, 0);
    assert_eq!(h.hud.racks.moving, None);
    Screen::Rack.open(&mut h.ui);

    Screen::Power.open(&mut h.ui);
    h.pass(Event::Idle, 0);
    for &link in &links {
        h.hud.power.show_circuit(link);
        h.pass(Event::Idle, 0);
    }
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

/// A tower case on a rack shelf, and another waiting in the store for one.
#[test]
fn a_rack_with_a_tower_on_a_shelf_has_all_of_its_text() {
    use super::rack::Selection;

    let racks = include_str!("../../../../docs/examples/racks.toml");
    let towers = r#"
[[command]]
order = "base:server_design/tower"
count = 2
name = "Tower"

[[command]]
OrderParts = { part = "base:rack_shelf/fixed_1u", length_m = 0, count = 1 }

[[command]]
wait = 10080
"#;
    let mut h = built(racks, 0);
    let steps = crate::script::parse(towers).unwrap();
    crate::script::apply(&h.registry, &mut h.clock, &steps).unwrap();
    let towers: Vec<u32> = h
        .clock
        .game()
        .plant()
        .stored()
        .filter(|(_, g)| matches!(g.kind, opendc_sim::plant::Kind::Server { .. }))
        .map(|(id, _)| id)
        .collect();
    let (on_shelf, waiting) = (towers[0], towers[1]);
    let install = opendc_sim::Command::Install {
        items: vec![opendc_sim::plant::Placement {
            gear: on_shelf,
            place: opendc_sim::plant::Place::Rack { rack: 6, unit: 20 },
        }],
    };
    h.clock.apply(&h.registry, &install).unwrap();
    let plant = h.clock.game().plant();
    assert!(plant.item(on_shelf).unwrap().shelf.is_some());
    Screen::Rack.open(&mut h.ui);
    h.hud.show_rack(6);
    for front in [true, false] {
        h.hud.racks.front = front;
        for selection in [
            Selection::Unit(30),
            Selection::Gear(on_shelf),
            Selection::Rack,
        ] {
            h.hud.racks.selection = selection;
            h.pass(Event::Idle, 0);
        }
    }
    // The tower left in the store, which the window names as waiting for a
    // shelf, is refused for the want of one.
    let game = h.clock.game();
    let placement = opendc_sim::plant::Placement {
        gear: waiting,
        place: opendc_sim::plant::Place::Rack { rack: 6, unit: 30 },
    };
    assert_eq!(
        game.plant()
            .check_place(&h.registry, game.campus(), placement),
        Err(opendc_sim::CommandError::NeedsRackShelf)
    );
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

/// The chain view, with each of its parts chosen and each input being fed.
#[test]
fn the_power_chain_has_all_of_its_text() {
    use opendc_sim::plant::Kind;

    let mut h = Harness::new();
    for script in [
        include_str!("../../../../docs/examples/racks.toml"),
        include_str!("../../../../docs/examples/power.toml"),
    ] {
        let steps = crate::script::parse(script).unwrap();
        crate::script::apply(&h.registry, &mut h.clock, &steps).unwrap();
    }
    let chain: Vec<u32> = h
        .clock
        .game()
        .plant()
        .gear()
        .filter(|(_, g)| matches!(g.kind, Kind::Unit(_) | Kind::Panel(_)))
        .map(|(n, _)| n)
        .collect();
    assert_eq!(chain.len(), 6);
    // Clicking the UPS where it stands looks at it.
    let world = World {
        registry: &h.registry,
        game: h.clock.game(),
        real: h.clock.game(),
    };
    assert_eq!(
        h.hud.world_click(&world, (20.5, 33.5), DOWN),
        [Action::Open(Screen::Power)]
    );
    Screen::Power.open(&mut h.ui);
    for &gear in &chain {
        h.hud.power.show_unit(gear);
        h.pass(Event::Idle, 0);
        for input in 0..2 {
            h.hud.power.pick_input(input);
            h.pass(Event::Idle, 0);
        }
    }
    // The map's units lead to the window, and each can say why.
    Screen::Why.open(&mut h.ui);
    for &gear in &chain {
        h.hud.trouble.why = Some(gear);
        h.pass(Event::Idle, 0);
    }
    Screen::Problems.open(&mut h.ui);
    h.pass(Event::Idle, 0);
    // What only shows while something is wrong.
    for key in [
        "ui.chain.outage",
        "ui.unit.on_battery",
        "ui.unit.on_standby",
        "ui.unit.starting",
        "ui.unit.running",
        "ui.unit.cooling",
        "ui.unit.no_fuel",
        "ui.unit.tripped",
        "ui.why.outage",
        "ui.why.unit_waiting",
        "ui.problems.outage",
        "ui.problems.on_battery",
        "ui.problems.no_fuel",
        "ui.problems.low_fuel",
        "ui.power.unit_tripped",
        "ui.fuel.no_tank",
        "ui.fuel.coming",
        "ui.fuel.order",
        "ui.chain.technician",
        "ui.chain.empty",
        "ui.chain.no_sources",
        "ui.utilities.down",
        "ui.utilities.needs_transformer",
        "ui.state.booting",
        "ui.state.on_battery",
        "ui.business.news.outages_coming",
    ] {
        assert_ne!(h.hud.strings.get(key), key, "{key}");
    }
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

/// The upkeep and cable views, at each complexity, with things broken.
#[test]
fn upkeep_and_cables_have_all_of_their_text() {
    use opendc_sim::plant::{Job, Plant};
    use opendc_sim::{Command, Complexity};

    let mut h = Harness::new();
    for script in [
        include_str!("../../../../docs/examples/racks.toml"),
        include_str!("../../../../docs/examples/power.toml"),
    ] {
        let steps = crate::script::parse(script).unwrap();
        crate::script::apply(&h.registry, &mut h.clock, &steps).unwrap();
    }
    // A day, so that the gear has a service date.
    for _ in 0..1500 {
        let registry = &h.registry;
        h.clock.game_mut().step(registry);
    }
    let game = h.clock.game();
    let cared: Vec<u32> = game
        .plant()
        .gear()
        .filter(|(_, g)| Plant::care_sort(&h.registry, g).is_some())
        .map(|(n, _)| n)
        .collect();
    assert!(cared.len() >= 3);
    let links: Vec<u32> = game.plant().links().map(|(n, _)| n).collect();
    let now = game.tick();
    for (i, &link) in links.iter().take(6).enumerate() {
        h.clock
            .game_mut()
            .plant_mut()
            .break_cable(link, i % 2 == 0, now);
    }
    for &gear in &cared {
        h.clock.game_mut().plant_mut().spoil(gear);
    }
    h.clock.game_mut().plant_mut().reveal_for_test(cared[0]);
    Screen::Power.open(&mut h.ui);
    for complexity in [
        Complexity::Engineer,
        Complexity::Expert,
        Complexity::Technician,
    ] {
        let command = Command::SetComplexity { complexity };
        let registry = &h.registry;
        // The expert level refuses what is loaded too hard, which this is
        // not.
        let changed = h.clock.game_mut().apply(registry, &command);
        assert!(
            changed.is_ok() || complexity == Complexity::Engineer,
            "{changed:?}"
        );
        for &gear in &cared {
            h.hud.power.show_care(gear);
            h.pass(Event::Idle, 0);
        }
        for &link in &links {
            h.hud.power.show_cables(None, Some(link));
            h.pass(Event::Idle, 0);
        }
        h.hud.power.show_cables(Some(cared[0]), None);
        h.pass(Event::Idle, 0);
        Screen::Problems.open(&mut h.ui);
        h.pass(Event::Idle, 0);
        for &link in &links {
            h.hud.power.show_circuit(link);
            h.pass(Event::Idle, 0);
        }
        for &gear in &cared {
            h.hud.trouble.why = Some(gear);
            Screen::Why.open(&mut h.ui);
            h.pass(Event::Idle, 0);
        }
    }
    // With jobs waiting.
    let registry = &h.registry;
    for job in [Job::Service, Job::Test] {
        let command = Command::OrderUpkeep {
            gear: cared[job as usize],
            job,
        };
        h.clock.game_mut().apply(registry, &command).unwrap();
    }
    h.hud.power.show_care(cared[0]);
    h.pass(Event::Idle, 0);
    for key in [
        "ui.upkeep.state.contract",
        "ui.upkeep.state.vendor",
        "ui.upkeep.state.overdue",
        "ui.upkeep.state.repairing",
        "ui.upkeep.vendor_in",
        "ui.upkeep.end_contract",
        "ui.upkeep.job.repair",
        "ui.cables.replacing",
        "ui.cables.testing",
        "ui.cables.tested_good",
        "ui.cables.tested_bad",
        "ui.power.unbalanced",
        "ui.tech.upkeep",
        "ui.tech.replacing",
        "ui.tech.testing",
        "ui.utilities.cut",
        "ui.why.feed_dead",
        "ui.why.cord_dead",
        "ui.problems.link_dead",
        "ui.problems.link_drops",
        "ui.problems.power_dead",
        "ui.business.news.gear_fault",
        "ui.business.news.vendor_fixed",
        "ui.business.news.line_cut",
        "ui.business.fault.dead_cable",
        "ui.business.fault_at.dead_cable",
        "error.upkeep_waiting",
    ] {
        assert_ne!(h.hud.strings.get(key), key, "{key}");
    }
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

/// One art pixel down the screen, with the view not turned.
const DOWN: (f32, f32) = (1.0 / 32.0, 1.0 / 32.0);

#[test]
fn clicking_a_rack_or_a_tray_in_the_world_looks_at_it() {
    let mut h = Harness::new();
    let script = include_str!("../../../../docs/examples/racks.toml");
    let steps = crate::script::parse(script).unwrap();
    crate::script::apply(&h.registry, &mut h.clock, &steps).unwrap();
    let world = World {
        registry: &h.registry,
        game: h.clock.game(),
        real: h.clock.game(),
    };
    assert_eq!(
        h.hud.world_click(&world, (23.5, 31.5), DOWN),
        [Action::Open(Screen::Rack)]
    );
    assert_eq!(h.hud.racks.rack, Some(6));
    // The upper part of a rack is drawn over the floor behind it.
    let drawn_at = |floor: (f32, f32), up: f32| (floor.0 - up * DOWN.0, floor.1 - up * DOWN.1);
    h.hud.racks.rack = None;
    assert_eq!(
        h.hud
            .world_click(&world, drawn_at((23.5, 31.5), 30.0), DOWN),
        [Action::Open(Screen::Rack)]
    );
    assert_eq!(h.hud.racks.rack, Some(6));
    // So is a tray overhead.
    h.hud.shown_link = None;
    h.hud
        .world_click(&world, drawn_at((24.5, 36.5), 47.0), DOWN);
    assert!(h.hud.shown_link.take().is_some());
    // Hidden trays are not there to click.
    h.hud.trays_hidden = true;
    h.hud
        .world_click(&world, drawn_at((24.5, 36.5), 47.0), DOWN);
    h.hud.world_click(&world, (24.5, 36.5), DOWN);
    assert!(h.hud.shown_link.is_none());
    h.hud.trays_hidden = false;
    assert_eq!(
        h.hud.world_click(&world, (21.5, 29.1), DOWN),
        [Action::Open(Screen::Power)]
    );
    // Each click on a tray lights the next cable in it, then none.
    let tile = (24, 36);
    let mut seen = Vec::new();
    loop {
        h.hud.world_click(&world, (24.5, 36.5), DOWN);
        let Some(link) = h.hud.shown_link else {
            break;
        };
        assert!(world.game.plant().link(link).unwrap().route.contains(&tile));
        assert!(h.hud.shown_text(&world).is_some());
        assert!(!h.hud.route_marks(&world, false).is_empty());
        seen.push(link);
    }
    assert_eq!(seen.len(), 1, "{seen:?}");
}

#[test]
fn the_tutorial_ticks_off_what_the_game_shows() {
    use super::tutorial::Step;
    let mut h = Harness::new();
    h.hud.begin_tutorial();
    Screen::Tutorial.open(&mut h.ui);
    h.pass(Event::Idle, 0);
    // The first step waits to be read.
    assert_eq!(h.hud.tutorial.current(), Step::Welcome);
    h.hud.tutorial.go(1);
    h.pass(Event::Idle, 0);
    assert_eq!(h.hud.tutorial.current(), Step::Rack);
    for (number, step) in Step::ALL.into_iter().enumerate() {
        h.hud.tutorial.go(number);
        h.pass(Event::Idle, 0);
        assert_ne!(step.key(), "");
    }
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());

    // A company that is selling has taken every step there is.
    h.hud.begin_tutorial();
    for orders in [
        include_str!("../../../../docs/examples/racks.toml"),
        include_str!("../../../../docs/examples/business.toml"),
    ] {
        let steps = crate::script::parse(orders).unwrap();
        crate::script::apply(&h.registry, &mut h.clock, &steps).unwrap();
    }
    h.hud.tutorial.go(1);
    h.pass(Event::Idle, 0);
    assert_eq!(h.hud.tutorial.current(), Step::Done);
}

#[test]
fn a_size_can_be_typed_into_the_settings() {
    let mut h = Harness::new();
    h.hud.settings.show(SettingsTab::Graphics);
    Screen::Settings.open(&mut h.ui);
    h.pass(Event::Idle, 0);
    // Finds the box by pressing across the window until something takes the
    // keyboard.
    let found = (0..360).step_by(4).any(|y| {
        (0..640).step_by(8).any(|x| {
            // A press on a tab turns to it, so the one wanted is put back.
            h.hud.settings.show(SettingsTab::Graphics);
            h.ui.pointer_moved(Some((x, y)));
            h.ui.owns_pointer() && {
                h.pass(Event::Press, 0);
                h.pass(Event::Release, 0);
                let typing = h.ui.typing();
                if !typing {
                    Screen::Settings.open(&mut h.ui);
                }
                typing
            }
        })
    });
    assert!(found);
    for c in "17x3".chars() {
        assert_eq!(h.pass(Event::Type(c), 0), []);
    }
    let mut asked = h.pass(Event::Done, 0);
    asked.extend(h.pass(Event::Idle, 0));
    assert_eq!(asked, [Action::SetScale(Some(170))]);
}

#[test]
fn the_cabling_window_draws_every_part_of_itself() {
    let mut h = built(include_str!("../../../../docs/examples/racks.toml"), 3000);
    let rack = rack::standing_racks(h.clock.game())[0];
    let mounted: Vec<u32> = h.clock.game().plant().mounted(rack).map(|g| g.0).collect();
    h.hud.bulk.pick_only(mounted);
    Screen::Cabling.open(&mut h.ui);
    for tab in [bulk::Tab::Connect, bulk::Tab::Unplug, bulk::Tab::Replace] {
        h.hud.bulk.tab = tab;
        h.pass(Event::Idle, TOOLTIP_DELAY_MS);
    }
    // With cords gone there are rows to look at, each with its editor.
    let cords: Vec<u32> = h
        .clock
        .game()
        .plant()
        .links()
        .filter(|(_, l)| matches!(l.b, opendc_sim::plant::End::Inlet { .. }))
        .map(|l| l.0)
        .collect();
    h.clock
        .apply(&h.registry, &Command::Disconnect { links: cords })
        .unwrap();
    h.hud.bulk.tab = bulk::Tab::Connect;
    h.pass(Event::Idle, 0);
    let first = h.hud.bulk.row;
    assert_eq!(first, None);
    // The first line of the preview.
    let window = h.ui.window_rect(Screen::Cabling.id()).unwrap();
    h.click((window.x + 300, window.y + 40));
    assert!(h.hud.bulk.row.is_some());
    h.pass(Event::Idle, TOOLTIP_DELAY_MS);
    // Its run button asks for all of it at once.
    let actions = h.click((window.x + 420, window.bottom() - 12));
    assert!(
        matches!(&actions[..], [Action::Issue(Command::Connect { links })] if !links.is_empty()),
        "{actions:?}"
    );
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

#[test]
fn a_waiting_change_of_cable_shows_and_can_be_called_off() {
    use opendc_sim::plant::{CableChange, End, LinkSpec};
    let mut h = built(include_str!("../../../../docs/examples/racks.toml"), 3000);
    let rack = rack::standing_racks(h.clock.game())[0];
    let mounted: Vec<u32> = h.clock.game().plant().mounted(rack).map(|g| g.0).collect();
    // A new cable of the same kind between the same ports as one that is in.
    let (old, link) = h
        .clock
        .game()
        .plant()
        .links()
        .find(|(_, l)| matches!(l.b, End::Inlet { gear, .. } if mounted.contains(&gear)))
        .map(|(id, l)| (id, LinkSpec::new(l.a, l.b, l.cable.clone())))
        .unwrap();
    let changes = vec![CableChange {
        link,
        replaces: Some(old),
    }];
    h.clock
        .apply(&h.registry, &Command::Recable { changes })
        .unwrap();
    let new = h.clock.game().plant().being_replaced_by(old).unwrap();
    h.hud.bulk.pick_only(mounted);
    h.hud.bulk.tab = bulk::Tab::Unplug;
    Screen::Cabling.open(&mut h.ui);
    h.pass(Event::Idle, TOOLTIP_DELAY_MS);
    let window = h.ui.window_rect(Screen::Cabling.id()).unwrap();
    // The button at the foot unplugs all that is listed, the waiting one too.
    let actions = h.click((window.x + 420, window.bottom() - 12));
    assert!(
        matches!(&actions[..], [Action::Issue(Command::Disconnect { links })]
            if links.contains(&old) && links.contains(&new)),
        "{actions:?}"
    );
    for tab in [bulk::Tab::Connect, bulk::Tab::Replace] {
        h.hud.bulk.tab = tab;
        h.pass(Event::Idle, TOOLTIP_DELAY_MS);
    }
    let world = World {
        registry: &h.registry,
        game: h.clock.game(),
        real: h.clock.game(),
    };
    let link = h.clock.game().plant().link(old).unwrap();
    let (state, _) = crate::hud::power::cable_state(&h.hud.strings, &world, old, link);
    assert!(state.starts_with("New cable waiting"), "{state}");
    assert!(crate::gear::tech_status(&h.hud.strings, h.clock.game()).is_some());
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

#[test]
fn equipment_is_picked_with_a_click_a_box_or_by_the_rack() {
    let mut h = built(include_str!("../../../../docs/examples/racks.toml"), 3000);
    let rack = rack::standing_racks(h.clock.game())[0];
    let mounted: std::collections::BTreeSet<u32> =
        h.clock.game().plant().mounted(rack).map(|g| g.0).collect();
    h.hud.show_rack(rack);
    Screen::Rack.open(&mut h.ui);
    h.pass(Event::Idle, 0);
    let window = h.ui.window_rect(Screen::Rack.id()).unwrap();
    h.picking = true;
    // A box over the whole view of the rack.
    h.ui.pointer_moved(Some((window.x + 6, window.y + 40)));
    h.pass(Event::Press, 0);
    h.ui.pointer_moved(Some((window.x + 380, window.bottom() - 6)));
    h.pass(Event::Idle, 0);
    h.pass(Event::Release, 0);
    assert_eq!(h.hud.bulk.picked, mounted);
    // A click on the name of what is on the lowest unit that shows takes it
    // out again, and another puts it back.
    let found = (window.y + 40..window.bottom() - 6).rev().any(|y| {
        h.click((window.x + 40, y));
        h.hud.bulk.picked.len() < mounted.len()
    });
    assert!(found);
    assert_eq!(h.hud.bulk.picked.len(), mounted.len() - 1);
    // By the rack, from the map.
    h.hud.bulk.pick_only([]);
    let pick = |h: &mut Harness| {
        let world = World {
            registry: &h.registry,
            game: h.clock.game(),
            real: h.clock.game(),
        };
        h.hud.pick_racks(&world, &[rack])
    };
    assert_eq!(pick(&mut h), [Action::Open(Screen::Cabling)]);
    assert_eq!(h.hud.bulk.picked, mounted);
    assert_eq!(pick(&mut h), []);
    assert!(h.hud.bulk.picked.is_empty());
}

/// A game with racks standing, and a plan that changes them in many ways.
fn with_a_plan() -> Harness {
    use opendc_sim::Command;
    use opendc_sim::plant::{Kind, Place};

    let racks = include_str!("../../../../docs/examples/racks.toml");
    let mut h = built(racks, 3 * 24 * 60);
    h.clock
        .apply(
            &h.registry,
            &Command::NewSitePlan {
                name: "Second row".into(),
            },
        )
        .unwrap();
    let plant = h.clock.game().plant();
    let (server, _) = plant
        .gear()
        .find(|(_, g)| {
            matches!(g.kind, Kind::Server { .. }) && matches!(g.place, Place::Rack { .. })
        })
        .unwrap();
    let (link, _) = plant.links().next().unwrap();
    let edits = [
        Command::OrderParts {
            part: "base:rack/open_42".parse().unwrap(),
            length_m: 0,
            count: 1,
        },
        Command::Disconnect { links: vec![link] },
        Command::Remove { gear: vec![server] },
        Command::LayShelving {
            along_y: false,
            tiles: vec![(27, 33)],
            kind: "base:shelving/steel".parse().unwrap(),
        },
        Command::BuyLand {
            area: opendc_data::geom::Rect::new(0, 0, 2, 2),
        },
    ];
    for edit in edits {
        let command = Command::PlanEdit {
            plan: 1,
            edit: Box::new(edit.clone()),
        };
        // Some of these depend on where the game's land lies.
        let done = h.clock.apply(&h.registry, &command);
        assert!(
            done.is_ok() || matches!(edit, Command::BuyLand { .. }),
            "{edit:?}: {done:?}"
        );
    }
    h
}

#[test]
fn the_plans_window_shows_a_plan_and_carries_it_out() {
    use opendc_sim::Command;
    let mut h = with_a_plan();
    Screen::Plans.open(&mut h.ui);
    h.pass(Event::Idle, 0);
    h.pass(Event::Idle, 0);
    assert_eq!(h.hud.current_plan(h.clock.game()), Some(1));
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());

    // The button at the foot carries out the whole plan.
    let window = h.ui.window_rect(Screen::Plans.id()).unwrap();
    let found = h.click((window.x + 20, window.bottom() - 12));
    assert_eq!(
        found,
        [Action::Issue(Command::CarryOut {
            plan: 1,
            items: Vec::new(),
            together: false,
        })]
    );
    h.clock
        .apply(
            &h.registry,
            &Command::CarryOut {
                plan: 1,
                items: Vec::new(),
                together: true,
            },
        )
        .unwrap();
    h.pass(Event::Idle, 0);
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

#[test]
fn a_rack_shows_what_is_planned_for_it() {
    let mut h = with_a_plan();
    Screen::Rack.open(&mut h.ui);
    for rack in [6, 11] {
        h.hud.preset_rack(rack, true, None, &[]);
        h.pass(Event::Idle, 0);
    }
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

#[test]
fn planning_mode_looks_into_the_planned_site() {
    use crate::planmode::{Planner, overlay};
    let h = with_a_plan();
    let real = h.clock.game();
    let mut planner = Planner::default();
    planner.refresh(&h.registry, real, Some(1), false, 0);
    assert!(std::ptr::eq(planner.view(real), real));
    planner.refresh(&h.registry, real, Some(1), true, 0);
    assert!(planner.view(real).plant().gear().count() > 0);
    assert!(!std::ptr::eq(planner.view(real), real));
    // The windows only look into it in planning mode.
    assert!(std::ptr::eq(planner.shown(real), real));
    planner.on = true;
    let shelf = |g: &opendc_sim::GameState| g.campus().shelf((27, 33)).is_some();
    assert!(shelf(planner.shown(real)) && !shelf(real));

    let drawn = overlay(&h.registry, real, real.plan(1).unwrap());
    assert!(!drawn.ghosts.is_empty() && !drawn.marks.is_empty());
    assert!(drawn.ghosts.iter().all(|g| g.planned));
    assert!(drawn.anchor().is_some());
}

#[test]
fn planning_mode_keeps_a_way_back_to_its_window() {
    let mut h = with_a_plan();
    let info = Info {
        planning: Some("Second row".into()),
        ..plain_info(&h)
    };
    let world = World {
        registry: &h.registry,
        game: h.clock.game(),
        real: h.clock.game(),
    };
    let mut found = Vec::new();
    h.ui.pointer_moved(Some((320, TOOLBAR_HEIGHT + 11)));
    for event in [Event::Idle, Event::Press, Event::Release] {
        let mut frame = Frame::new([0; 4], 1);
        let (hud, art) = (&mut h.hud, &h.art);
        found = h.ui.pass(event, 0, &art.skin, &mut frame, |pass| {
            hud.build(pass, art, &info, &world)
        });
    }
    assert_eq!(found, [Action::Open(Screen::Plans)]);
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

#[test]
fn a_label_on_the_map_opens_its_plan() {
    let mut h = with_a_plan();
    let world = World {
        registry: &h.registry,
        game: h.clock.game(),
        real: h.clock.game(),
    };
    let info = Info {
        plan_tags: vec![(1, (200, 150))],
        ..plain_info(&h)
    };
    let mut found = Vec::new();
    h.ui.pointer_moved(Some((200, 156)));
    // The first pass is how the interface learns where the label is.
    for event in [Event::Idle, Event::Press, Event::Release] {
        let mut frame = Frame::new([0; 4], 1);
        let (hud, art) = (&mut h.hud, &h.art);
        found = h.ui.pass(event, 0, &art.skin, &mut frame, |pass| {
            hud.build(pass, art, &info, &world)
        });
    }
    assert_eq!(found, [Action::Open(Screen::Plans)]);
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

/// The racks of the example, saved as one blueprint, with one of them again
/// from a mod and a file that cannot be read.
fn with_blueprints() -> Harness {
    use crate::blueprints::{Entry, Key};
    use opendc_sim::blueprint::BlueprintFile;

    let mut h = built(
        include_str!("../../../../docs/examples/racks.toml"),
        3 * 24 * 60,
    );
    let racks = rack::standing_racks(h.clock.game());
    let blueprint = h.clock.game().capture_blueprint(&racks).unwrap();
    let mut mine = BlueprintFile::new("Web row", blueprint);
    mine.tags = vec!["web".into(), "row".into()];
    let one = h.clock.game().capture_blueprint(&racks[..1]).unwrap();
    let entries = [
        Entry {
            key: Key::Mine("Web row".into()),
            file: mine,
            written: 1,
        },
        Entry {
            key: Key::Mod {
                id: "base".into(),
                file: "blueprints/one.toml".into(),
            },
            file: BlueprintFile::new("One rack", one),
            written: 0,
        },
    ];
    h.hud
        .show_blueprints(&entries, &[("junk".into(), "not a blueprint".into())]);
    Screen::Blueprints.open(&mut h.ui);
    h
}

/// A spot in the blueprint window, counted from its left or right edge and
/// up from its foot.
fn in_blueprints(h: &Harness, x: i32, up: i32) -> (i32, i32) {
    let window = h.ui.window_rect(Screen::Blueprints.id()).unwrap();
    let x = if x < 0 {
        window.right() + x
    } else {
        window.x + x
    };
    (x, window.bottom() - up)
}

#[test]
fn the_blueprint_window_lists_the_library_and_places_from_it() {
    use opendc_sim::Command;
    use opendc_sim::plant::Facing;

    let mut h = with_blueprints();
    h.pass(Event::Idle, TOOLTIP_DELAY_MS);
    h.pass(Event::Idle, 0);
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());

    // Placing hands over to the map: the first button under the parts.
    let place = in_blueprints(&h, -160, 48);
    let actions = h.click(place);
    assert!(
        actions.contains(&Action::PickTool(Some(Tool::Blueprint))),
        "{actions:?}"
    );
    assert!(actions.contains(&Action::Close(Screen::Blueprints)));
    h.pass(Event::Idle, 0);
    h.ui.close(Screen::Blueprints.id());
    h.pass(Event::Idle, 0);
    Screen::Blueprints.open(&mut h.ui);

    // Set down on free floor, it says what it comes to.
    let tile = (24, 33);
    let (ghosts, marks) = h
        .hud
        .blueprint_marks(h.clock.game(), Some((tile, Facing::PosY)));
    assert!(!ghosts.is_empty() && !marks.is_empty());
    assert!(h.hud.aim_blueprint(h.clock.game(), tile, Facing::PosY));
    h.pass(Event::Idle, 0);
    h.pass(Event::Idle, TOOLTIP_DELAY_MS);
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());

    // As a plan only, the third button on the right.
    let as_plan = in_blueprints(&h, -80, 50);
    let actions = h.click(as_plan);
    let [Action::PlaceBlueprint(command)] = &actions[..] else {
        panic!("{actions:?}");
    };
    assert!(matches!(
        **command,
        Command::PlaceBlueprint {
            carry: None,
            plan: None,
            ..
        }
    ));
    h.clock.apply(&h.registry, command).unwrap();
    h.hud.blueprint_placed();
    h.pass(Event::Idle, 0);
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

#[test]
fn every_view_of_the_blueprint_window_has_its_text() {
    use blueprints::{BenchPanel, BlueprintAction};
    use opendc_sim::plant::{Facing, Kind};

    // Looking for a file to take in.
    let mut h = with_blueprints();
    h.pass(Event::Idle, 0);
    let import = in_blueprints(&h, 130, 29);
    let actions = h.click(import);
    assert!(
        matches!(
            &actions[..],
            [Action::Blueprint(BlueprintAction::Browse(_))]
        ),
        "{actions:?}"
    );
    h.hud.blueprint_files(
        "/tmp".into(),
        vec!["/tmp/a".into()],
        vec!["/tmp/b.toml".into()],
    );
    h.pass(Event::Idle, 0);
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());

    // Picking racks to save.
    let mut h = with_blueprints();
    h.pass(Event::Idle, 0);
    let from_site = in_blueprints(&h, 80, 47);
    let actions = h.click(from_site);
    assert!(
        actions.contains(&Action::PickTool(Some(Tool::PickRacks))),
        "{actions:?}"
    );
    let racks = rack::standing_racks(h.clock.game());
    h.hud.pick_blueprint_racks(&racks);
    h.pass(Event::Idle, TOOLTIP_DELAY_MS);
    let (_, marks) = h.hud.blueprint_marks(h.clock.game(), None);
    assert_eq!(marks.len(), racks.len());
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
    h.hud.cancel_blueprint_tool(&Tool::PickRacks);

    // Editing the list, with each row picked in turn.
    h.hud
        .choose_blueprint(crate::blueprints::Key::Mine("Web row".into()));
    h.hud.edit_chosen_blueprint();
    let held = h.clock.game().plant().gear().filter(|(_, g)| {
        matches!(
            g.kind,
            Kind::Rack(_) | Kind::Server { .. } | Kind::Switch(_) | Kind::Pdu(_)
        )
    });
    for row in 0..held.count() {
        h.hud.edit_blueprint_row(row);
        h.pass(Event::Idle, TOOLTIP_DELAY_MS);
    }
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());

    // The workbench, with its window and without.
    h.hud.set_bench_panel(Some(BenchPanel {
        name: "Web row".into(),
        mine: true,
        lost: 2,
    }));
    h.hud.say_blueprints("ui.blueprints.said.unsound", "", true);
    h.pass(Event::Idle, TOOLTIP_DELAY_MS);
    h.ui.close(Screen::Blueprints.id());
    h.pass(Event::Idle, 0);
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
    let (ghosts, _) = h
        .hud
        .blueprint_marks(h.clock.game(), Some(((30, 30), Facing::PosX)));
    assert!(ghosts.is_empty(), "nothing is being placed");
}

fn script(h: &mut Harness, orders: &str) {
    let steps = crate::script::parse(orders).unwrap();
    crate::script::apply(&h.registry, &mut h.clock, &steps).unwrap();
}

#[test]
fn a_blueprint_of_one_rack_is_aimed_into_an_empty_rack() {
    use opendc_sim::Command;
    use opendc_sim::blueprint::BlueprintTarget;
    use opendc_sim::plant::Facing;

    let mut h = with_blueprints();
    let tile = (24, 33);
    // An empty rack, bought and stood on free floor.
    let had = rack::standing_racks(h.clock.game());
    script(
        &mut h,
        r#"
[[command]]
OrderParts = { part = "base:rack/open_42", length_m = 0, count = 1 }

[[command]]
wait = 10080
"#,
    );
    let rack = h
        .clock
        .game()
        .plant()
        .gear()
        .filter(|(_, g)| matches!(g.kind, opendc_sim::plant::Kind::Rack(_)))
        .map(|(id, _)| id)
        .find(|id| !had.contains(id))
        .expect("it has arrived");
    script(
        &mut h,
        &format!(
            r#"
[[command]]
Install = {{ items = [{{ gear = {rack}, place = {{ Floor = {{ tile = [24, 33], facing = "PosY" }} }} }}] }}

[[command]]
wait = 1440
"#
        ),
    );

    // The ready-made blueprint of one rack, and its Place button.
    h.hud.choose_blueprint(crate::blueprints::Key::Mod {
        id: "base".into(),
        file: "blueprints/one.toml".into(),
    });
    h.pass(Event::Idle, 0);
    h.click(in_blueprints(&h, -160, 48));
    h.ui.close(Screen::Blueprints.id());
    h.pass(Event::Idle, 0);
    Screen::Blueprints.open(&mut h.ui);
    assert!(h.hud.aim_blueprint(h.clock.game(), tile, Facing::PosY));
    h.pass(Event::Idle, 0);
    h.pass(Event::Idle, 0);
    let actions = h.click(in_blueprints(&h, -80, 50));
    let [Action::PlaceBlueprint(command)] = &actions[..] else {
        panic!("{actions:?}");
    };
    let Command::PlaceBlueprint { placement, .. } = &**command else {
        panic!("{command:?}");
    };
    assert_eq!(placement.target, BlueprintTarget::Fill { rack });
}

#[test]
fn an_area_is_selected_copied_and_moved() {
    use opendc_data::geom::Rect;
    use opendc_sim::Command;
    use opendc_sim::plant::Facing;

    let mut h = with_blueprints();
    let mut actions = Vec::new();
    h.hud.begin_area(&mut actions);
    assert!(actions.contains(&Action::PickTool(Some(Tool::SelectArea))));

    // Boxes add up, and one begun on a chosen tile is taken away.
    let room: Vec<_> = Rect::new(20, 29, 5, 5).tiles().collect();
    let more: Vec<_> = Rect::new(25, 29, 2, 2).tiles().collect();
    let chosen = |h: &Harness| h.hud.area_return().unwrap();
    h.hud.pick_area((20, 29), &room, false);
    assert!(chosen(&h).contains("25"), "{}", chosen(&h));
    h.hud.pick_area((25, 29), &more, true);
    assert!(chosen(&h).contains("29"), "{}", chosen(&h));
    h.hud.pick_area((25, 29), &more, true);
    assert!(chosen(&h).contains("25"), "{}", chosen(&h));
    let (_, marks) = h.hud.blueprint_marks(h.clock.game(), None);
    assert_eq!(marks.len(), 25);

    // The window for what is selected. Copy hands over to the map.
    h.pass(Event::Idle, 0);
    h.pass(Event::Idle, TOOLTIP_DELAY_MS);
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
    let actions = h.click(in_blueprints(&h, -100, 84));
    assert!(
        actions.contains(&Action::PickTool(Some(Tool::Blueprint))),
        "{actions:?}"
    );
    let (ghosts, marks) = h
        .hud
        .blueprint_marks(h.clock.game(), Some(((19, 17), Facing::NegX)));
    assert!(ghosts.len() >= 2 && marks.len() > 25);
    h.hud.turn_aimed(false);
    h.hud.turn_aimed(true);
    assert!(h.hud.aim_blueprint(h.clock.game(), (19, 17), Facing::NegX));
    Screen::Blueprints.open(&mut h.ui);
    h.pass(Event::Idle, 0);
    h.pass(Event::Idle, TOOLTIP_DELAY_MS);
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
    h.hud.blueprint_placed();

    // Moving: pick where, then confirm.
    let mut actions = Vec::new();
    h.hud.begin_area(&mut actions);
    h.hud.pick_area((20, 29), &room, false);
    h.pass(Event::Idle, 0);
    h.pass(Event::Idle, 0);
    let actions = h.click(in_blueprints(&h, -100, 66));
    assert!(
        actions.contains(&Action::PickTool(Some(Tool::Blueprint))),
        "{actions:?}"
    );
    assert!(h.hud.aim_blueprint(h.clock.game(), (21, 32), Facing::PosY));
    Screen::Blueprints.open(&mut h.ui);
    h.pass(Event::Idle, 0);
    h.pass(Event::Idle, TOOLTIP_DELAY_MS);
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
    let actions = h.click(in_blueprints(&h, -100, 50));
    let Some(Action::MoveArea(command)) = actions.iter().find(|a| matches!(a, Action::MoveArea(_)))
    else {
        panic!("{actions:?}");
    };
    assert!(matches!(**command, Command::MoveArea { .. }));
    h.clock.apply(&h.registry, command).unwrap();
    h.hud.move_started();
    h.pass(Event::Idle, 0);
    h.pass(Event::Idle, TOOLTIP_DELAY_MS);
    assert_eq!(h.clock.game().moves().count(), 1);
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

/// The cooling window, with units stored and standing, wired and not, and
/// racks open and blanked.
#[test]
fn the_cooling_window_has_all_of_its_text() {
    use opendc_sim::plant::{Facing, HeatStage, Kind, Place, Placement};
    use opendc_sim::{Complexity, Skill};

    let mut h = built(include_str!("../../../../docs/examples/racks.toml"), 3000);
    let units = |h: &Harness| -> Vec<u32> {
        h.clock
            .game()
            .plant()
            .gear()
            .filter(|(_, g)| matches!(g.kind, Kind::Cooler(_)))
            .map(|(n, _)| n)
            .collect()
    };
    let given = units(&h);
    assert_eq!(given.len(), 2, "a coil and a condenser");
    let see_all = |h: &mut Harness| {
        Screen::Cooling.open(&mut h.ui);
        for unit in units(h) {
            h.hud.cooling.show_unit(unit);
            h.pass(Event::Idle, 0);
        }
        for tab in [super::cooling::Tab::Racks, super::cooling::Tab::Rooms] {
            h.hud.cooling.tab = tab;
            h.pass(Event::Idle, 0);
        }
    };
    see_all(&mut h);
    // Both stand, one on the wall and one behind it.
    let north = (24, 29);
    let items = vec![
        Placement {
            gear: given[0],
            place: Place::Wall {
                tile: north,
                side: Facing::NegY,
            },
        },
        Placement {
            gear: given[1],
            place: Place::Yard {
                tile: (north.0, north.1 - 1),
                facing: Facing::PosY,
            },
        },
    ];
    h.clock
        .apply(&h.registry, &Command::Install { items })
        .unwrap();
    see_all(&mut h);
    h.clock.skip(&h.registry, 3000);
    see_all(&mut h);
    // A room can be set at each level.
    for level in [
        Complexity::Engineer,
        Complexity::Expert,
        Complexity::Technician,
    ] {
        let command = Command::SetLevel {
            skill: Skill::Cooling,
            level,
        };
        // Refused where the level is that already.
        let _ = h.clock.apply(&h.registry, &command);
        see_all(&mut h);
    }
    // Every sort of thing that can be ordered has its words.
    Screen::Servers.open(&mut h.ui);
    h.hud.servers.show_parts("cooling_unit");
    h.pass(Event::Idle, 0);
    // A machine that is too warm is told of, with the temperature.
    let racks: Vec<u32> = h
        .clock
        .game()
        .plant()
        .gear()
        .filter(|(_, g)| matches!(g.kind, Kind::Rack(_)))
        .map(|(n, _)| n)
        .collect();
    let command = Command::SetBlanking {
        rack: racks[0],
        fitted: true,
    };
    h.clock.apply(&h.registry, &command).unwrap();
    see_all(&mut h);
    let mut game = h.clock.game().clone();
    let floors: Vec<_> = game.campus().floors().map(|(t, _)| t).collect();
    for tile in floors {
        game.plant_mut().set_air(tile, 40_000);
    }
    for _ in 0..3 {
        game.step(&h.registry);
    }
    h.clock = Clock::resume(game);
    let world = World {
        registry: &h.registry,
        game: h.clock.game(),
        real: h.clock.game(),
    };
    let found = super::trouble::find(&world, &h.hud.strings);
    assert!(found.iter().any(|p| p.text.contains("°C")), "{found:?}");
    assert!(
        h.clock
            .game()
            .plant()
            .gear()
            .any(|(_, g)| g.climate.stage > HeatStage::Warm)
    );
    for gear in units(&h).into_iter().chain(racks) {
        h.hud.preset_why(gear);
        Screen::Why.open(&mut h.ui);
        h.pass(Event::Idle, 0);
    }
    Screen::Problems.open(&mut h.ui);
    Screen::Business.open(&mut h.ui);
    h.pass(Event::Idle, 0);
    assert!(!super::cooling::heat_marks(h.clock.game()).is_empty());
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

#[test]
fn a_servers_health_has_all_of_its_text() {
    use opendc_data::defs::Management;
    use opendc_sim::plant::{Component, Kind, management_port};

    for management in [None, Some(Management::Dedicated), Some(Management::Shared)] {
        let mut h = Harness::new();
        for board in h.registry.motherboard.values_mut() {
            board.spec.item.management = management;
        }
        let steps =
            crate::script::parse(include_str!("../../../../docs/examples/racks.toml")).unwrap();
        crate::script::apply(&h.registry, &mut h.clock, &steps).unwrap();
        h.clock.skip(&h.registry, 3000);
        let (server, rack, port) = {
            let plant = h.clock.game().plant();
            plant
                .gear()
                .find_map(|(n, g)| match (&g.kind, g.place) {
                    (Kind::Server { .. }, opendc_sim::plant::Place::Rack { rack, .. }) => {
                        Some((n, rack, management_port(&h.registry, &g.kind)))
                    }
                    _ => None,
                })
                .unwrap()
        };
        assert_eq!(port.is_some(), management.is_some());
        let see = |h: &mut Harness| {
            h.hud.show_rack(rack);
            h.hud.racks.select_gear(server);
            Screen::Rack.open(&mut h.ui);
            h.pass(Event::Idle, 0);
            h.hud.preset_why(server);
            Screen::Why.open(&mut h.ui);
            Screen::Problems.open(&mut h.ui);
            Screen::Drives.open(&mut h.ui);
            Screen::Business.open(&mut h.ui);
            h.pass(Event::Idle, 0);
        };
        see(&mut h);
        let mut game = h.clock.game().clone();
        for part in [None, Some(Component::Fan), Some(Component::Psu(0))] {
            game.plant_mut().break_part(server, part);
        }
        h.clock = Clock::resume(game);
        see(&mut h);
        assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
    }
}

/// The water plant: its equipment, pipes at each level, loops, a broken pump,
/// a heat wave and the water utility.
#[test]
fn chilled_water_has_all_of_its_text() {
    use opendc_data::defs::Service;
    use opendc_sim::plant::Kind;
    use opendc_sim::{Complexity, Skill};

    let mut h = built(include_str!("../../../../docs/examples/water.toml"), 3000);
    let units: Vec<u32> = h
        .clock
        .game()
        .plant()
        .gear()
        .filter(|(_, g)| matches!(g.kind, Kind::Cooler(_)))
        .map(|(n, _)| n)
        .collect();
    assert!(h.clock.game().campus().capacity(Service::Water) > 0);
    let see_all = |h: &mut Harness| {
        Screen::Cooling.open(&mut h.ui);
        h.hud.cooling.tab = super::cooling::Tab::Units;
        for &unit in &units {
            h.hud.cooling.show_unit(unit);
            h.pass(Event::Idle, 0);
            h.hud.preset_why(unit);
            Screen::Why.open(&mut h.ui);
            h.pass(Event::Idle, 0);
            Screen::Cooling.open(&mut h.ui);
        }
        h.hud.cooling.tab = super::cooling::Tab::Water;
        h.pass(Event::Idle, 0);
        for screen in [Screen::Problems, Screen::Utilities, Screen::Business] {
            screen.open(&mut h.ui);
            h.pass(Event::Idle, 0);
        }
        h.hud.utilities.tab = super::utilities::Tab::Water;
        Screen::Utilities.open(&mut h.ui);
        h.pass(Event::Idle, 0);
        Screen::Power.open(&mut h.ui);
        h.pass(Event::Idle, 0);
    };
    see_all(&mut h);
    // By hand each pipe is offered on its own, and a loop can be taken apart.
    for level in [Complexity::Engineer, Complexity::Expert] {
        let command = Command::SetLevel {
            skill: Skill::Cooling,
            level,
        };
        h.clock.apply(&h.registry, &command).unwrap();
        see_all(&mut h);
    }
    let piped: Vec<u32> = h
        .clock
        .game()
        .plant()
        .links()
        .filter(|(_, l)| matches!(l.a, opendc_sim::plant::End::Pipe { .. }))
        .map(|(n, _)| n)
        .collect();
    assert!(!piped.is_empty());
    h.clock
        .apply(
            &h.registry,
            &Command::Disconnect {
                links: vec![piped[0]],
            },
        )
        .unwrap();
    h.clock.skip(&h.registry, 600);
    see_all(&mut h);
    // A hot room, no water, a broken pump and a heat wave.
    let mut game = h.clock.game().clone();
    for &unit in &units {
        game.plant_mut().spoil(unit);
        game.plant_mut().reveal_for_test(unit);
    }
    let today = game.day_number();
    game.weather_mut().bring_now(today, 5, 9_000);
    let floors: Vec<_> = game.campus().floors().map(|(t, _)| t).collect();
    for tile in floors {
        game.plant_mut().set_air(tile, 40_000);
    }
    for _ in 0..90 {
        game.step(&h.registry);
    }
    h.clock = Clock::resume(game);
    see_all(&mut h);
    for key in [
        "heat_wave_forecast",
        "heat_wave_begins",
        "heat_wave_ends",
        "water_failed",
        "water_back",
    ] {
        h.hud.strings.get(&format!("ui.business.news.{key}"));
    }
    h.hud.servers.show_parts("cooling_unit");
    Screen::Servers.open(&mut h.ui);
    h.pass(Event::Idle, 0);
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

/// Rack water, in-row coolers and humidity, at every level.
#[test]
fn liquid_cooling_and_humidity_have_all_of_their_text() {
    use opendc_sim::plant::Kind;
    use opendc_sim::{Complexity, Skill};

    let mut h = built(include_str!("../../../../docs/examples/liquid.toml"), 3000);
    let of = |h: &Harness, rack: bool| -> Vec<u32> {
        h.clock
            .game()
            .plant()
            .gear()
            .filter(|(_, g)| match g.kind {
                Kind::Rack(_) => rack,
                Kind::Cooler(_) => !rack,
                _ => false,
            })
            .map(|(n, _)| n)
            .collect()
    };
    let (units, racks) = (of(&h, false), of(&h, true));
    assert!(racks.iter().all(|&r| {
        let gear = h.clock.game().plant().item(r).unwrap();
        gear.fitting.is_some()
    }));
    let see_all = |h: &mut Harness| {
        Screen::Cooling.open(&mut h.ui);
        h.hud.cooling.tab = super::cooling::Tab::Units;
        for &unit in &units {
            h.hud.cooling.show_unit(unit);
            h.pass(Event::Idle, 0);
        }
        h.hud.cooling.tab = super::cooling::Tab::Racks;
        for &rack in &racks {
            h.hud.cooling.show_rack(rack);
            h.pass(Event::Idle, 0);
        }
        for tab in [super::cooling::Tab::Rooms, super::cooling::Tab::Water] {
            h.hud.cooling.tab = tab;
            h.pass(Event::Idle, 0);
        }
        for screen in [Screen::Problems, Screen::Business] {
            screen.open(&mut h.ui);
            h.pass(Event::Idle, 0);
        }
    };
    see_all(&mut h);
    for level in [Complexity::Engineer, Complexity::Expert] {
        let command = Command::SetLevel {
            skill: Skill::Cooling,
            level,
        };
        h.clock.apply(&h.registry, &command).unwrap();
        see_all(&mut h);
    }
    // Pipes off, so that the fittings can come off and others be offered.
    let piped: Vec<u32> = h
        .clock
        .game()
        .plant()
        .links()
        .filter(|(_, l)| matches!(l.a, opendc_sim::plant::End::Pipe { .. }))
        .map(|(n, _)| n)
        .collect();
    let command = Command::Disconnect { links: piped };
    h.clock.apply(&h.registry, &command).unwrap();
    h.clock.skip(&h.registry, 600);
    see_all(&mut h);
    for &rack in &racks {
        let command = Command::SetRackWater { rack, part: None };
        h.clock.apply(&h.registry, &command).unwrap();
    }
    see_all(&mut h);
    // Air too dry and too damp.
    for damp in [100, 900] {
        let mut game = h.clock.game().clone();
        let campus = game.campus().clone();
        game.plant_mut().set_damp(&campus, damp);
        h.clock = Clock::resume(game);
        see_all(&mut h);
    }
    for key in [
        "ui.business.news.air_too_dry",
        "ui.business.news.air_too_damp",
        "ui.problem.dry_plate",
        "ui.cooling.state.no_coolant",
        "error.wrong_water_end",
        "error.rack_still_piped",
    ] {
        h.hud.strings.get(key);
    }
    for kind in ["cooling_unit", "cooler"] {
        h.hud.servers.show_parts(kind);
        Screen::Servers.open(&mut h.ui);
        h.pass(Event::Idle, 0);
    }
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

#[test]
fn maintenance_and_spare_units_have_all_of_their_text() {
    use opendc_sim::plant::{Every, Kind, Plant, RunMode};
    use opendc_sim::{Complexity, Skill};

    let mut h = built(include_str!("../../../../docs/examples/liquid.toml"), 3000);
    let units: Vec<u32> = h
        .clock
        .game()
        .plant()
        .gear()
        .filter(|(_, g)| matches!(g.kind, Kind::Cooler(_)))
        .map(|(n, _)| n)
        .collect();
    let see_all = |h: &mut Harness| {
        Screen::Cooling.open(&mut h.ui);
        h.hud.cooling.new_upkeep = true;
        h.hud.cooling.new_airflow = true;
        for &unit in &units {
            h.hud.cooling.show_unit(unit);
            h.pass(Event::Idle, 0);
            h.hud.cooling.show_upkeep(unit);
            h.pass(Event::Idle, 0);
        }
        h.hud.cooling.tab = super::cooling::Tab::Rooms;
        for screen in [Screen::Problems, Screen::Business, Screen::Power] {
            screen.open(&mut h.ui);
            h.pass(Event::Idle, 0);
        }
    };
    see_all(&mut h);
    // Worn, faulty and broken gear, at each level of chores.
    for level in [
        Complexity::Technician,
        Complexity::Engineer,
        Complexity::Expert,
    ] {
        for skill in [Skill::Chores, Skill::Cooling] {
            let command = Command::SetLevel { skill, level };
            // The level may be the one it is.
            let _ = h.clock.apply(&h.registry, &command);
        }
        for harm in 0..3 {
            let mut game = h.clock.game().clone();
            for &unit in &units {
                match harm {
                    0 => game.plant_mut().set_wear(unit, 40_000),
                    1 => game.plant_mut().spoil(unit),
                    _ => game.plant_mut().wreck(unit),
                }
                if harm == 1 {
                    game.plant_mut().reveal_for_test(unit);
                }
            }
            let mut tried = Clock::resume(game);
            std::mem::swap(&mut h.clock, &mut tried);
            see_all(&mut h);
            std::mem::swap(&mut h.clock, &mut tried);
        }
    }
    // Units standing by and off.
    for (i, &unit) in units.iter().enumerate() {
        let plant = h.clock.game().plant();
        let takes_power = plant
            .item(unit)
            .and_then(|g| Plant::cooler_of(&h.registry, g))
            .is_some_and(|u| u.role.takes_power());
        if takes_power {
            let mode = if i.is_multiple_of(2) {
                RunMode::Off
            } else {
                RunMode::Standby
            };
            let command = Command::SetRunMode { gear: unit, mode };
            if h.clock.apply(&h.registry, &command).is_err() {
                let command = Command::SetRunMode {
                    gear: unit,
                    mode: RunMode::Off,
                };
                h.clock.apply(&h.registry, &command).unwrap();
            }
            let command = Command::SetChecks {
                gear: unit,
                every: Every::Yearly,
            };
            h.clock.apply(&h.registry, &command).unwrap();
        }
    }
    h.clock.skip(&h.registry, 120);
    see_all(&mut h);
    for key in [
        "ui.business.news.cooler_broke",
        "ui.business.news.upkeep_arrives",
        "ui.cooling.taking_turns",
        "ui.upkeep.condition.due",
        "ui.upkeep.state.leaking",
        "ui.upkeep.job.check",
        "error.cannot_stand_by",
    ] {
        h.hud.strings.get(key);
    }
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

#[test]
fn ducts_and_open_frames_have_all_of_their_text() {
    use opendc_sim::plant::{Plant, is_room_unit};

    let mut h = built(include_str!("../../../../docs/examples/ducts.toml"), 3000);
    let game = h.clock.game();
    let units: Vec<u32> = game
        .plant()
        .gear()
        .filter(|(_, g)| Plant::cooler_of(&h.registry, g).is_some_and(|u| is_room_unit(u.role)))
        .map(|(n, _)| n)
        .collect();
    // The technician has joined both vents to the same unit.
    let ducted = units.iter().any(|&unit| {
        let tile = game.plant().tile_of(unit).unwrap();
        let vents = game.plant().duct_vents(&h.registry, game.campus(), tile);
        !vents.supply.is_empty() && !vents.returns.is_empty() && vents.one_sided == 0
    });
    assert!(ducted);
    // No other unit has been given half of the run on the way past.
    assert!(units.iter().all(|&unit| {
        let tile = game.plant().tile_of(unit).unwrap();
        let vents = game.plant().duct_vents(&h.registry, game.campus(), tile);
        vents.one_sided == 0
    }));
    Screen::Cooling.open(&mut h.ui);
    for &unit in &units {
        h.hud.cooling.show_unit(unit);
        h.pass(Event::Idle, 0);
    }
    for screen in [Screen::Business, Screen::Build] {
        screen.open(&mut h.ui);
        h.pass(Event::Idle, 0);
    }
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
    // The racks of the liquid example: an open frame and a cabinet.
    let mut h = built(include_str!("../../../../docs/examples/liquid.toml"), 3000);
    Screen::Cooling.open(&mut h.ui);
    h.hud.cooling.tab = super::cooling::Tab::Racks;
    h.pass(Event::Idle, 0);
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

#[test]
fn the_weather_heat_label_and_hourly_charts_have_their_text() {
    use opendc_sim::business::HOURS_SHOWN;

    let mut h = Harness::new();
    // On the heat map, over the floor and over the grass.
    for over in [(20, 30), (1, 1)] {
        h.heat_over = Some(over);
        h.pass(Event::Idle, 0);
    }
    h.heat_over = None;
    // Charts before the first hour, and after some days.
    Screen::Monitor.open(&mut h.ui);
    h.pass(Event::Idle, 0);
    h.clock.skip(&h.registry, 5 * 24 * 60);
    assert!(h.clock.game().business().hours().len() >= HOURS_SHOWN);
    h.pass(Event::Idle, 0);
    // A heat wave on its way, and the setting.
    Screen::Settings.open(&mut h.ui);
    let mut game = h.clock.game().clone();
    let today = game.day_number();
    game.weather_mut().bring_now(today + 2, 3, 9_000);
    let info = plain_info(&h);
    let world = World {
        registry: &h.registry,
        game: &game,
        real: &game,
    };
    let mut frame = Frame::new([0; 4], 1);
    let (hud, art) = (&mut h.hud, &h.art);
    h.ui.pass(Event::Idle, 0, &art.skin, &mut frame, |pass| {
        hud.build(pass, art, &info, &world)
    });
    for key in ["ui.weather.wave_now", "ui.weather.wave_help"] {
        h.hud.strings.get(key);
    }
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

#[test]
fn the_network_builder_orders_what_is_put_together() {
    use opendc_sim::Command;

    let mut h = Harness::new();
    Screen::NetBuild.open(&mut h.ui);
    h.pass(Event::Idle, 0);
    let window = h.ui.window_rect(Screen::NetBuild.id()).unwrap();
    // The button that orders, at the foot of the right-hand side.
    let order = (window.x + 490, window.bottom() - 43);
    let actions = h.click(order);
    let built = actions.iter().find_map(|a| match a {
        Action::Issue(Command::OrderChassis { design, count: 1 }) => Some((**design).clone()),
        _ => None,
    });
    let built = built.unwrap_or_else(|| panic!("{actions:?}"));
    let case = &h.registry.net_chassis[&built.build.chassis].spec.item;
    assert!(built.build.card(1).is_none());
    // The second line card's slot, then the first card offered under "Empty".
    let slot = 2 + 1 + usize::from(case.supervisor_slots) + usize::from(case.fabric_slots) + 1;
    h.hud.netbuild.row = Some(slot);
    h.pass(Event::Idle, 0);
    h.click((window.x + 260, window.y + 16 + 13 + 22 + 11));
    let draft = h.hud.netbuild.draft.clone().expect("something changed");
    assert!(draft.build.card(1).is_some(), "{draft:?}");
    // Every line has its choices and their words, at both ends of the scale.
    for row in 0..30 {
        h.hud.netbuild.row = Some(row);
        h.pass(Event::Idle, TOOLTIP_DELAY_MS);
    }
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

#[test]
fn a_modular_device_in_a_rack_has_all_of_its_text() {
    use opendc_sim::plant::{Kind, NetBuild, NetDesign, Place, Placement, starter_build};
    use opendc_sim::{Command, Complexity, Skill};

    let mut h = Harness::new();
    script(&mut h, include_str!("../../../../docs/examples/racks.toml"));
    let case: opendc_data::Id = "base:net_chassis/aurelian_m3".parse().unwrap();
    let build: NetBuild = starter_build(&h.registry, &case, |_| true);
    let design = NetDesign {
        build: build.clone(),
        os: Some("base:net_os/openweft".parse().unwrap()),
    };
    let command = Command::OrderChassis {
        design: Box::new(design),
        count: 1,
    };
    h.clock.apply(&h.registry, &command).unwrap();
    script(&mut h, "[[command]]\nwait = 20160\n");
    let (gear, _) = h
        .clock
        .game()
        .plant()
        .gear()
        .find(|(_, g)| matches!(g.kind, Kind::Chassis(_)))
        .expect("it has come");
    let rack = rack::standing_racks(h.clock.game())[1];
    let install = Command::Install {
        items: vec![Placement {
            gear,
            place: Place::Rack { rack, unit: 20 },
        }],
    };
    h.clock.apply(&h.registry, &install).unwrap();
    script(&mut h, "[[command]]\nwait = 1440\n");

    let see = |h: &mut Harness| {
        h.hud.show_rack(rack);
        h.hud.racks.front = true;
        h.hud.racks.select_gear(gear);
        Screen::Rack.open(&mut h.ui);
        h.pass(Event::Idle, TOOLTIP_DELAY_MS);
        h.hud.racks.front = false;
        h.pass(Event::Idle, TOOLTIP_DELAY_MS);
        h.pass(Event::Idle, TOOLTIP_DELAY_MS);
        h.ui.close(Screen::Rack.id());
        h.hud.netbuild.show(Some(gear));
        Screen::NetBuild.open(&mut h.ui);
        for row in 0..20 {
            h.hud.netbuild.row = Some(row);
            h.pass(Event::Idle, TOOLTIP_DELAY_MS);
        }
        h.ui.close(Screen::NetBuild.id());
        h.hud.preset_why(gear);
        Screen::Why.open(&mut h.ui);
        h.pass(Event::Idle, TOOLTIP_DELAY_MS);
        h.ui.close(Screen::Why.id());
        Screen::Inventory.open(&mut h.ui);
        h.pass(Event::Idle, 0);
        h.ui.close(Screen::Inventory.id());
    };
    see(&mut h);
    let expert = Command::SetLevel {
        skill: Skill::Network,
        level: Complexity::Expert,
    };
    let _ = h.clock.apply(&h.registry, &expert);
    // A change that waits, then a restart under way.
    let mut more = build;
    more.set_card(1, more.card(0).cloned());
    let refit = Command::RefitChassis {
        gear,
        build: Box::new(more),
    };
    h.clock.apply(&h.registry, &refit).unwrap();
    see(&mut h);
    let cancel = Command::CancelRefit { gear };
    h.clock.apply(&h.registry, &cancel).unwrap();
    let system = Command::SetNetOs { gear, os: None };
    h.clock.apply(&h.registry, &system).unwrap();
    see(&mut h);
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

#[test]
fn spare_cables_have_all_of_their_text() {
    use opendc_sim::plant::End;
    use opendc_sim::{Command, CommandError, Complexity, Skill};

    let mut h = Harness::new();
    script(&mut h, include_str!("../../../../docs/examples/racks.toml"));
    let rack = rack::standing_racks(h.clock.game())[0];
    let plant = h.clock.game().plant();
    // A cable between two switches or servers, and the switch at one end.
    let (cable, switch) = plant
        .links()
        .find_map(|(id, l)| match (l.a, l.b) {
            (End::Net { gear: a, .. }, End::Net { gear: b, .. }) => [a, b]
                .into_iter()
                .find(|&g| plant.spanning_tree(&h.registry, g).is_some())
                .map(|g| (id, g)),
            _ => None,
        })
        .expect("the example cables a server to a switch");
    for level in [Complexity::Engineer, Complexity::Expert] {
        let command = Command::SetLevel {
            skill: Skill::Network,
            level,
        };
        let _ = h.clock.apply(&h.registry, &command);
        h.hud.show_rack(rack);
        h.hud.racks.front = false;
        Screen::Rack.open(&mut h.ui);
        h.hud.racks.select_gear(switch);
        h.pass(Event::Idle, TOOLTIP_DELAY_MS);
        h.hud.racks.selection = rack::Selection::Link(cable);
        h.pass(Event::Idle, TOOLTIP_DELAY_MS);
        h.ui.close(Screen::Rack.id());
        h.hud.preset_why(switch);
        Screen::Why.open(&mut h.ui);
        h.pass(Event::Idle, TOOLTIP_DELAY_MS);
        h.ui.close(Screen::Why.id());
        // Every device, so that pairs and routers show their text, and the
        // night's backups.
        let gear: Vec<u32> = h.clock.game().plant().gear().map(|(id, _)| id).collect();
        for id in gear {
            h.hud.racks.select_gear(id);
            h.pass(Event::Idle, TOOLTIP_DELAY_MS);
        }
        h.ui.close(Screen::Rack.id());
        Screen::Business.open(&mut h.ui);
        h.pass(Event::Idle, TOOLTIP_DELAY_MS);
        h.ui.close(Screen::Business.id());
    }
    for error in [
        CommandError::LevelCutsOff,
        CommandError::CannotPair,
        CommandError::PairUnfit,
        CommandError::AlreadyPaired,
        CommandError::TooManyLines,
    ] {
        h.hud.strings.get(error.key());
    }
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

#[test]
fn vlans_and_security_have_all_of_their_text() {
    use opendc_sim::plant::{End, Subnet, VlanPurpose};
    use opendc_sim::{Command, CommandError, Complexity, Skill};

    let mut h = Harness::new();
    script(&mut h, include_str!("../../../../docs/examples/racks.toml"));
    let rack = rack::standing_racks(h.clock.game())[0];
    let plant = h.clock.game().plant();
    let (cable, switch, port) = plant
        .links()
        .find_map(|(id, l)| match (l.a, l.b) {
            (End::Net { gear: a, .. }, End::Net { gear: b, port })
                if plant.item(b).is_some_and(|g| g.kind.is_switch())
                    && plant.item(a).is_some_and(|g| !g.kind.is_switch()) =>
            {
                Some((id, b, port))
            }
            (End::Net { gear: a, port }, End::Net { gear: b, .. })
                if plant.item(a).is_some_and(|g| g.kind.is_switch())
                    && plant.item(b).is_some_and(|g| !g.kind.is_switch()) =>
            {
                Some((id, a, port))
            }
            _ => None,
        })
        .expect("the example cables a server to a switch");
    for level in [Complexity::Engineer, Complexity::Expert] {
        let command = Command::SetLevel {
            skill: Skill::Network,
            level,
        };
        let _ = h.clock.apply(&h.registry, &command);
        let make = Command::CreateVlan {
            number: 10,
            name: "Acme".into(),
            purpose: VlanPurpose::Client,
        };
        let _ = h.clock.apply(&h.registry, &make);
        let tag = Command::SetPortVlan {
            gear: switch,
            port,
            vlan: Some(10),
        };
        let _ = h.clock.apply(&h.registry, &tag);
        let range = Command::SetVlanRange {
            vlan: 10,
            range: Some(Subnet::of_vlan(10, 26)),
        };
        let _ = h.clock.apply(&h.registry, &range);
        h.hud.show_rack(rack);
        h.hud.racks.front = false;
        Screen::Rack.open(&mut h.ui);
        h.hud.racks.selection = rack::Selection::Link(cable);
        h.pass(Event::Idle, TOOLTIP_DELAY_MS);
        let gear: Vec<u32> = h.clock.game().plant().gear().map(|(id, _)| id).collect();
        for id in gear {
            h.hud.racks.select_gear(id);
            h.pass(Event::Idle, TOOLTIP_DELAY_MS);
        }
        h.ui.close(Screen::Rack.id());
        Screen::Business.open(&mut h.ui);
        h.pass(Event::Idle, TOOLTIP_DELAY_MS);
        h.ui.close(Screen::Business.id());
        Screen::Problems.open(&mut h.ui);
        h.pass(Event::Idle, TOOLTIP_DELAY_MS);
        h.ui.close(Screen::Problems.id());
    }
    // What only shows when something is going on.
    for key in [
        "ui.security.attacked",
        "ui.security.path",
        "ui.security.null_route",
        "ui.security.abuse",
        "ui.security.filtered",
        "ui.security.filter_on",
        "ui.security.filter_off",
        "ui.security.filter_tip",
        "ui.security.null_on",
        "ui.security.null_off",
        "ui.security.null_tip",
        "ui.security.holes",
        "ui.security.patch",
        "ui.security.patch_tip",
        "ui.security.filters_router",
        "ui.security.filters_firewall",
        "ui.security.problem_attack",
        "ui.security.problem_hole",
        "ui.security.problem_abuse",
        "ui.why.vlan_wrong",
        "ui.why.vlan_blocked",
        "ui.why.no_address",
        "ui.why.address_clash",
        "ui.levels.separate",
        "ui.vlan.leaking",
        "ui.business.fault.wrong_vlan",
        "ui.business.fault_at.wrong_vlan",
        "ui.business.fault.vlan_blocked",
        "ui.business.fault_at.vlan_blocked",
        "ui.business.fault.no_address",
        "ui.business.fault_at.no_address",
        "ui.business.fault.address_clash",
        "ui.business.fault_at.address_clash",
        "ui.business.news.vlan_leak",
        "ui.business.news.attack_began",
        "ui.business.news.attack_ended",
        "ui.business.news.hole_found",
        "ui.business.news.hole_found_makers",
        "ui.business.news.breach",
        "ui.business.news.abuse_began",
        "ui.business.news.abuse_blocked",
    ] {
        h.hud.strings.get(key);
    }
    for error in [
        CommandError::NetworkNotEngineer,
        CommandError::BadVlanNumber,
        CommandError::VlanReserved,
        CommandError::VlanTaken,
        CommandError::TooManyVlans,
        CommandError::UnknownVlan,
        CommandError::VlanInUse,
        CommandError::NotATrunk,
        CommandError::NotKeptApart,
        CommandError::BadRange,
        CommandError::NotUnderAttack,
    ] {
        h.hud.strings.get(error.key());
    }
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

#[test]
fn the_map_and_company_windows_have_all_their_text() {
    use opendc_sim::Command;
    let mut h = Harness::new();
    let mut game = h.clock.game().clone();
    for (place, name) in [("us_fl", "Orlando"), ("eu_de", "Frankfurt")] {
        let id = format!("base:place/{place}").parse().unwrap();
        game.apply(
            &h.registry,
            &Command::BuySite {
                place: id,
                name: name.into(),
            },
        )
        .unwrap();
    }
    h.clock = Clock::resume(game);
    Screen::Map.open(&mut h.ui);
    Screen::Company.open(&mut h.ui);
    Screen::NewGame.open(&mut h.ui);
    h.pass(Event::Idle, 0);
    let window = h.ui.window_rect(Screen::Company.id()).unwrap();
    // Each tab of the company window, then a card.
    for i in 0..5 {
        h.click((window.right() - 300 + i * 60 + 20, window.y + 24));
        h.pass(Event::Idle, 0);
    }
    h.click((window.x + 60, window.y + 80));
    h.hud.place = Some("base:place/us_fl".parse().unwrap());
    h.pass(Event::Idle, 0);
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

#[test]
fn firewall_rules_and_addresses_have_all_of_their_text() {
    use opendc_sim::plant::{NetService, Rule, Subnet};
    use opendc_sim::{Command, CommandError, Complexity, Skill};

    let mut h = Harness::new();
    // Nothing to show yet.
    Screen::Rules.open(&mut h.ui);
    h.pass(Event::Idle, TOOLTIP_DELAY_MS);
    script(&mut h, include_str!("../../../../docs/examples/racks.toml"));
    let registry = h.registry.clone();
    let plant = h.clock.game().plant();
    let router = plant
        .gear()
        .map(|(id, _)| id)
        .find(|&id| plant.has_rules(&registry, id))
        .expect("the example has a router");
    let server = plant
        .gear()
        .find(|(_, g)| matches!(g.kind, opendc_sim::plant::Kind::Server { .. }))
        .map(|(id, _)| id)
        .unwrap();
    for level in [
        Complexity::Technician,
        Complexity::Engineer,
        Complexity::Expert,
    ] {
        let _ = h.clock.apply(
            &registry,
            &Command::SetLevel {
                skill: Skill::Network,
                level,
            },
        );
        if level == Complexity::Expert {
            let _ = h.clock.apply(
                &registry,
                &Command::SetVlanRange {
                    vlan: 1,
                    range: Some(Subnet {
                        net: 10 << 24 | 1 << 8,
                        prefix: 24,
                    }),
                },
            );
            let _ = h.clock.apply(
                &registry,
                &Command::SetDhcpPool {
                    vlan: 1,
                    pool: Some((10 << 24 | 1 << 8 | 2, 10 << 24 | 1 << 8 | 100)),
                },
            );
            let _ = h.clock.apply(
                &registry,
                &Command::SetStaticAddress {
                    gear: server,
                    address: Some(10 << 24 | 1 << 8 | 200),
                },
            );
            let _ = h.clock.apply(
                &registry,
                &Command::SetRules {
                    gear: router,
                    rules: Some(vec![Rule {
                        vlan: Some(1),
                        service: Some(NetService::Web),
                        allow: false,
                    }]),
                },
            );
        }
        h.hud.show_rules(router);
        h.hud.rules.picked = Some(0);
        Screen::Rules.open(&mut h.ui);
        h.pass(Event::Idle, TOOLTIP_DELAY_MS);
        h.ui.close(Screen::Rules.id());
        let rack = rack::standing_racks(h.clock.game())[0];
        h.hud.show_rack(rack);
        Screen::Rack.open(&mut h.ui);
        for id in [router, server] {
            h.hud.racks.select_gear(id);
            h.pass(Event::Idle, TOOLTIP_DELAY_MS);
        }
        h.ui.close(Screen::Rack.id());
        Screen::Problems.open(&mut h.ui);
        h.hud.preset_why(server);
        Screen::Why.open(&mut h.ui);
        h.pass(Event::Idle, TOOLTIP_DELAY_MS);
        h.ui.close(Screen::Problems.id());
        h.ui.close(Screen::Why.id());
    }
    // What only shows when something is going on.
    for key in [
        "ui.rules.none",
        "ui.rules.guarded",
        "ui.rules.open",
        "ui.rules.kept",
        "ui.rules.automatic",
        "ui.rules.own",
        "ui.rules.allow",
        "ui.rules.deny",
        "ui.rules.any_vlan",
        "ui.rules.any_service",
        "ui.rules.make_allow",
        "ui.rules.make_deny",
        "ui.rules.up",
        "ui.rules.down",
        "ui.rules.reset",
        "ui.rules.summary_guarded",
        "ui.rules.summary_open",
        "ui.rules.problem_open",
        "ui.why.rule_denied",
        "ui.why.pool_full",
        "ui.why.same_address",
        "ui.why.address_in_pool",
        "ui.why.outside_block",
        "ui.business.fault.rule_denied",
        "ui.business.fault_at.rule_denied",
        "ui.business.fault.pool_full",
        "ui.business.fault_at.pool_full",
        "ui.business.fault.bad_address",
        "ui.business.fault_at.bad_address",
        "ui.business.news.hole_found_servers",
        "ui.business.news.intrusion_blocked",
        "ui.business.news.intrusion",
        "ui.security.server_holes",
        "ui.security.patch_server_tip",
        "ui.security.problem_no_firewall",
        "ui.security.problem_managed_none",
        "ui.security.problem_managed_short",
        "ui.address.dhcp",
        "ui.address.static",
        "ui.address.to_static",
        "ui.address.to_dhcp",
        "ui.address.tip",
        "ui.address.pool",
        "ui.address.pool_all",
        "ui.address.pool_smaller",
        "ui.address.pool_whole",
        "ui.address.pool_tip",
    ] {
        h.hud.strings.get(key);
    }
    for service in NetService::ALL {
        h.hud
            .strings
            .get(&format!("ui.rules.service.{}", service.name()));
    }
    for error in [
        CommandError::NoRuleList,
        CommandError::TooManyRules,
        CommandError::NoRange,
        CommandError::BadAddress,
    ] {
        h.hud.strings.get(error.key());
    }
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

#[test]
fn the_business_tabs_open_in_their_own_windows() {
    use super::business::Tab as BusinessTab;
    let mut h = Harness::new();
    for (tab, screen) in [
        (BusinessTab::Pools, Screen::Business),
        (BusinessTab::Tickets, Screen::Business),
        (BusinessTab::Staff, Screen::Staff),
        (BusinessTab::Bank, Screen::Finance),
        (BusinessTab::Ads, Screen::Finance),
        (BusinessTab::Rivals, Screen::Finance),
        (BusinessTab::Research, Screen::Research),
    ] {
        let world = World {
            registry: &h.registry,
            game: h.clock.game(),
            real: h.clock.game(),
        };
        let mut actions = Vec::new();
        h.hud
            .go_to(&world, trouble::Goto::Business(tab), &mut actions);
        assert_eq!(actions, [Action::Open(screen)], "{tab:?}");
        screen.open(&mut h.ui);
        h.pass(Event::Idle, 0);
    }
    // Each window kept the tab it was sent to last.
    assert_eq!(h.hud.business.tab, BusinessTab::Tickets);
    assert_eq!(h.hud.business.finance, Some(BusinessTab::Rivals));
    // Finance has its own row of three tabs; the first is the bank.
    let window = h.ui.window_rect(Screen::Finance.id()).unwrap();
    for other in [Screen::Business, Screen::Staff, Screen::Research] {
        h.ui.close(other.id());
    }
    h.click((window.x + 10, window.y + 16 + 8));
    assert_eq!(h.hud.business.finance, Some(BusinessTab::Bank));
    assert_eq!(h.hud.business.tab, BusinessTab::Tickets);
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

#[test]
fn every_glossary_link_has_an_entry_and_every_entry_a_text() {
    let h = Harness::new();
    let english = &h.registry.lang["en"];
    let terms = h.hud.strings.glossary_terms();
    assert!(terms.len() >= 40, "{}", terms.len());
    for term in &terms {
        let body = format!("glossary.{term}.body");
        assert!(english.contains_key(&body), "{body}");
    }
    let mut links = 0;
    for (key, text) in english {
        let mut rest = text.as_str();
        while let Some(start) = rest.find("[[") {
            let end = rest[start..].find("]]").expect(key) + start;
            let inner = &rest[start + 2..end];
            let term = inner.split('|').next().unwrap();
            assert!(terms.iter().any(|t| t == term), "{key}: {term}");
            links += 1;
            rest = &rest[end..];
        }
    }
    assert!(links >= 15 + 20, "{links}");
}

#[test]
fn links_show_as_words_and_open_the_glossary() {
    let mut h = Harness::new();
    let text = h.hud.strings.get("ui.why.feed");
    assert_ne!(text, opendc_ui::plain(&text));
    assert_eq!(opendc_ui::plain(&text), "Circuit breaker {} feeds {}");
    // The glossary lists every entry, and a link in an entry leads on.
    h.hud.glossary.show("ups");
    Screen::Glossary.open(&mut h.ui);
    h.pass(Event::Idle, 0);
    let window = h.ui.window_rect(Screen::Glossary.id()).unwrap();
    let mut found = None;
    'search: for y in (window.y + 16..window.bottom()).step_by(2) {
        for x in (window.x + 160..window.right()).step_by(3) {
            h.click((x, y));
            if h.hud.glossary.shown() != Some("ups") {
                found = h.hud.glossary.shown().map(str::to_owned);
                break 'search;
            }
        }
    }
    assert_eq!(found.as_deref(), Some("generator"));
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

#[test]
fn the_glossary_finds_entries_by_their_words() {
    let mut h = Harness::new();
    Screen::Glossary.open(&mut h.ui);
    h.pass(Event::Idle, 0);
    let window = h.ui.window_rect(Screen::Glossary.id()).unwrap();
    h.click((window.x + 20, window.y + 16 + 8));
    for c in "compressor".chars() {
        h.pass(Event::Type(c), 0);
    }
    // The first entry left is the one clicked.
    h.click((window.x + 20, window.y + 16 + 20 + 6));
    assert_eq!(h.hud.glossary.shown(), Some("crac"));
}

#[test]
fn the_tutorial_names_the_keys_bound_now() {
    use super::tutorial::Step;
    use crate::keys::{Binding, KeyAction, Mods};
    use winit::keyboard::KeyCode;
    let mut h = Harness::new();
    let welcome = h.hud.tutorial_body(Step::Welcome);
    assert!(welcome.contains("W A S D"), "{welcome}");
    assert!(
        welcome.contains("F1 hides or shows this window"),
        "{welcome}"
    );
    assert!(!welcome.contains("Press H"), "{welcome}");
    assert!(!welcome.contains("{}"), "{welcome}");
    let mut keys = crate::keys::Keys::default();
    keys.bind(KeyAction::Servers, 0, KeyCode::F11).unwrap();
    keys.bind(
        KeyAction::Tutorial,
        0,
        Binding::new(KeyCode::KeyH, Mods::NONE),
    )
    .unwrap_err();
    keys.bind(
        KeyAction::Tutorial,
        0,
        Binding::new(KeyCode::F12, Mods::ALT),
    )
    .unwrap();
    h.hud.keybinds.keys = keys;
    let rack = h.hud.tutorial_body(Step::Rack);
    assert!(rack.contains("Servers window (F11)"), "{rack}");
    let welcome = h.hud.tutorial_body(Step::Welcome);
    assert!(welcome.contains("Alt+F12 hides"), "{welcome}");
    for step in Step::ALL {
        let body = h.hud.tutorial_body(step);
        assert!(!body.contains("{}"), "{step:?}: {body}");
    }
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

#[test]
fn the_tutorial_starts_in_the_back_room_whatever_comes_first() {
    let h = Harness::new();
    let mut ids = starts(&h.registry);
    ids.reverse();
    let back_room: Id = "base:start/starter_room".parse().unwrap();
    assert_eq!(super::new_game::tutorial_start(&ids), Some(&back_room));
}

#[test]
fn the_main_menu_has_mods_credits_and_the_version() {
    let mut h = Harness::new();
    let mut found = Vec::new();
    for y in (0..360).step_by(4) {
        let mut info = plain_info(&h);
        info.menu = Some(Menu::Main);
        h.ui.pointer_moved(Some((60, y)));
        for event in [Event::Press, Event::Release] {
            let world = World {
                registry: &h.registry,
                game: h.clock.game(),
                real: h.clock.game(),
            };
            let mut frame = opendc_render::Frame::new([0; 4], 1);
            let (hud, art) = (&mut h.hud, &h.art);
            let actions = h.ui.pass(event, 0, &art.skin, &mut frame, |pass| {
                hud.build(pass, art, &info, &world)
            });
            for action in actions {
                if found.last() != Some(&action) {
                    found.push(action);
                }
            }
        }
    }
    for choice in [MenuChoice::Mods, MenuChoice::Feedback, MenuChoice::Credits] {
        assert!(found.contains(&Action::Menu(choice)), "{found:?}");
    }
    assert!(
        h.hud.version_line().contains("1.0"),
        "{}",
        h.hud.version_line()
    );
    Screen::Credits.open(&mut h.ui);
    h.pass(Event::Idle, 0);
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

#[test]
fn feedback_opens_a_filled_in_issue() {
    let mut h = Harness::new();
    Screen::Feedback.open(&mut h.ui);
    h.pass(Event::Idle, TOOLTIP_DELAY_MS);
    h.hud.feedback.kind = crate::feedback::Kind::Idea;
    h.hud.feedback.title = "More fans".into();
    h.hud.feedback.text = "Bigger & louder".into();
    let window = h.ui.window_rect(Screen::Feedback.id()).unwrap();
    let mut sent = None;
    for y in (window.bottom() - 30..window.bottom()).rev() {
        for action in h.click((window.right() - 40, y)) {
            if let Action::OpenLink(url) = action {
                sent = Some(url);
            }
        }
        if sent.is_some() {
            break;
        }
    }
    let url = sent.expect("Send opens a link");
    assert!(url.starts_with("https://github.com/AntiSyntax0/OpenDC/issues/new?template=feedback.md&title=%5BIdea%5D%20More%20fans&body=Bigger%20%26%20louder"), "{url}");
    for part in ["Version", "System", "Difficulty", "Sites"] {
        assert!(url.contains(part), "{part} in {url}");
    }
    h.pass(Event::Idle, TOOLTIP_DELAY_MS);
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

#[test]
fn data_names_follow_the_language_and_fall_back_to_the_data() {
    let mut h = Harness::new();
    let r104: Id = "base:chassis/r104".parse().unwrap();
    let r212: Id = "base:chassis/r212".parse().unwrap();
    let english = h.registry.chassis[&r104].clone();
    let other = h.registry.chassis[&r212].clone();
    // A language of a mod's own, with one entry's name and nothing more.
    let key = opendc_data::Registry::text_key(&r104, "name");
    assert_eq!(key, "data.base.chassis.r104.name");
    let mut zz = h.registry.lang["en"].clone();
    zz.insert(key, "Kast R104".to_owned());
    h.registry.lang.insert("zz".to_owned(), zz);
    let fingerprint = h.registry.fingerprint();

    let shown = h.hud.set_language(&h.registry, Some("zz"));
    assert_eq!(shown.chassis[&r104].name, "Kast R104");
    assert_eq!(shown.chassis[&r104].description, english.description);
    assert_eq!(shown.chassis[&r212].name, other.name);
    assert_eq!(shown.name_of(&r104), Some("Kast R104"));
    // The catalog shows it, and a name the simulation wrote down is shown
    // in the language too.
    assert_eq!(h.hud.parts[&r104].name, "Kast R104");
    assert_eq!(h.hud.strings.data_name(&english.name), "Kast R104");
    assert_eq!(h.hud.strings.data_name("Someone's own"), "Someone's own");
    // What the game is played with is untouched.
    assert_eq!(h.registry.chassis[&r104].name, english.name);
    assert_eq!(h.registry.fingerprint(), fingerprint);

    // In English, the data's own text.
    let shown = h.hud.set_language(&h.registry, Some("en"));
    assert_eq!(shown.chassis[&r104].name, english.name);
    assert_eq!(h.hud.parts[&r104].name, english.name);
    assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
}

#[test]
fn every_language_but_english_is_marked_machine_translated() {
    let mut h = Harness::new();
    let choices = super::settings::language_choices(&h.hud.strings);
    let marked: Vec<_> = choices.iter().filter(|c| c.2).filter_map(|c| c.0).collect();
    let others: Vec<_> = crate::locale::LANGUAGES
        .iter()
        .map(|(code, _)| *code)
        .filter(|code| *code != "en")
        .collect();
    assert_eq!(marked, others);
    assert!(
        choices
            .iter()
            .all(|c| c.2 != matches!(c.0, None | Some("en")))
    );
    // The locale tab draws the mark with its text, in English and French.
    for code in ["en", "fr"] {
        let _ = h.hud.set_language(&h.registry, Some(code));
        h.hud.settings.show(super::settings::Tab::Locale);
        Screen::Settings.open(&mut h.ui);
        h.pass(Event::Idle, 0);
        assert_eq!(h.hud.strings.take_missing(), Vec::<String>::new());
    }
    let mark = h.hud.strings.get("ui.settings.machine_translated");
    assert_ne!(mark, "ui.settings.machine_translated");
}
