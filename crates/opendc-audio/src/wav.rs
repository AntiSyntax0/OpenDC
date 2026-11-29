//! Writing tracks out as WAV files, to listen to without the game.

use std::io::{self, Write};

use crate::{Mixer, Track};

/// Samples a second of the files written.
pub const RATE: u32 = 44_100;

/// A whole built-in track at full volume, as a stereo 16-bit WAV.
pub fn write_track(into: &mut impl Write, track: usize) -> io::Result<()> {
    let samples = render(track);
    let bytes = samples.len() as u32 * 2;
    into.write_all(b"RIFF")?;
    into.write_all(&(36 + bytes).to_le_bytes())?;
    into.write_all(b"WAVEfmt ")?;
    for part in [16u32, 0x0002_0001, RATE, RATE * 4, 0x0010_0004] {
        into.write_all(&part.to_le_bytes())?;
    }
    into.write_all(b"data")?;
    into.write_all(&bytes.to_le_bytes())?;
    for sample in samples {
        let value = (sample.clamp(-1.0, 1.0) * 32_767.0) as i16;
        into.write_all(&value.to_le_bytes())?;
    }
    Ok(())
}

/// The samples of a built-in track, left and right in turn.
pub fn render(track: usize) -> Vec<f32> {
    let mut mixer = Mixer::new(RATE as f32, Track::built_in(), 1);
    mixer.set_volumes(100, 0);
    mixer.play(track);
    let mut out = Vec::new();
    let mut piece = vec![0.0; RATE as usize / 5];
    while mixer.now().track == Some(track) {
        mixer.fill(&mut piece, 2);
        out.extend_from_slice(&piece);
    }
    out
}
