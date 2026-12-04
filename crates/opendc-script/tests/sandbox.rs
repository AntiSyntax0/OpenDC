//! What a script can and cannot do.

use std::path::Path;

use opendc_data::{Limits, LoadOutcome, ModScripts, ModSource, load};
use opendc_script::{Said, Scripts};
use opendc_sim::{GameState, Money, NewGame, TICKS_PER_DAY};

fn base() -> LoadOutcome {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mods/base");
    let source = ModSource::open(&path, Limits::default()).unwrap();
    load(vec![source], None).unwrap()
}

fn game(content: &LoadOutcome) -> GameState {
    let options = NewGame {
        start: "base:start/starter_room".parse().unwrap(),
        region: "base:region/na".parse().unwrap(),
        place: None,
        company_name: "Test".into(),
        seed: 7,
        failure_percent: 100,
        late_percent: 100,
        terms: Default::default(),
        complexity: Default::default(),
        levels: None,
    };
    GameState::new(&content.registry, &options).unwrap()
}

fn module(text: &str) -> Scripts {
    Scripts::new(&[ModScripts {
        mod_id: "test".into(),
        files: vec![("scripts/main.luau".into(), text.into())],
    }])
}

fn message(text: &str) -> Said {
    Said::Message {
        from: "test".into(),
        text: text.into(),
    }
}

/// Runs the scripts as the game does, and returns all they said.
fn run(
    content: &LoadOutcome,
    scripts: &mut Scripts,
    game: &mut GameState,
    ticks: u32,
) -> Vec<Said> {
    let mut said = Vec::new();
    for _ in 0..ticks {
        game.step(&content.registry);
        said.extend(scripts.after_tick(&content.registry, game));
    }
    said
}

/// Runs a script's start, and returns the reason it failed.
fn failure(text: &str) -> String {
    let content = base();
    let mut game = game(&content);
    let mut scripts = module(&format!("function on_start(game, state)\n{text}\nend"));
    match scripts.begin(&content.registry, &mut game).pop() {
        Some(Said::Failed { why, .. }) => why,
        other => panic!("{text}: {other:?}"),
    }
}

#[test]
fn hooks_run_at_their_times_and_state_is_kept() {
    let content = base();
    let mut game = game(&content);
    let text = r#"
        function on_start(game, state)
            state.starts = (state.starts or 0) + 1
            state.hours = 0
            state.days = {}
            opendc.message("hello " .. game.company .. " " .. game.complexity)
        end
        function on_hour(game, state)
            state.hours += 1
        end
        function on_day(game, state)
            table.insert(state.days, game.day)
        end
    "#;
    let mut scripts = module(text);
    let said = scripts.begin(&content.registry, &mut game);
    assert_eq!(said, [message("hello Test engineer")]);
    let said = run(&content, &mut scripts, &mut game, 2 * TICKS_PER_DAY);
    assert_eq!(said, []);
    let kept = game.script_state("test").unwrap().to_owned();
    assert_eq!(kept, r#"{"days":[2,3],"hours":48,"starts":1}"#);
    // Beginning again, as after loading, does not start over.
    assert_eq!(scripts.begin(&content.registry, &mut game), []);
    assert_eq!(game.script_state("test"), Some(kept.as_str()));
}

#[test]
fn what_a_script_asks_for_happens() {
    let content = base();
    let mut game = game(&content);
    let before = game.company().cash;
    let had: u32 = game.plant().spares().map(|(_, count)| count).sum();
    let text = r#"
        function on_start(game, state)
            opendc.add_money(250.5)
            opendc.give_part("base:drive/" .. state_of_drive(), 2)
            opendc.give_server("base:server_design/web")
            opendc.post_job("base:contract/" .. state_of_job())
        end
    "#;
    let drive = content.registry.drive.keys().next().unwrap();
    let job = content.registry.contract.keys().next().unwrap();
    let helpers = format!(
        "function state_of_drive() return '{}' end\nfunction state_of_job() return '{}' end",
        drive.name(),
        job.name()
    );
    let mut scripts = module(&format!("{helpers}\n{text}"));
    assert_eq!(scripts.begin(&content.registry, &mut game), []);
    let paid = Money::from_cents(25_050);
    assert_eq!(game.company().cash, before.plus(paid));
    assert_eq!(game.business().today().mods, paid);
    assert_eq!(game.business().offers().len(), 1);
    let spares: u32 = game.plant().spares().map(|(_, count)| count).sum();
    assert_eq!(spares, had + 2);
    let servers = game
        .plant()
        .stored()
        .filter(|(_, g)| matches!(g.kind, opendc_sim::plant::Kind::Server { .. }));
    assert_eq!(servers.count(), 1);
}

#[test]
fn the_same_game_gets_the_same_numbers() {
    let content = base();
    let text = r#"
        function on_hour(game, state)
            state.sum = (state.sum or 0) * 7 % 100003 + opendc.random(1000)
        end
    "#;
    let play = || {
        let mut game = game(&content);
        let mut scripts = module(text);
        scripts.begin(&content.registry, &mut game);
        run(&content, &mut scripts, &mut game, TICKS_PER_DAY);
        game
    };
    let (first, second) = (play(), play());
    assert_eq!(first.script_state("test"), second.script_state("test"));
    assert_eq!(first.hash(), second.hash());
}

#[test]
fn there_is_no_way_out_of_the_sandbox() {
    let content = base();
    let mut game = game(&content);
    let text = r#"
        function on_start()
            local found = {
                io = io, os = os, require = require, loadstring = loadstring,
                load = load, dofile = dofile, loadfile = loadfile,
                package = package, getfenv = getfenv, setfenv = setfenv,
                collectgarbage = collectgarbage,
            }
            for name in found do
                opendc.message("found " .. name)
            end
            if math.random ~= nil then opendc.message("found random") end
            assert(not pcall(function() string.upper = nil end))
            print("fine", 1, true)
        end
    "#;
    let mut scripts = module(text);
    assert_eq!(scripts.begin(&content.registry, &mut game), []);
}

#[test]
fn runaway_scripts_are_stopped_and_turned_off() {
    assert!(failure("while true do end").contains("too long"));
    // Catching the error does not buy more time.
    let caught = "while true do pcall(function() while true do end end) end";
    assert!(failure(caught).contains("too long"));
    let hungry = "local t = {} for i = 1, 1e9 do t[i] = string.rep('x', 100000) .. i end";
    assert!(failure(hungry).contains("memory"));
    let deep = "local function f() return 1 + f() end f()";
    assert!(!failure(deep).is_empty());

    let content = base();
    let mut game = game(&content);
    let mut scripts = module("function on_hour() error('broken') end");
    let said = run(&content, &mut scripts, &mut game, 180);
    assert_eq!(said.len(), 1, "{said:?}");
    // Loading a game gives it another chance.
    assert_eq!(scripts.begin(&content.registry, &mut game), []);
    assert_eq!(run(&content, &mut scripts, &mut game, 60).len(), 1);
}

#[test]
fn slow_library_calls_cannot_hold_the_game_for_long() {
    // Few checks, each after a lot of work inside the library.
    let text = "while true do table.move({}, 1, 20000000, 2, {}) end";
    let start = std::time::Instant::now();
    assert!(failure(text).contains("too long"));
    assert!(start.elapsed().as_secs() < 30, "{:?}", start.elapsed());
}

#[test]
fn bad_requests_fail_and_do_nothing() {
    for (text, why) in [
        ("opendc.add_money(0/0)", "amount of money"),
        ("opendc.add_money(1e300)", "amount of money"),
        ("opendc.give_part('nonsense', 1)", "not an ID"),
        ("opendc.give_part('base:drive/none', 1)", "UnknownItem"),
        ("opendc.give_part('base:drive/none', 1000)", "count"),
        ("for i = 1, 100 do opendc.add_money(1) end", "too much"),
        ("for i = 1, 100 do opendc.message('hi') end", "too many"),
        ("state.f = function() end", "cannot be kept"),
        ("state.self = state", "cannot be kept"),
        ("state.big = string.rep('x', 100000)", "too much"),
        ("syntax error here", "syntax"),
    ] {
        let found = failure(text);
        assert!(
            found.to_lowercase().contains(&why.to_lowercase()),
            "{text}: {found}"
        );
    }
    // Nothing a failed call asked for before failing is done.
    let content = base();
    let mut game = game(&content);
    let before = game.company().cash;
    let mut scripts = module("function on_start() opendc.add_money(5) error('no') end");
    scripts.begin(&content.registry, &mut game);
    assert_eq!(game.company().cash, before);
    assert_eq!(game.script_state("test"), None);
}
