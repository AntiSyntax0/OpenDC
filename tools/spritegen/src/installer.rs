//! The pictures that installers need: the program's icon, the window of the
//! macOS disk image and the sides of the Windows setup. They are built from
//! the game's own drawings, so that installing looks like playing.

use std::collections::BTreeMap;

use opendc_render::iso::{Axis, project};
use opendc_render::rack::{self, Side};
use opendc_render::{Image, Rgba};

use crate::paint::{Drawing, rgb};
use crate::{crew, equipment, font, icons, props, site, terrain};

// The colors of the game's windows.
const FACE: Rgba = rgb(0xaca490);
const LIGHT: Rgba = rgb(0xdcd4bc);
const DARK: Rgba = rgb(0x645c4c);
const OUTLINE: Rgba = rgb(0x24201a);
const WELL: Rgba = rgb(0xc4bca4);
const TEXT: Rgba = rgb(0x14120e);
const TEXT_SOFT: Rgba = rgb(0x3c362a);
const WHITE: Rgba = rgb(0xffffff);
const SHADOW: Rgba = [0, 0, 0, 150];
const TITLE_BROWN: Rgba = rgb(0x9c5c30);
const ARROW: Rgba = rgb(0xfccc34);

/// One of the pictures, ready to be written.
pub struct File {
    pub name: &'static str,
    pub bytes: Vec<u8>,
}

/// A picture being put together.
struct Scene {
    image: Image,
}

impl Scene {
    fn new(width: u32, height: u32) -> Self {
        Self {
            image: Image::new(width, height),
        }
    }

    /// Puts a pixel over what is there, leaving out what falls outside.
    fn over(&mut self, x: i32, y: i32, color: Rgba) {
        let inside = (0..self.image.width() as i32).contains(&x)
            && (0..self.image.height() as i32).contains(&y);
        if !inside || color[3] == 0 {
            return;
        }
        let under = self.image.get(x as u32, y as u32);
        let alpha = u32::from(color[3]);
        let rest = u32::from(under[3]) * (255 - alpha) / 255;
        let total = alpha + rest;
        let mix =
            |i: usize| ((u32::from(color[i]) * alpha + u32::from(under[i]) * rest) / total) as u8;
        self.image
            .put(x as u32, y as u32, [mix(0), mix(1), mix(2), total as u8]);
    }

    fn fill(&mut self, x: i32, y: i32, w: i32, h: i32, color: Rgba) {
        for dy in 0..h {
            for dx in 0..w {
                self.over(x + dx, y + dy, color);
            }
        }
    }

    /// A panel that stands out, or with `sunk` one that is pressed in.
    fn bevel(&mut self, (x, y, w, h): (i32, i32, i32, i32), face: Rgba, sunk: bool) {
        let (top, bottom) = if sunk { (DARK, LIGHT) } else { (LIGHT, DARK) };
        self.fill(x, y, w, h, face);
        self.fill(x, y, w, 1, top);
        self.fill(x, y, 1, h, top);
        self.fill(x, y + h - 1, w, 1, bottom);
        self.fill(x + w - 1, y + 1, 1, h - 1, bottom);
    }

    /// A sprite with its anchor at a point.
    fn stamp(&mut self, drawing: &Drawing, (x, y): (i32, i32)) {
        let image = &drawing.image;
        for dy in 0..image.height() {
            for dx in 0..image.width() {
                self.over(
                    x - drawing.anchor[0] + dx as i32,
                    y - drawing.anchor[1] + dy as i32,
                    image.get(dx, dy),
                );
            }
        }
    }

    /// A sprite on a tile of a floor whose first tile has its top corner at
    /// `origin`.
    fn on_tile(&mut self, drawing: &Drawing, origin: (i32, i32), (u, v): (i32, i32)) {
        let (x, y) = project((u as f32, v as f32));
        self.stamp(drawing, (origin.0 + x as i32, origin.1 + y as i32));
    }

    /// Covers everything in grass.
    fn grass(&mut self) {
        let tiles: Vec<Drawing> = (0..3).map(terrain::grass).collect();
        let reach = (self.image.width() + self.image.height()) as i32 / 24;
        for u in -reach..reach {
            for v in -reach..reach {
                let which = (u * 7 + v * 13).rem_euclid(3) as usize;
                self.on_tile(&tiles[which], (0, 0), (u, v));
            }
        }
    }

    /// A rack of servers standing on the tile whose top corner is `at`.
    fn rack(&mut self, at: (i32, i32), units: i32) {
        use equipment::Unit;
        // Facing down and to the left.
        self.stamp(&equipment::cabinet(1, units, false), at);
        let kinds = [
            (Unit::ServerLff, 2),
            (Unit::ServerSff, 1),
            (Unit::ServerSff, 1),
            (Unit::ServerNvme, 1),
            (Unit::Blank, 1),
            (Unit::ServerGpu, 4),
            (Unit::ServerLff, 2),
            (Unit::Patch, 1),
            (Unit::Switch, 1),
        ];
        let mut up = 2;
        for &(kind, height) in kinds.iter().cycle() {
            if up + height > units - 1 {
                break;
            }
            if !kind.heights().contains(&height) {
                up += height;
                continue;
            }
            let unit = equipment::unit(kind, height, Side::Left);
            self.stamp(&unit, (at.0, at.1 - rack::PLINTH - up));
            // A light on every other server.
            up += height + 1;
        }
    }

    fn text_width(glyphs: &BTreeMap<String, Drawing>, text: &str) -> i32 {
        text.chars()
            .map(|c| glyphs[&font::name(c)].image.width() as i32 + 1)
            .sum::<i32>()
            - 1
    }

    fn text(
        &mut self,
        glyphs: &BTreeMap<String, Drawing>,
        (mut x, y): (i32, i32),
        text: &str,
        color: Rgba,
    ) {
        for c in text.chars() {
            let glyph = &glyphs[&font::name(c)].image;
            for dy in 0..glyph.height() {
                for dx in 0..glyph.width() {
                    if glyph.get(dx, dy)[3] != 0 {
                        self.over(x + dx as i32, y + dy as i32, color);
                    }
                }
            }
            x += glyph.width() as i32 + 1;
        }
    }

    fn centered(
        &mut self,
        glyphs: &BTreeMap<String, Drawing>,
        (x, y): (i32, i32),
        text: &str,
        color: Rgba,
    ) {
        let left = x - Self::text_width(glyphs, text) / 2;
        self.text(glyphs, (left, y), text, color);
    }

    /// A window as the game draws them, with a title bar and a close box.
    fn window(
        &mut self,
        glyphs: &BTreeMap<String, Drawing>,
        (x, y, w, h): (i32, i32, i32, i32),
        title: &str,
    ) {
        self.fill(x + 3, y + 3, w, h, [0, 0, 0, 80]);
        self.fill(x - 1, y - 1, w + 2, h + 2, OUTLINE);
        self.bevel((x, y, w, h), FACE, false);
        self.bevel((x + 1, y + 1, 11, 11), FACE, false);
        self.text(glyphs, (x + 4, y + 1), "x", TEXT);
        self.bevel((x + 13, y + 1, w - 14, 11), TITLE_BROWN, false);
        let middle = x + 13 + (w - 14) / 2;
        self.centered(glyphs, (middle + 1, y + 3), title, SHADOW);
        self.centered(glyphs, (middle, y + 2), title, WHITE);
    }

    /// A chunky arrow pointing right, with an outline.
    fn arrow(&mut self, (x, y): (i32, i32)) {
        let inside = |dx: i32, dy: i32| {
            let shaft = (0..24).contains(&dx) && (-6..=6).contains(&dy);
            let head = (24..40).contains(&dx) && dy.abs() < 40 - dx;
            shaft || head
        };
        for dy in -18..=18 {
            for dx in -2..42 {
                if inside(dx, dy) {
                    let color = if !inside(dx, dy - 1) {
                        rgb(0xfce880)
                    } else if !inside(dx, dy + 2) {
                        rgb(0xc89418)
                    } else {
                        ARROW
                    };
                    self.over(x + dx, y + dy, color);
                } else if (-1..=1).any(|a| (-1..=1).any(|b| inside(dx + a, dy + b))) {
                    self.over(x + dx, y + dy, OUTLINE);
                }
            }
        }
    }
}

fn named(drawings: Vec<(String, Drawing)>) -> BTreeMap<String, Drawing> {
    drawings.into_iter().collect()
}

/// The icon, 64 art pixels square: a rack on a patch of ground.
fn icon() -> Image {
    let mut scene = Scene::new(64, 64);
    // A slab of ground with a front edge.
    for depth in (1..=5).rev() {
        let mut slab = terrain::floor();
        for y in 0..slab.image.height() {
            for x in 0..slab.image.width() {
                let pixel = slab.image.get(x, y);
                if pixel[3] != 0 {
                    let soil = if x < 32 { 0x7c5430 } else { 0x5c3c20 };
                    slab.image.put(x, y, rgb(soil));
                }
            }
        }
        scene.stamp(&slab, (32, 27 + depth));
    }
    scene.stamp(&terrain::grass(0), (32, 27));
    scene.rack((32, 27), 24);
    scene.image
}

fn enlarge(image: &Image, times: u32) -> Image {
    let mut large = Image::new(image.width() * times, image.height() * times);
    for y in 0..large.height() {
        for x in 0..large.width() {
            large.put(x, y, image.get(x / times, y / times));
        }
    }
    large
}

/// The source pixels that a target pixel covers, and how much of each, on a
/// grid `to` times as fine as the source.
fn covered(at: u32, from: u32, to: u32) -> impl Iterator<Item = (u32, u64)> {
    let (start, end) = (at * from, (at + 1) * from);
    (start / to..=(end - 1) / to).map(move |s| {
        let part = ((s + 1) * to).min(end) - (s * to).max(start);
        (s, u64::from(part))
    })
}

/// A square picture at another size. Pixels stay whole where the size allows,
/// and are averaged where it does not.
fn resize(image: &Image, side: u32) -> Image {
    let from = image.width();
    let mut small = Image::new(side, side);
    for y in 0..side {
        for x in 0..side {
            // Each target pixel covers `from` by `from` parts of a grid that
            // is `side` times as fine as the source.
            let mut sum = [0u64; 3];
            let mut alpha = 0u64;
            for (sy, tall) in covered(y, from, side) {
                for (sx, wide) in covered(x, from, side) {
                    let pixel = image.get(sx, sy);
                    let a = u64::from(pixel[3]) * wide * tall;
                    for (total, &channel) in sum.iter_mut().zip(&pixel) {
                        *total += u64::from(channel) * a;
                    }
                    alpha += a;
                }
            }
            if alpha > 0 {
                let color = |i: usize| (sum[i] / alpha) as u8;
                let cover = (alpha / (u64::from(from) * u64::from(from))) as u8;
                small.put(x, y, [color(0), color(1), color(2), cover]);
            }
        }
    }
    small
}

/// The window that the macOS disk image opens, 320 by 224 art pixels. Each is
/// two points. The Finder puts the app's icon and the Applications folder on
/// the two light squares: see `packaging/macos/dmg.py`.
fn disk_image() -> Image {
    let glyphs = named(font::drawings());
    let mut scene = Scene::new(320, 224);
    scene.grass();

    // A road along the bottom corner, with a delivery on it.
    let road = terrain::asphalt();
    for u in -2..14 {
        for v in [0, 1] {
            scene.on_tile(&road, (-24, 150), (u, v));
        }
        scene.on_tile(&site::lane_line(Axis::X), (-24, 150), (u, 1));
    }
    scene.on_tile(&crew::truck(crew::TRADES[3].0, 0), (-24, 150), (2, 0));
    scene.stamp(&crew::pallet(), (150, 188));
    scene.stamp(&crew::worker(crew::TRADES[4].0, 0), (178, 200));
    scene.stamp(&crew::cone(), (196, 206));
    scene.stamp(&props::broadleaf(), (284, 178));
    scene.stamp(&props::conifer(), (254, 184));
    scene.stamp(&props::conifer(), (304, 190));

    // The toolbar, in the order the game has it.
    scene.bevel((0, 0, 320, 18), FACE, false);
    scene.fill(0, 18, 320, 1, OUTLINE);
    let pictures = named(icons::drawings());
    let groups = [
        &["pause", "speed_1", "speed_2", "speed_3"][..],
        &[
            "build",
            "utilities",
            "servers",
            "racks",
            "inventory",
            "business",
            "monitor",
            "catalog",
            "mods",
            "settings",
            "saves",
            "help",
        ],
    ];
    let mut x = 3;
    for group in groups {
        for name in group {
            scene.bevel((x, 1, 17, 16), FACE, *name == "speed_1");
            scene.stamp(&pictures[&format!("icon_{name}")], (x + 2, 3));
            x += 18;
        }
        x += 9;
    }

    scene.window(&glyphs, (12, 25, 296, 145), "Install OpenDC");
    scene.centered(&glyphs, (160, 43), "Drag OpenDC onto Applications", TEXT);
    for left in [43, 193] {
        scene.bevel((left, 57, 84, 82), WELL, true);
    }
    scene.arrow((140, 98));
    let notes = [
        "First time only: open OpenDC, then choose Open Anyway",
        "in System Settings, under Privacy & Security.",
    ];
    for (i, line) in notes.iter().enumerate() {
        scene.centered(&glyphs, (160, 145 + 11 * i as i32), line, TEXT_SOFT);
    }
    scene.image
}

/// The tall picture beside the first and last pages of the Windows setup, 82 by
/// 157 art pixels.
fn wizard_side() -> Image {
    let glyphs = named(font::drawings());
    let mut scene = Scene::new(82, 157);
    scene.grass();
    scene.stamp(&props::conifer(), (14, 64));
    scene.stamp(&props::broadleaf(), (68, 56));
    scene.rack((41, 78), 36);
    scene.stamp(&crew::truck(crew::TRADES[0].0, 0), (30, 130));
    scene.window(&glyphs, (4, 6, 74, 15), "OpenDC");
    scene.image
}

fn wizard_small() -> Image {
    let mut flat = Scene::new(64, 64);
    flat.fill(0, 0, 64, 64, WHITE);
    let icon = icon();
    for y in 0..64 {
        for x in 0..64 {
            flat.over(x, y, icon.get(x as u32, y as u32));
        }
    }
    flat.image
}

pub fn png(image: &Image) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, image.width(), image.height());
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let written = encoder
        .write_header()
        .and_then(|mut w| w.write_image_data(image.as_bytes()));
    assert!(written.is_ok(), "writing to memory cannot fail");
    bytes
}

/// A 24-bit bitmap, which every version of the Windows setup reads.
fn bmp(image: &Image) -> Vec<u8> {
    let (width, height) = (image.width(), image.height());
    let row = (width * 3).div_ceil(4) * 4;
    let size = 54 + row * height;
    let mut bytes = Vec::with_capacity(size as usize);
    bytes.extend(b"BM");
    for value in [size, 0, 54, 40, width, height] {
        bytes.extend(value.to_le_bytes());
    }
    bytes.extend(1u16.to_le_bytes());
    bytes.extend(24u16.to_le_bytes());
    for value in [0, row * height, 2835, 2835, 0, 0] {
        bytes.extend(u32::to_le_bytes(value));
    }
    // Rows go from the bottom up.
    for y in (0..height).rev() {
        let start = bytes.len();
        for x in 0..width {
            let [r, g, b, _] = image.get(x, y);
            bytes.extend([b, g, r]);
        }
        bytes.resize(start + row as usize, 0);
    }
    bytes
}

/// A Windows icon holding a PNG for each size.
fn ico(icon: &Image) -> Vec<u8> {
    let sizes = [16, 24, 32, 48, 64, 128, 256];
    let pictures: Vec<Vec<u8>> = sizes.iter().map(|&s| png(&resize(icon, s))).collect();
    let mut bytes = Vec::new();
    for value in [0u16, 1, sizes.len() as u16] {
        bytes.extend(value.to_le_bytes());
    }
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (&side, picture) in sizes.iter().zip(&pictures) {
        // 256 is written as nought.
        let side = (side % 256) as u8;
        bytes.extend([side, side, 0, 0]);
        bytes.extend(1u16.to_le_bytes());
        bytes.extend(32u16.to_le_bytes());
        bytes.extend((picture.len() as u32).to_le_bytes());
        bytes.extend(offset.to_le_bytes());
        offset += picture.len() as u32;
    }
    bytes.extend(pictures.concat());
    bytes
}

/// A macOS icon holding a PNG for each size and density.
fn icns(icon: &Image) -> Vec<u8> {
    let entries: [(&[u8; 4], u32); 10] = [
        (b"icp4", 16),
        (b"icp5", 32),
        (b"ic07", 128),
        (b"ic08", 256),
        (b"ic09", 512),
        (b"ic10", 1024),
        (b"ic11", 32),
        (b"ic12", 64),
        (b"ic13", 256),
        (b"ic14", 512),
    ];
    let mut body = Vec::new();
    for (kind, side) in entries {
        let picture = png(&resize(icon, side));
        body.extend(kind);
        body.extend((picture.len() as u32 + 8).to_be_bytes());
        body.extend(picture);
    }
    let mut bytes = b"icns".to_vec();
    bytes.extend((body.len() as u32 + 8).to_be_bytes());
    bytes.extend(body);
    bytes
}

/// Every picture, by its name under `packaging/art`.
pub fn files() -> Vec<File> {
    let icon = icon();
    let side = wizard_side();
    let small = wizard_small();
    let dmg = disk_image();
    let file = |name, bytes| File { name, bytes };
    vec![
        file("opendc.ico", ico(&icon)),
        file("opendc.icns", icns(&icon)),
        file("icon-64.png", png(&icon)),
        file("icon-256.png", png(&resize(&icon, 256))),
        file("icon-512.png", png(&resize(&icon, 512))),
        file("dmg-background.png", png(&enlarge(&dmg, 2))),
        file("dmg-background@2x.png", png(&enlarge(&dmg, 4))),
        file("wizard.bmp", bmp(&enlarge(&side, 2))),
        file("wizard@2x.bmp", bmp(&enlarge(&side, 4))),
        file("wizard-small.bmp", bmp(&resize(&small, 55))),
        file("wizard-small@2x.bmp", bmp(&resize(&small, 110))),
    ]
}
