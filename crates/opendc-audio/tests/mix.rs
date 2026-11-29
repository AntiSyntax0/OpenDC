//! Every built-in track, played through: it stays within bounds, and none is
//! much louder or quieter than the rest.

use opendc_audio::{SONGS, wav};

struct Level {
    peak: f32,
    average: f32,
}

fn level(samples: &[f32]) -> Level {
    assert!(samples.iter().all(|s| s.is_finite()));
    let peak = samples.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    let squares: f64 = samples.iter().map(|&s| f64::from(s) * f64::from(s)).sum();
    Level {
        peak,
        average: (squares / samples.len() as f64).sqrt() as f32,
    }
}

#[test]
fn every_track_is_sound_and_about_as_loud_as_the_rest() {
    // A long job, so the tracks are shared among the processor's cores.
    let levels: Vec<Level> = std::thread::scope(|scope| {
        let playing: Vec<_> = (0..SONGS.len())
            .map(|i| scope.spawn(move || level(&wav::render(i))))
            .collect();
        playing
            .into_iter()
            .map(|p| p.join().expect("the track plays"))
            .collect()
    });
    let mut wrong = Vec::new();
    for (song, found) in SONGS.iter().zip(levels) {
        println!(
            "{:28} peak {:.2} average {:.3}",
            song.title, found.peak, found.average
        );
        if !(0.2..=0.98).contains(&found.peak) || !(0.05..=0.22).contains(&found.average) {
            wrong.push((song.title, found.peak, found.average));
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}
