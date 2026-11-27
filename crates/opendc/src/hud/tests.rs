use opendc_render::Frame;
use opendc_ui::{Event, TOOLTIP_DELAY_MS};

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
        let clock = Clock::new(&registry, &start, 8 * 60).unwrap();
        Self {
            ui,
            hud,
            art,
            registry,
            clock,
            tool: None,
        }
    }

    pub fn pass(&mut self, event: Event, now: u64) -> Vec<Action> {
        let info = Info {
            date: "2027-01-01   08:00".into(),
            cash: "$40,000".into(),
            speed: Speed::Normal,
            walls: WallMode::Cutaway,
            day_night: true,
            scale_choice: None,
            tile: None,
            tool: self.tool.clone(),
            remove: false,
            quote: None,
            refused: None,
            pointer: None,
        };
        let world = World {
            registry: &self.registry,
            game: self.clock.game(),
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

#[test]
fn toolbar_buttons_ask_for_their_actions() {
    let mut h = Harness::new();
    // Buttons are 19 pixels apart, with 10 more between groups.
    assert_eq!(h.click((12, 11)), [Action::SetSpeed(Speed::Paused)]);
    assert_eq!(
        h.click((3 + 3 * 19 + 9, 11)),
        [Action::SetSpeed(Speed::Fastest)]
    );
    assert_eq!(
        h.click((3 + 4 * 19 + 10 + 9, 11)),
        [Action::Toggle(Screen::Build)]
    );
    assert_eq!(
        h.click((3 + 7 * 19 + 10 + 9, 11)),
        [Action::Toggle(Screen::Catalog)]
    );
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
    for command in crate::script::parse(orders).unwrap() {
        h.clock.apply(&h.registry, &command).unwrap();
    }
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
fn the_build_window_picks_tools_and_modes() {
    let mut h = Harness::new();
    Screen::Build.open(&mut h.ui);
    let window = h.ui.window_rect(Screen::Build.id()).unwrap();
    let area = (window.x + 4, window.y + 16);
    assert_eq!(
        h.click((area.0 + 120, area.1 + 8)),
        [Action::SetRemove(true)]
    );
    // The first row is land.
    let first = (area.0 + 40, area.1 + 19 + 1 + 6);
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
fn choosing_a_start_asks_for_a_new_game() {
    let mut h = Harness::new();
    Screen::NewGame.open(&mut h.ui);
    let window = h.ui.window_rect(Screen::NewGame.id()).unwrap();
    let second = starts(&h.registry)[1].clone();
    assert_eq!(
        h.click((window.x + 100, window.y + 16 + 52 + 20)),
        [Action::NewGame(second)]
    );
}

#[test]
fn catalog_clicks_change_what_is_shown() {
    let mut h = Harness::new();
    Screen::Catalog.open(&mut h.ui);
    let window = h.ui.window_rect(Screen::Catalog.id()).unwrap();
    let area = (window.x + 4, window.y + 16);
    // The third category button, then the second part.
    h.click((area.0 + 40, area.1 + 2 * 17 + 8));
    assert_eq!(h.hud.category, 2);
    h.click((area.0 + 150, area.1 + 1 + 12 + 6));
    assert_eq!(h.hud.chosen[2], 1);
}

#[test]
fn settings_buttons_ask_for_changes() {
    let mut h = Harness::new();
    Screen::Settings.open(&mut h.ui);
    let window = h.ui.window_rect(Screen::Settings.id()).unwrap();
    let quit = (window.right() - 20, window.bottom() - 12);
    assert_eq!(h.click(quit), [Action::Quit]);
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
    assert_eq!(scale(None, 1.0, (1280, 800)), 1);
    assert_eq!(scale(None, 1.0, (1920, 1017)), 2);
    assert_eq!(scale(None, 1.5, (1920, 1017)), 2);
    assert_eq!(scale(None, 2.0, (2560, 1600)), 2);
    assert_eq!(scale(Some(3), 1.0, (2560, 1400)), 3);
    assert_eq!(scale(Some(4), 1.0, (1280, 800)), 2);
    assert_eq!(scale(Some(4), 1.0, (320, 200)), 1);
}
