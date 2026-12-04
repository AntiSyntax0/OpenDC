//! Drawing the campus: ground, walls, trays, connections and scenery.

use std::collections::BTreeMap;

/// Units to a bay: a full 42 unit rack shows five.
const BAY_UNITS: i32 = 9;

/// The height in units that a sprite name ends with, as in `front_sff_2u`.
fn device_height(name: &str) -> i32 {
    name.rsplit('_')
        .next()
        .and_then(|s| s.strip_suffix('u'))
        .and_then(|s| s.parse().ok())
        .unwrap_or(1)
}

use opendc_data::Id;
use opendc_data::defs::{CoolingRole, Service, TrayCarries, UnitRole};
use opendc_data::geom::{Axis, Edge, Tile};
use opendc_render::iso::{self, Camera, MapSize, Rotation, TILE_H, TILE_W, project};
use opendc_render::rack::{self as pixels, Side};
use opendc_render::{Frame, Rgba, WHITE, modulate};
use opendc_sim::campus::{Campus, TraySlot};
use opendc_sim::plant::Facing;

use crate::art::{self, Placed, Sprites, TrayLook};
use crate::daylight::Light;
use crate::fixtures;
use crate::site_life::{Actor, Look, SiteLife, Trade};

/// Pixels that anything on a tile may reach above it or beside it.
const REACH_UP: i32 = 72;
const REACH_SIDE: i32 = 32;
/// Tiles between street lamps.
const LAMP_SPACING: i32 = 8;
/// How solid a connection looks while it is being installed.
const PENDING_ALPHA: u8 = 140;
/// How solid something looks before the builders have finished it.
const GHOST_ALPHA: u8 = 90;
/// How solid roof gear is while the walls are cut down or hidden.
const ROOF_ALPHA: u8 = 150;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WallMode {
    /// Walls that would hide the inside of a room are cut down.
    #[default]
    Cutaway,
    Full,
    Hidden,
}

impl WallMode {
    pub fn next(self) -> Self {
        match self {
            Self::Cutaway => Self::Full,
            Self::Full => Self::Hidden,
            Self::Hidden => Self::Cutaway,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Cutaway => "cutaway",
            Self::Full => "full",
            Self::Hidden => "hidden",
        }
    }
}

/// Something drawn over the world to show what a tool would do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    /// A whole tile colored, as in the heat map.
    Fill(Tile, [u8; 4]),
    Tile(Tile, Rgba),
    Edge(Edge, Rgba),
    /// Where a trench would be dug.
    Trench(Tile),
}

/// Something that is not there yet, drawn where a tool would put it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ghost {
    pub shape: Shape,
    /// Whether it could be put there. It is tinted to say.
    pub allowed: bool,
    /// Whether it is part of a plan rather than what a tool would do.
    pub planned: bool,
}

impl Ghost {
    pub fn colored(self, allowed: bool) -> Self {
        Self { allowed, ..self }
    }

    fn tint(&self) -> Rgba {
        if self.planned {
            [140, 195, 255, 140]
        } else if self.allowed {
            [190, 255, 170, 190]
        } else {
            [255, 110, 90, 190]
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shape {
    Unit {
        tile: Tile,
        facing: Facing,
        role: UnitRole,
    },
    Floor {
        tile: Tile,
        kind: Id,
    },
    Wall {
        edge: Edge,
        kind: Id,
    },
    Tray {
        tile: Tile,
        kind: Id,
        overhead: bool,
        /// Toward +x, +y, -x and -y on the map.
        joined: [bool; 4],
    },
    Shelving {
        tile: Tile,
        kind: Id,
        along_x: bool,
    },
    Rack {
        tile: Tile,
        facing: Facing,
        part: Id,
    },
    Panel {
        edge: Edge,
    },
    /// A fan or unit on a wall.
    Hung {
        edge: Edge,
        role: CoolingRole,
    },
    /// A fan or unit that stands.
    Cooler {
        tile: Tile,
        facing: Facing,
        role: CoolingRole,
        roof: bool,
    },
    Hookup {
        edge: Edge,
        service: Service,
    },
}

impl Shape {
    /// The tile it is drawn with, for those that stand or lie on one.
    fn tile(&self) -> Option<Tile> {
        match *self {
            Self::Floor { tile, .. }
            | Self::Tray { tile, .. }
            | Self::Shelving { tile, .. }
            | Self::Rack { tile, .. }
            | Self::Unit { tile, .. }
            | Self::Cooler { tile, .. } => Some(tile),
            Self::Wall { .. } | Self::Panel { .. } | Self::Hung { .. } | Self::Hookup { .. } => {
                None
            }
        }
    }

    /// The edge it is drawn with, for those on one.
    fn edge(&self) -> Option<Edge> {
        match *self {
            Self::Wall { edge, .. }
            | Self::Panel { edge }
            | Self::Hung { edge, .. }
            | Self::Hookup { edge, .. } => Some(edge),
            _ => None,
        }
    }
}

/// How the campus is being looked at.
#[derive(Clone, Copy)]
pub struct View<'a> {
    pub walls: WallMode,
    pub light: Light,
    /// The tile under the pointer, when no tool is showing something else.
    pub hover: Option<Tile>,
    pub marks: &'a [Mark],
    /// What a tool would put there.
    pub ghosts: &'a [Ghost],
    /// What the construction crews are doing.
    pub life: &'a SiteLife,
    /// Whether cable trays show, with what lies in them.
    pub trays: bool,
    /// The colors the player has chosen.
    pub style: &'a opendc_sim::style::Style,
}

pub fn map_size(campus: &Campus) -> MapSize {
    MapSize {
        width: campus.width(),
        height: campus.height(),
    }
}

/// Where the middle of a tile is on the screen, in the screen's own pixels.
pub fn screen_point(camera: &Camera, map: MapSize, viewport: (u32, u32), tile: Tile) -> (f32, f32) {
    let (ox, oy) = camera.offset(map, viewport);
    let middle = (tile.0 as f32 + 0.5, tile.1 as f32 + 0.5);
    let (x, y) = project(map.rotate(camera.rotation, middle));
    let zoom = camera.zoom as f32;
    ((x + ox as f32) * zoom, (y + oy as f32) * zoom)
}

/// A view of the middle of the company's land.
pub fn default_camera(campus: &Campus, zoom: u32) -> Camera {
    let (mut x, mut y, mut count) = (0, 0, 0);
    for ty in 0..campus.height() {
        for tx in 0..campus.width() {
            if campus.owns((tx, ty)) {
                (x, y, count) = (x + tx, y + ty, count + 1);
            }
        }
    }
    let center = if count == 0 {
        (campus.width() as f32 / 2.0, campus.height() as f32 / 2.0)
    } else {
        let middle = |sum: i32| sum as f32 / count as f32 + 0.5;
        (middle(x), middle(y))
    };
    Camera {
        center,
        rotation: Rotation::default(),
        zoom,
    }
}

/// Which of the three grass tiles to use.
fn grass_variant((x, y): Tile) -> usize {
    ((x.wrapping_mul(73) ^ y.wrapping_mul(179)) >> 3).rem_euclid(3) as usize
}

/// Street lamps stand along the far side of each road, on land that is not
/// yours.
fn is_lamp(campus: &Campus, (x, y): Tile) -> bool {
    x % LAMP_SPACING == 4
        && !campus.owns((x, y))
        && !campus.is_road((x, y))
        && campus.tree((x, y)).is_none()
        && campus.is_road((x, y + 1))
}

/// Whether to draw a wall low, given the edge as the viewer sees it. The
/// viewer is on the side with larger coordinates, so a wall is in the way when
/// the tile behind it is indoors.
fn cut_down(mode: WallMode, behind_is_indoors: bool) -> bool {
    mode == WallMode::Cutaway && behind_is_indoors
}

fn axis_to_view(axis: Axis) -> iso::Axis {
    match axis {
        Axis::X => iso::Axis::X,
        Axis::Y => iso::Axis::Y,
    }
}

fn axis_from_view(axis: iso::Axis) -> Axis {
    match axis {
        iso::Axis::X => Axis::X,
        iso::Axis::Y => Axis::Y,
    }
}

/// A world edge as it lies in the rotated view.
fn view_edge(map: MapSize, rotation: Rotation, edge: Edge) -> Edge {
    let turned = map.rotate_edge(
        rotation,
        iso::Edge {
            x: edge.x,
            y: edge.y,
            axis: axis_to_view(edge.axis),
        },
    );
    Edge::new(turned.x, turned.y, axis_from_view(turned.axis))
}

/// The world step that points toward each arm of a tray as seen: +x, +y, -x
/// and -y in the view.
fn arm_steps(rotation: Rotation) -> [Tile; 4] {
    const STEPS: [Tile; 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];
    // Rotating the view by a quarter turn moves world +x to view +y.
    let turns = usize::from(rotation.quarter_turns());
    std::array::from_fn(|arm| STEPS[(arm + 4 - turns) % 4])
}

/// Someone or something of a crew, ready to be drawn.
struct Placing {
    /// Larger is nearer the viewer.
    depth: f32,
    at: (i32, i32),
    actor: Actor,
}

struct Painter<'a> {
    sprites: &'a Sprites,
    campus: &'a Campus,
    view: View<'a>,
    rotation: Rotation,
    frame: Frame,
}

impl Painter<'_> {
    fn lit(&mut self, sprite: Placed, at: (i32, i32)) {
        sprite.draw(&mut self.frame, at, self.view.light.ambient);
    }

    /// As `lit`, in a color of the player's palette if there is one.
    fn lit_in(&mut self, sprite: Placed, at: (i32, i32), color: Option<u8>) {
        let tint = match color {
            Some(c) => modulate(self.view.light.ambient, crate::palette::soft(c)),
            None => self.view.light.ambient,
        };
        sprite.draw(&mut self.frame, at, tint);
    }

    /// The daylight's tint, made see-through.
    fn faded(&self, alpha: u8) -> Rgba {
        let [r, g, b, _] = self.view.light.ambient;
        [r, g, b, alpha]
    }

    fn actor(&mut self, at: (i32, i32), actor: Actor) {
        let steps = arm_steps(self.rotation);
        let facing = |heading: Tile| steps.iter().position(|&s| s == heading).unwrap_or(0);
        let trade = |trade| match trade {
            Trade::Builders => 0,
            Trade::Power => 1,
            Trade::Data => 2,
            Trade::Delivery => 3,
            Trade::Technician => 4,
        };
        let crew = &self.sprites.crew;
        let sprite = match actor.look {
            Look::Truck(t, heading) => crew.trucks[trade(t)][facing(heading)],
            Look::Worker(t, pose) => crew.workers[trade(t)][pose],
            Look::Excavator(heading, digging) => {
                crew.excavators[facing(heading)][usize::from(digging)]
            }
            Look::Cone => crew.cone,
            Look::Stake => crew.stake,
            Look::Spoil => crew.spoil,
            Look::Pallet => crew.pallet,
            Look::Parcels => crew.parcels,
            Look::Dust(frame) => crew.dust[frame],
        };
        self.lit(sprite, at);
    }

    /// Draws an open trench on a tile, joined toward the ways it leads.
    fn trench(&mut self, at: (i32, i32), tile: Tile) {
        let Some(ways) = self.view.life.trench.get(&tile) else {
            return;
        };
        let joined = arm_steps(self.rotation).map(|step| ways.contains(&step));
        let look = &self.sprites.crew.dug;
        self.lit(look.hub, at);
        for (arm, _) in joined.iter().enumerate().filter(|(_, j)| **j) {
            self.lit(look.arms[arm], at);
        }
    }

    /// Draws the trays of one tile that are mounted above or below.
    fn trays(&mut self, at: (i32, i32), tile: Tile, overhead: bool) {
        use opendc_data::defs::TrayMount;
        let mount = if overhead {
            TrayMount::Overhead
        } else {
            TrayMount::Underfloor
        };
        // Ducts hang above the rest, so they come last.
        for carries in [
            TrayCarries::Power,
            TrayCarries::Pipe,
            TrayCarries::Data,
            TrayCarries::ColdDuct,
            TrayCarries::HotDuct,
        ] {
            let slot = TraySlot {
                tile,
                mount,
                carries,
            };
            let Some(tray) = self.campus.tray(slot) else {
                continue;
            };
            let finished = tray.todo == 0;
            let joined = arm_steps(self.rotation).map(|(dx, dy)| {
                self.campus
                    .tray(TraySlot {
                        tile: (tile.0 + dx, tile.1 + dy),
                        ..slot
                    })
                    .is_some()
            });
            let mut tint = if finished {
                self.view.light.ambient
            } else {
                self.faded(GHOST_ALPHA)
            };
            if let Some(c) = self.view.style.tray_color(slot) {
                tint = modulate(tint, crate::palette::soft(c));
            }
            self.tray_look(at, &tray.kind, joined, tint);
        }
    }

    fn tray_look(&mut self, at: (i32, i32), kind: &Id, joined: [bool; 4], tint: Rgba) {
        let look = self.sprites.tray(kind);
        self.layout(at, look, joined, tint);
    }

    /// A rack and what can be seen of the equipment in it.
    fn rack(&mut self, at: (i32, i32), rack: &fixtures::Rack) {
        let steps = arm_steps(self.rotation);
        let facing = steps
            .iter()
            .position(|&s| s == rack.facing.step())
            .unwrap_or(0);
        let tint = |painter: &Self, installed| {
            if installed {
                painter.view.light.ambient
            } else {
                painter.faded(PENDING_ALPHA)
            }
        };
        let shade = tint(self, rack.installed);
        let sprites = self.sprites;
        let frame_shade = match rack.color {
            Some(c) => modulate(shade, crate::palette::soft(c)),
            None => shade,
        };
        sprites
            .rack(&rack.part, facing)
            .draw(&mut self.frame, at, frame_shade);
        // The front shows when it points down the screen; otherwise the back
        // does.
        let front = facing < 2;
        let right = facing.is_multiple_of(2);
        let columns = pixels::face(if right { Side::Right } else { Side::Left });
        for device in &rack.devices {
            let name = if front { &device.front } else { &device.rear };
            let up = i32::from(device.unit) - 1;
            let shade = tint(self, device.installed);
            sprites
                .unit(name, right)
                .draw(&mut self.frame, (at.0, at.1 - up), shade);
            // A dark seam where a new bay of units starts, so a full rack
            // reads as a few separate servers and not as tall stripes.
            let height = device_height(if front { &device.front } else { &device.rear });
            for k in 0..height {
                let at_unit = up + k;
                if at_unit > 0 && at_unit % BAY_UNITS == 0 && device.installed {
                    for column in
                        0..pixels::inner_width(if right { Side::Right } else { Side::Left })
                    {
                        let (x, y) = pixels::unit_pixel(&columns, column, at_unit);
                        sprites.led.draw(
                            &mut self.frame,
                            (at.0 + x, at.1 + y),
                            [150, 160, 178, 200],
                        );
                    }
                }
            }
            if let Some(light) = device.light.filter(|_| front) {
                let (x, y) = pixels::unit_pixel(&columns, 1, up);
                let color = match light {
                    fixtures::Light::Good => [90, 255, 110, 255],
                    fixtures::Light::Bad => [255, 80, 50, 255],
                    fixtures::Light::Waiting => [255, 190, 50, 255],
                };
                // Lights shine whatever the time of day.
                sprites
                    .led
                    .draw(&mut self.frame, (at.0 + x, at.1 + y), color);
            }
        }
    }

    /// A fan or unit that stands. What is on a roof is faint while the
    /// inside of the rooms can be seen.
    fn cooler(&mut self, at: (i32, i32), cooler: &fixtures::Cooler, roof: bool) {
        let steps = arm_steps(self.rotation);
        let facing = steps
            .iter()
            .position(|&s| s == cooler.facing.step())
            .unwrap_or(0);
        let tint = if !cooler.installed {
            self.faded(PENDING_ALPHA)
        } else if roof && self.view.walls != WallMode::Full {
            self.faded(ROOF_ALPHA)
        } else {
            self.view.light.ambient
        };
        let sprites = self.sprites;
        sprites
            .cooler(cooler.role, roof, facing)
            .draw(&mut self.frame, at, tint);
    }

    /// The cables lying in the trays of one tile that are mounted above or
    /// below.
    fn bundles(&mut self, at: (i32, i32), tile: Tile, overhead: bool) {
        let steps = arm_steps(self.rotation);
        let life = self.view.life;
        for carries in [TrayCarries::Power, TrayCarries::Pipe, TrayCarries::Data] {
            let Some(bundle) = life.fixtures.bundles.get(&(tile, overhead, carries)) else {
                continue;
            };
            let joined = steps.map(|step| bundle.joined.contains(&step));
            let look = self.sprites.bundle(carries, overhead);
            for (layer, &color) in bundle.layers.iter().enumerate() {
                let tint = modulate(color, self.view.light.ambient);
                let at = (at.0, at.1 - layer as i32);
                self.layout(at, look, joined, tint);
            }
        }
    }

    /// Far arms, the middle, then near arms.
    fn layout(&mut self, at: (i32, i32), look: TrayLook, joined: [bool; 4], tint: Rgba) {
        for arm in [2, 3] {
            if joined[arm] {
                look.arms[arm].draw(&mut self.frame, at, tint);
            }
        }
        look.hub.draw(&mut self.frame, at, tint);
        for arm in [0, 1] {
            if joined[arm] {
                look.arms[arm].draw(&mut self.frame, at, tint);
            }
        }
    }

    /// Draws whatever a tool would put on a tile, on the floor or above it.
    fn ghosts_on(&mut self, at: (i32, i32), tile: Tile, overhead: bool) {
        let steps = arm_steps(self.rotation);
        let (sprites, turned) = (self.sprites, self.rotation.quarter_turns() % 2 == 1);
        let ghosts = self.view.ghosts;
        for ghost in ghosts.iter().filter(|g| g.shape.tile() == Some(tile)) {
            let tint = ghost.tint();
            match &ghost.shape {
                Shape::Tray {
                    kind,
                    overhead: high,
                    joined,
                    ..
                } if *high == overhead => {
                    // The arms as they are seen from here.
                    let seen = steps.map(|step| {
                        let world = [(1, 0), (0, 1), (-1, 0), (0, -1)];
                        world
                            .iter()
                            .position(|&w| w == step)
                            .is_some_and(|i| joined[i])
                    });
                    self.tray_look(at, kind, seen, tint);
                }
                Shape::Shelving { kind, along_x, .. } if !overhead => {
                    sprites
                        .shelving(kind, *along_x == turned)
                        .draw(&mut self.frame, at, tint);
                }
                Shape::Unit { facing, role, .. } if !overhead => {
                    let facing = steps.iter().position(|&s| s == facing.step()).unwrap_or(0);
                    sprites.plant(*role, facing).draw(&mut self.frame, at, tint);
                }
                Shape::Cooler {
                    facing, role, roof, ..
                } if *roof == overhead => {
                    let facing = steps.iter().position(|&s| s == facing.step()).unwrap_or(0);
                    sprites
                        .cooler(*role, *roof, facing)
                        .draw(&mut self.frame, at, tint);
                }
                Shape::Rack { facing, part, .. } if !overhead => {
                    let facing = steps.iter().position(|&s| s == facing.step()).unwrap_or(0);
                    sprites.rack(part, facing).draw(&mut self.frame, at, tint);
                }
                _ => {}
            }
        }
    }

    /// Draws whatever a tool would put on the edge seen here.
    fn ghosts_along(&mut self, at: (i32, i32), seen: Edge, map: MapSize, low: bool) {
        let (sprites, rotation) = (self.sprites, self.rotation);
        let ghosts = self.view.ghosts;
        for ghost in ghosts {
            if ghost.shape.edge().map(|e| view_edge(map, rotation, e)) != Some(seen) {
                continue;
            }
            let sprite = match &ghost.shape {
                Shape::Wall { kind, .. } => sprites.wall(kind, seen.axis, low),
                Shape::Panel { .. } => sprites.panel(seen.axis),
                Shape::Hung { role, .. } => sprites.hung(*role, seen.axis),
                Shape::Hookup { service, .. } => sprites.entry(*service, seen.axis),
                _ => continue,
            };
            sprite.draw(&mut self.frame, at, ghost.tint());
        }
    }

    fn mark_tile(&mut self, at: (i32, i32), tile: Tile) {
        for mark in self.view.marks {
            match *mark {
                Mark::Tile(marked, color) if marked == tile => {
                    self.sprites.highlight.draw(&mut self.frame, at, color);
                }
                Mark::Fill(marked, color) if marked == tile => {
                    self.sprites.tile_fill.draw(&mut self.frame, at, color);
                }
                Mark::Trench(marked) if marked == tile => {
                    self.sprites.trench.draw(&mut self.frame, at, WHITE);
                }
                _ => {}
            }
        }
    }
}

/// Builds the draw list for the visible part of the campus.
pub fn build_frame(
    sprites: &Sprites,
    campus: &Campus,
    camera: &Camera,
    viewport: (u32, u32),
    view: View<'_>,
) -> Frame {
    let background = modulate(art::BACKGROUND, view.light.ambient);
    let rotation = camera.rotation;
    let mut painter = Painter {
        sprites,
        campus,
        view,
        rotation,
        frame: Frame::new(background, camera.zoom),
    };
    let map = map_size(campus);
    let (ox, oy) = camera.offset(map, viewport);
    let view_w = viewport.0.div_ceil(camera.zoom) as i32;
    let view_h = viewport.1.div_ceil(camera.zoom) as i32;
    let size = map.rotated(rotation);

    // Screen position of a view-space tile's top corner.
    let place = |(u, v): Tile| {
        let (sx, sy) = project((u as f32, v as f32));
        (sx as i32 + ox, sy as i32 + oy)
    };
    let visible = |(x, y): (i32, i32)| {
        let reach = TILE_W / 2 + REACH_SIDE;
        x + reach > 0 && x - reach < view_w && y + TILE_H + REACH_UP > 0 && y - REACH_UP < view_h
    };

    // Everything indexed by view-space position, for painter's order.
    let tiles = (0..map.height).flat_map(|y| (0..map.width).map(move |x| (x, y)));
    let mut seen: Vec<(Tile, Tile)> = tiles
        .map(|tile| (map.rotate_tile(rotation, tile), tile))
        .collect();
    seen.sort_unstable();
    let tile_at = |spot: Tile| {
        let index = seen.binary_search_by_key(&spot, |&(r, _)| r).ok()?;
        Some(seen[index].1)
    };
    let indoors = |spot: Tile| tile_at(spot).is_some_and(|t| campus.floor(t).is_some());

    // Walls, boundary lines and marked edges, by where they are seen.
    let mut walls: Vec<(Edge, Edge)> = campus
        .walls()
        .map(|(edge, _)| (view_edge(map, rotation, edge), edge))
        .collect();
    walls.sort_unstable();
    let mut marked: Vec<(Edge, Rgba, Edge)> = view
        .marks
        .iter()
        .filter_map(|mark| match *mark {
            Mark::Edge(edge, color) => Some((view_edge(map, rotation, edge), color, edge)),
            _ => None,
        })
        .collect();
    marked.sort_unstable();
    // Whoever is on site, by the tile they are drawn with, farthest first.
    let mut crowd: BTreeMap<Tile, Vec<Placing>> = BTreeMap::new();
    for &actor in &view.life.actors {
        let (u, v) = map.rotate(rotation, actor.at);
        // A truck covers more than its tile, so it goes with its nearest part.
        let (mut near_u, mut near_v) = (u, v);
        if let Look::Truck(_, heading) = actor.look {
            let (hu, hv) = map.rotate(
                rotation,
                (actor.at.0 + heading.0 as f32, actor.at.1 + heading.1 as f32),
            );
            near_u += (hu - u).abs() * 0.6;
            near_v += (hv - v).abs() * 0.6;
        }
        let spot = (
            (near_u.floor() as i32).clamp(0, size.width - 1),
            (near_v.floor() as i32).clamp(0, size.height - 1),
        );
        let (sx, sy) = project((u - 0.5, v - 0.5));
        let at = (sx.round() as i32 + ox, sy.round() as i32 + oy);
        crowd.entry(spot).or_default().push(Placing {
            depth: u + v,
            at,
            actor,
        });
    }
    for group in crowd.values_mut() {
        group.sort_by(|a, b| a.depth.total_cmp(&b.depth));
    }

    // Far tiles first. There is one extra row and column for the walls along
    // the near edges of the map.
    let mut order: Vec<Tile> = (0..=size.height)
        .flat_map(|v| (0..=size.width).map(move |u| (u, v)))
        .collect();
    order.sort_by_key(|&(u, v)| (u + v, u));

    // The ground and what lies flat on it are under everything else.
    for &spot in &order {
        let at = place(spot);
        if let Some(tile) = tile_at(spot)
            && visible(at)
        {
            let ground = if campus.is_pull_over(tile) {
                sprites.pull_over
            } else if campus.is_road(tile) {
                sprites.asphalt
            } else {
                sprites.grass[grass_variant(tile)]
            };
            match campus.floor(tile) {
                Some(floor) if floor.todo == 0 => {
                    let style = view.style;
                    let color = style.tile_color(tile).or(style.palettes.floors);
                    painter.lit_in(sprites.floor(&floor.kind), at, color);
                }
                Some(floor) => {
                    let old = floor.replaces.as_ref().map(|old| sprites.floor(old));
                    painter.lit(old.unwrap_or(ground), at);
                    let tint = painter.faded(GHOST_ALPHA);
                    sprites
                        .floor(&floor.kind)
                        .draw(&mut painter.frame, at, tint);
                }
                None => painter.lit(ground, at),
            }
            if !campus.is_road(tile) {
                painter.trench(at, tile);
            }
            for ghost in view.ghosts {
                if let Shape::Floor { tile: there, kind } = &ghost.shape
                    && *there == tile
                {
                    sprites
                        .floor(kind)
                        .draw(&mut painter.frame, at, ghost.tint());
                }
            }
        }
    }
    for &spot in &order {
        let at = place(spot);
        if !visible(at) {
            continue;
        }
        // The line around the company's land, on this tile's far edges.
        for axis in [Axis::X, Axis::Y] {
            let sides = Edge::new(spot.0, spot.1, axis).tiles();
            let owned = sides.map(|s| tile_at(s).is_some_and(|t| campus.owns(t)));
            if owned[0] != owned[1] {
                painter.lit(sprites.boundary(axis), at);
            }
            let lane = sides.map(|s| tile_at(s).is_some_and(|t| campus.is_pull_over(t)));
            let road = sides
                .map(|s| tile_at(s).is_some_and(|t| campus.is_road(t) && !campus.is_pull_over(t)));
            if (lane[0] && road[1]) || (lane[1] && road[0]) {
                painter.lit(sprites.lane_line(axis), at);
            }
        }
    }
    if view.light.lamps > 0 {
        for &spot in &order {
            let at = place(spot);
            if tile_at(spot).is_some_and(|t| is_lamp(campus, t)) && visible(at) {
                sprites
                    .lamp_glow
                    .draw(&mut painter.frame, at, [255, 255, 255, view.light.lamps]);
            }
        }
    }

    for &spot in &order {
        let at = place(spot);
        if !visible(at) {
            continue;
        }
        // The walls along this tile's two far edges.
        for axis in [Axis::X, Axis::Y] {
            let seen_edge = Edge::new(spot.0, spot.1, axis);
            let low = cut_down(view.walls, indoors(seen_edge.tiles()[0]));
            if let Ok(index) = walls.binary_search_by_key(&seen_edge, |&(s, _)| s) {
                let edge = walls[index].1;
                if view.walls != WallMode::Hidden
                    && let Some(wall) = campus.wall(edge)
                {
                    if wall.todo == 0 {
                        let color = view.style.palettes.walls;
                        painter.lit_in(sprites.wall(&wall.kind, axis, low), at, color);
                    } else {
                        if view.life.rising == Some(edge) {
                            painter.lit(sprites.wall(&wall.kind, axis, true), at);
                        } else if let Some(old) = &wall.replaces {
                            painter.lit(sprites.wall(old, axis, low), at);
                        }
                        let tint = painter.faded(GHOST_ALPHA);
                        sprites
                            .wall(&wall.kind, axis, low)
                            .draw(&mut painter.frame, at, tint);
                    }
                }
                // The panel hangs on the wall, and shows with or without it.
                if let Some(&installed) = view.life.fixtures.panels.get(&edge) {
                    let tint = if installed {
                        view.light.ambient
                    } else {
                        painter.faded(PENDING_ALPHA)
                    };
                    sprites.panel(axis).draw(&mut painter.frame, at, tint);
                }
                if let Some(cooler) = view.life.fixtures.hung.get(&edge) {
                    let tint = if cooler.installed {
                        view.light.ambient
                    } else {
                        painter.faded(PENDING_ALPHA)
                    };
                    sprites
                        .hung(cooler.role, axis)
                        .draw(&mut painter.frame, at, tint);
                }
                // Connections show even when walls are hidden.
                if let Some((number, hookup)) = campus.hookup_at(edge) {
                    let mut tint = view.light.ambient;
                    if hookup.active.is_none() && !view.life.fitted.contains(&number) {
                        tint[3] = PENDING_ALPHA;
                    }
                    sprites
                        .entry(hookup.service(), axis)
                        .draw(&mut painter.frame, at, tint);
                }
            }
            for &(edge, color, _) in marked.iter().filter(|m| m.0 == seen_edge) {
                debug_assert_eq!(edge, seen_edge);
                // A low shape shows where the wall would be, existing or not.
                if let Some(look) = sprites.preview_wall() {
                    sprites
                        .wall(look, axis, true)
                        .draw(&mut painter.frame, at, color);
                }
            }
            painter.ghosts_along(at, seen_edge, map, low);
        }
        let Some(tile) = tile_at(spot) else {
            continue;
        };
        let here = crowd.get(&spot).map_or(&[][..], Vec::as_slice);
        if view.trays {
            painter.trays(at, tile, false);
            painter.bundles(at, tile, false);
        }
        // Markers lie on the floor, so things in front cover them.
        if view.hover == Some(tile) {
            sprites.highlight.draw(&mut painter.frame, at, WHITE);
        }
        painter.mark_tile(at, tile);
        painter.ghosts_on(at, tile, false);
        if let Some(kind) = campus.tree(tile) {
            painter.lit(sprites.trees[usize::from(kind) % sprites.trees.len()], at);
        } else if is_lamp(campus, tile) {
            painter.lit(sprites.lamp_post, at);
            if view.light.lamps > 0 {
                sprites
                    .lamp_light
                    .draw(&mut painter.frame, at, [255, 255, 255, view.light.lamps]);
            }
        }
        if let Some(shelf) = view.life.fixtures.shelves.get(&tile) {
            let tint = if shelf.done {
                view.light.ambient
            } else {
                painter.faded(GHOST_ALPHA)
            };
            // Turning the view a quarter swaps the two ways it can run.
            let along_y = shelf.along_x == (rotation.quarter_turns() % 2 == 1);
            sprites
                .shelving(&shelf.kind, along_y)
                .draw(&mut painter.frame, at, tint);
        }
        if let Some(unit) = view.life.fixtures.units.get(&tile) {
            let tint = if unit.installed {
                view.light.ambient
            } else {
                painter.faded(PENDING_ALPHA)
            };
            let steps = arm_steps(rotation);
            let facing = steps
                .iter()
                .position(|&s| s == unit.facing.step())
                .unwrap_or(0);
            sprites
                .plant(unit.role, facing)
                .draw(&mut painter.frame, at, tint);
        }
        if let Some(cooler) = view.life.fixtures.coolers.get(&(tile, false)) {
            painter.cooler(at, cooler, false);
        }
        if let Some(rack) = view.life.fixtures.racks.get(&tile) {
            // Someone in front of a rack is drawn after it.
            painter.rack(at, rack);
        }
        for placing in here {
            painter.actor(placing.at, placing.actor);
        }
        if view.trays {
            painter.trays(at, tile, true);
            painter.bundles(at, tile, true);
        }
        if let Some(cooler) = view.life.fixtures.coolers.get(&(tile, true)) {
            painter.cooler(at, cooler, true);
        }
        painter.ghosts_on(at, tile, true);
    }
    // Which way a rack in hand faces must show even when it hides the floor
    // there, so it goes over everything.
    for ghost in view.ghosts {
        if let Shape::Rack { tile, facing, .. } = ghost.shape
            && !ghost.planned
        {
            let step = facing.step();
            let front = (tile.0 + step.0, tile.1 + step.1);
            let seen = arm_steps(rotation);
            let way = seen.iter().position(|&s| s == step).unwrap_or(0);
            let at = place(map.rotate_tile(rotation, front));
            let color = if ghost.allowed {
                [150, 255, 120, 255]
            } else {
                [255, 110, 90, 255]
            };
            painter.sprites.front_arrows[way].draw(&mut painter.frame, at, color);
        }
    }
    painter.frame
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_cutaway_mode_lowers_walls_that_are_in_the_way() {
        assert!(cut_down(WallMode::Cutaway, true));
        assert!(!cut_down(WallMode::Cutaway, false));
        assert!(!cut_down(WallMode::Full, true));
    }

    #[test]
    fn the_wall_key_cycles_through_every_mode() {
        let mode = WallMode::default();
        assert_eq!(mode.next().next().next(), mode);
        assert_ne!(mode.next(), mode.next().next());
    }

    #[test]
    fn tray_arms_point_the_same_way_as_the_rotated_map() {
        let map = MapSize {
            width: 9,
            height: 7,
        };
        let tile = (4, 3);
        for rotation in (0..4).map(Rotation::new) {
            let from = map.rotate_tile(rotation, tile);
            let seen = arm_steps(rotation).map(|(dx, dy)| {
                let to = map.rotate_tile(rotation, (tile.0 + dx, tile.1 + dy));
                (to.0 - from.0, to.1 - from.1)
            });
            assert_eq!(seen, [(1, 0), (0, 1), (-1, 0), (0, -1)], "{rotation:?}");
        }
    }
}
