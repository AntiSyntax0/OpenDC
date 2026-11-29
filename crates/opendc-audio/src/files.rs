//! Tracks from files: OGG Vorbis, of the player's own or of a mod. They are
//! read on a thread of their own, a little ahead of what is heard.

use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, sync_channel};

use lewton::inside_ogg::OggStreamReader;

/// Pieces read ahead of what is heard.
const AHEAD: usize = 24;

struct Piece {
    /// Samples a second.
    rate: u32,
    frames: Vec<[f32; 2]>,
}

pub(crate) struct Stream {
    from: Receiver<Piece>,
    piece: Option<Piece>,
    /// Where in the piece the next sample is, in frames of the file.
    at: f64,
    last: [f32; 2],
}

/// The next sample of a file being played, or why there is none.
pub(crate) enum Step {
    Sample([f32; 2]),
    /// The reading thread has not caught up.
    Waiting,
    Over,
}

fn read(path: &Path, into: &SyncSender<Piece>) -> Result<(), String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let mut reader = OggStreamReader::new(BufReader::new(file)).map_err(|e| e.to_string())?;
    let rate = reader.ident_hdr.audio_sample_rate;
    let channels = usize::from(reader.ident_hdr.audio_channels);
    if channels == 0 || rate < 8_000 {
        return Err("not a sound that can be played".into());
    }
    while let Some(packet) = reader.read_dec_packet_itl().map_err(|e| e.to_string())? {
        let frames: Vec<[f32; 2]> = packet
            .chunks_exact(channels)
            .map(|frame| {
                let side = |i: usize| f32::from(frame[i.min(channels - 1)]) / 32_768.0;
                [side(0), side(1)]
            })
            .collect();
        // Nobody listening means the track has been left.
        if !frames.is_empty() && into.send(Piece { rate, frames }).is_err() {
            break;
        }
    }
    Ok(())
}

impl Stream {
    pub fn open(path: &Path) -> Self {
        let (into, from) = sync_channel(AHEAD);
        let path = path.to_owned();
        let work = move || {
            if let Err(error) = read(&path, &into) {
                log::warn!("cannot play {}: {error}", path.display());
            }
        };
        // Where threads cannot be had, the track is simply over at once.
        if let Err(error) = std::thread::Builder::new()
            .name("music file".into())
            .spawn(work)
        {
            log::warn!("cannot read music: {error}");
        }
        Self {
            from,
            piece: None,
            at: 0.0,
            last: [0.0; 2],
        }
    }

    /// The next sample for a device that plays `rate` a second.
    pub fn next(&mut self, rate: f32) -> Step {
        loop {
            if let Some(piece) = &self.piece {
                let index = self.at as usize;
                if index < piece.frames.len() {
                    let part = self.at.fract() as f32;
                    let here = piece.frames[index];
                    let before = self.last;
                    // Between the sample before and this one.
                    let mix = |side: usize| before[side] + (here[side] - before[side]) * part;
                    let out = [mix(0), mix(1)];
                    self.at += f64::from(piece.rate) / f64::from(rate);
                    if self.at as usize > index {
                        self.last = here;
                    }
                    return Step::Sample(out);
                }
                self.at -= piece.frames.len() as f64;
                self.piece = None;
            }
            match self.from.try_recv() {
                Ok(piece) => self.piece = Some(piece),
                Err(TryRecvError::Empty) => return Step::Waiting,
                Err(TryRecvError::Disconnected) => return Step::Over,
            }
        }
    }
}
