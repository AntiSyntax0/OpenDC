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

#[test]
fn the_base_mod_loads_with_its_art() {
    let mods = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mods");
    let (sources, errors) = discover(&mods, Limits::default());
    assert!(errors.is_empty(), "{errors:?}");
    let outcome = load(sources, None).unwrap();
    assert!(outcome.report.disabled.is_empty());
    assert!(outcome.registry.sprite.len() > 50);
}
