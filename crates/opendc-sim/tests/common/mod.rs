//! A starting room with a powered, cabled rack, shared by the tests.

#![allow(dead_code, unused_imports)]

use std::path::Path;

use opendc_data::geom::Tile;
use opendc_data::{Id, Limits, Registry, discover, load};
use opendc_sim::plant::{End, Facing, Kind, LinkSpec, Place, Placement};
use opendc_sim::server::Design;
use opendc_sim::{Command, CommandError as E, GameState, NewGame, Session, TICKS_PER_DAY, Terms};

pub const DAY: u64 = TICKS_PER_DAY as u64;
/// Tiles of the starting room, which spans (19, 29) to (28, 36).
pub const RACK_A: Tile = (21, 31);
pub const RACK_B: Tile = (24, 31);
/// The panel hangs on the far wall.
pub const PANEL: Tile = (21, 29);

pub fn registry() -> Registry {
    let mods = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mods");
    let (sources, errors) = discover(&mods, Limits::default());
    assert!(errors.is_empty(), "{errors:?}");
    load(sources, None)
        .unwrap_or_else(|e| panic!("{e}"))
        .registry
}

pub fn id(text: &str) -> Id {
    format!("base:{text}").parse().unwrap()
}

pub fn options(region: &str) -> NewGame {
    NewGame {
        start: id("start/starter_room"),
        region: id(&format!("region/{region}")),
        place: None,
        company_name: "Test".into(),
        failure_percent: 100,
        late_percent: 0,
        // Tests bring about the outages they want.
        terms: Terms {
            outage_percent: 0,
            // Tests of anything but routers cable switches straight to a line.
            router_rule: false,
            ..Terms::default()
        },
        complexity: Default::default(),
        levels: None,
        seed: 3,
    }
}

/// A game that records what is done to it.
pub struct World {
    pub registry: Registry,
    pub session: Session,
}

impl World {
    pub fn new(region: &str) -> Self {
        Self::with(options(region))
    }

    pub fn with(options: NewGame) -> Self {
        let registry = registry();
        let session = Session::new(&registry, options).unwrap();
        Self { registry, session }
    }

    pub fn game(&self) -> &GameState {
        self.session.state()
    }

    pub fn apply(&mut self, command: Command) {
        let quote = self.game().quote(&self.registry, &command);
        assert_eq!(quote.error, None, "{command:?}");
        let cash = self.game().company().cash;
        self.session.issue(&self.registry, command).unwrap();
        // Charges that are not fees happen at once and match the quote.
        assert_eq!(cash.minus(self.game().company().cash), quote.cost);
    }

    /// Does what may have a cost that is not the quote's to the cent.
    pub fn apply_any(&mut self, command: Command) {
        self.session.issue(&self.registry, command).unwrap();
    }

    /// Issues a command and says how it went.
    pub fn game_mut_try(&mut self, command: Command) -> Result<(), E> {
        self.session.issue(&self.registry, command).map(|_| ())
    }

    pub fn refused(&mut self, command: Command) -> E {
        let before = self.game().hash();
        let error = self
            .session
            .issue(&self.registry, command)
            .expect_err("should be refused");
        assert_eq!(self.game().hash(), before);
        error
    }

    pub fn run(&mut self, ticks: u64) {
        for _ in 0..ticks {
            self.session.step(&self.registry);
        }
    }

    /// Passes time until everything ordered, built and queued is done.
    pub fn settle(&mut self) {
        for _ in 0..60 * DAY {
            let game = self.game();
            let idle = game.shop().orders().is_empty()
                && game.campus().queue().len() == 0
                && game.plant().jobs().next().is_none();
            if idle {
                return;
            }
            self.run(1);
        }
        let game = self.game();
        panic!(
            "never settled: {:?} {:?} {:?}",
            game.shop().orders(),
            game.campus().queue().collect::<Vec<_>>(),
            game.plant().jobs().collect::<Vec<_>>()
        );
    }

    pub fn part(&mut self, part: &str, count: u16) {
        self.apply(Command::OrderParts {
            part: id(part),
            length_m: 0,
            count,
        });
    }

    /// The pieces of equipment of one part, in the order they arrived.
    pub fn all(&self, part: &str) -> Vec<u32> {
        let wanted = id(part);
        self.game()
            .plant()
            .gear()
            .filter(|(_, g)| g.kind.part() == Some(&wanted))
            .map(|(n, _)| n)
            .collect()
    }

    pub fn servers(&self) -> Vec<u32> {
        self.game()
            .plant()
            .gear()
            .filter(|(_, g)| matches!(g.kind, Kind::Server { .. }))
            .map(|(n, _)| n)
            .collect()
    }

    pub fn place(&mut self, gear: u32, place: Place) {
        self.apply(Command::Install {
            items: vec![Placement { gear, place }],
        });
    }

    pub fn connect(&mut self, links: Vec<LinkSpec>) {
        self.apply(Command::Connect { links });
    }

    pub fn lay(&mut self, kind: &str, tiles: &[Tile]) {
        self.apply(Command::LayTrays {
            tiles: tiles.to_vec(),
            kind: id(&format!("tray/{kind}")),
        });
    }
}

/// Every tile from one to another, going along x and then along y.
pub fn run_of(from: Tile, to: Tile) -> Vec<Tile> {
    let mut tiles = vec![from];
    let mut at = from;
    while at.0 != to.0 {
        at.0 += (to.0 - at.0).signum();
        tiles.push(at);
    }
    while at.1 != to.1 {
        at.1 += (to.1 - at.1).signum();
        tiles.push(at);
    }
    tiles
}

pub fn web(registry: &Registry) -> Design {
    preset_design(registry, "web")
}

pub fn preset_design(registry: &Registry, name: &str) -> Design {
    let preset = &registry.server_design[&id(&format!("server_design/{name}"))].spec;
    Design::from_preset(registry, preset).unwrap()
}

/// A rack with a panel feeding one PDU, a switch with an uplink and two web
/// servers, all cabled up and running.
pub struct Room {
    pub world: World,
    pub rack: u32,
    pub panel: u32,
    pub pdu: u32,
    pub switch: u32,
    pub servers: Vec<u32>,
    pub uplink: u32,
}

pub fn room(region: &str) -> Room {
    room_with(options(region))
}

pub fn room_with(options: NewGame) -> Room {
    let strip = match options.region.name() {
        "na" => "pdu/na_120v_20a",
        _ => "pdu/eu_1u_16a",
    };
    room_using(options, strip)
}

/// The same room with another power strip, on the same breaker.
pub fn room_using(options: NewGame, pdu_part: &str) -> Room {
    room_serving(options, pdu_part, "web")
}

/// The same with other servers, which need two supplies each.
pub fn room_serving(options: NewGame, pdu_part: &str, preset: &str) -> Room {
    room_designed(options, pdu_part, |registry| {
        preset_design(registry, preset)
    })
}

/// The same with servers of any design.
pub fn room_designed(
    options: NewGame,
    pdu_part: &str,
    design: impl FnOnce(&Registry) -> Design,
) -> Room {
    let region = options.region.name().to_owned();
    let region = region.as_str();
    let mut world = World::with(options);
    let panel_part = if region == "na" {
        "panel/na_100"
    } else {
        "panel/eu_63"
    };
    let breaker = if region == "na" {
        "breaker/na_20a_1p"
    } else {
        "breaker/eu_16a_1p"
    };
    world.apply(Command::LayShelving {
        along_y: false,
        tiles: vec![(27, 30), (27, 31)],
        kind: id("shelving/steel"),
    });
    world.lay("power_overhead", &run_of(PANEL, (21, 31)));
    let uplink = world
        .game()
        .campus()
        .hookups()
        .find(|(h, _)| world.game().campus().handoff(&world.registry, *h).is_some())
        .map(|(h, _)| h)
        .unwrap();
    let inside = world.game().campus().indoor_end(uplink).unwrap();
    world.lay("data_overhead", &run_of(inside, RACK_A));
    // Shelves make room for the rack.
    world.run(DAY);
    world.part("rack/open_42", 1);
    world.part(panel_part, 1);
    world.part(pdu_part, 1);
    world.part("switch/gig_24", 1);
    world.apply(Command::OrderServers {
        name: "Web".into(),
        design: design(&world.registry),
        count: 2,
    });
    world.settle();
    let rack = world.all("rack/open_42")[0];
    let panel = world.all(panel_part)[0];
    let pdu = world.all(pdu_part)[0];
    let switch = world.all("switch/gig_24")[0];
    let servers = world.servers();
    world.place(
        rack,
        Place::Floor {
            tile: RACK_A,
            facing: Facing::PosY,
        },
    );
    world.place(
        panel,
        Place::Wall {
            tile: PANEL,
            side: Facing::NegY,
        },
    );
    let items = world.game().plant().plan_mount(
        &world.registry,
        world.game().campus(),
        rack,
        &[servers[0], servers[1], switch, pdu],
        &[],
    );
    assert_eq!(items.len(), 4);
    world.apply(Command::Install { items });
    let mut feed = LinkSpec::new(
        End::Breaker { panel, slot: 0 },
        End::Input { pdu },
        id("cable/feed"),
    );
    feed.breaker = Some(id(breaker));
    world.connect(vec![feed]);
    let cords = world
        .game()
        .plant()
        .plan_rack_power(&world.registry, world.game().campus(), rack);
    // Two supplies on each server and one on the switch.
    assert_eq!(cords.len(), 5);
    world.connect(cords);
    let first = LinkSpec::new(
        End::Net {
            gear: servers[0],
            port: 0,
        },
        End::Net {
            gear: switch,
            port: 0,
        },
        id("cable/cat6"),
    );
    let mut cables = vec![first.clone()];
    cables.extend(
        world
            .game()
            .plant()
            .plan_repeat(&world.registry, world.game().campus(), &first),
    );
    assert_eq!(cables.len(), 2);
    cables.push(LinkSpec::new(
        End::Net {
            gear: switch,
            port: 23,
        },
        End::Uplink {
            hookup: uplink,
            port: 0,
        },
        id("cable/cat6"),
    ));
    world.connect(cables);
    world.settle();
    Room {
        world,
        rack,
        panel,
        pdu,
        switch,
        servers,
        uplink,
    }
}
