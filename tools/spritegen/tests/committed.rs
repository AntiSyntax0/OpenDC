//! The committed art must match what the generator draws now. This also checks
//! that every platform draws the same pixels.

use std::path::Path;

use opendc_data::{Limits, Picture, discover, load};

#[test]
fn committed_art_is_up_to_date() {
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mods/base");
    let output = spritegen::generate();
    let data = std::fs::read_to_string(base.join("data/sprites.toml")).unwrap();
    assert_eq!(data, output.data, "run `cargo run -p spritegen`");
    for sheet in output.sheets {
        let path = base.join("sprites").join(format!("{}.png", sheet.name));
        let committed = Picture::decode(&std::fs::read(path).unwrap()).unwrap();
        assert!(
            committed.width() == sheet.image.width() && committed.rgba() == sheet.image.as_bytes(),
            "{} is stale; run `cargo run -p spritegen`",
            sheet.name
        );
    }
}

/// The pixels of every picture in a file: one in a PNG, one for each size in an
/// icon. How a PNG is packed differs between builds, so bytes are not compared.
fn pixels(bytes: &[u8]) -> Vec<Vec<u8>> {
    const START: &[u8] = b"\x89PNG\r\n\x1a\n";
    const END: &[u8] = b"IEND\xae\x42\x60\x82";
    let find = |bytes: &[u8], what: &[u8]| bytes.windows(what.len()).position(|w| w == what);
    let mut found = Vec::new();
    let mut rest = bytes;
    while let Some(start) = find(rest, START) {
        let length = find(&rest[start..], END).unwrap() + END.len();
        let picture = Picture::decode(&rest[start..start + length]).unwrap();
        found.push(picture.rgba().to_vec());
        rest = &rest[start + length..];
    }
    found
}

#[test]
fn committed_installer_art_is_up_to_date() {
    let art = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packaging/art");
    for picture in spritegen::installer::files() {
        let committed = std::fs::read(art.join(picture.name)).unwrap();
        let same = if picture.name.ends_with(".bmp") {
            committed == picture.bytes
        } else {
            let made = pixels(&picture.bytes);
            !made.is_empty() && pixels(&committed) == made
        };
        assert!(
            same,
            "{} is stale; run `cargo run --release -p spritegen`",
            picture.name
        );
    }
}

#[test]
fn the_base_mod_loads_with_its_art() {
    let mods = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mods");
    let (sources, errors) = discover(&mods, Limits::default());
    assert!(errors.is_empty(), "{errors:?}");
    let outcome = load(sources, None).unwrap();
    assert!(outcome.report.disabled.is_empty());
    assert!(outcome.registry.sprite.len() > 50);
}
