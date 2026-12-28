//! Keeps a bounded stream ring (the engine's music ring) filled from the game
//! thread.

use crate::{Synth, SAMPLE_RATE};

/// Default queue depth: 50 ms, three 60 fps frames.
pub const DEFAULT_TARGET_FRAMES: u32 = SAMPLE_RATE / 20;

const CHUNK: usize = 256;

/// The stream ring. For the engine:
///
/// ```ignore
/// impl f1_audio::Sink for Ring<'_> {
///     fn write(&mut self, pcm: &[f32]) -> usize { self.0.write_music(pcm) }
///     fn played_frames(&self) -> u64 { self.0.playback().map_or(0, |p| p.next_sample) }
/// }
/// ```
pub trait Sink {
    /// Takes interleaved stereo and returns the number of frames accepted.
    fn write(&mut self, pcm: &[f32]) -> usize;
    /// Stream position the consumer has reached, in frames.
    fn played_frames(&self) -> u64;
}

/// Call [`Producer::pump`] once per game frame, after updating the synth.
///
/// Sound lags the parameters by the target depth (50 ms by default), plus the
/// device buffer and the compressor's 6 ms look-ahead. A game frame longer than
/// the target depth minus one device block causes a gap; the producer then
/// skips the stream forward so later audio stays on time.
pub struct Producer {
    target: u64,
    written: u64,
    chunk: [f32; CHUNK * 2],
    /// Frames of `chunk` the sink has not taken yet: `head..CHUNK`.
    head: usize,
}

impl Default for Producer {
    fn default() -> Self {
        Self::new(DEFAULT_TARGET_FRAMES)
    }
}

impl Producer {
    pub fn new(target_frames: u32) -> Self {
        Self {
            target: u64::from(target_frames),
            written: 0,
            chunk: [0.0; CHUNK * 2],
            head: CHUNK,
        }
    }

    /// Call after the stream is reset to position zero.
    pub fn reset(&mut self) {
        self.written = 0;
        self.head = CHUNK;
    }

    pub fn pump(&mut self, synth: &mut Synth, sink: &mut impl Sink) {
        let played = sink.played_frames();
        // Frames for positions already passed are discarded by the consumer,
        // so send silence for the gap instead of synthesising it.
        while self.written < played {
            const SILENCE: [f32; CHUNK * 2] = [0.0; CHUNK * 2];
            let gap = (played - self.written).min(CHUNK as u64) as usize;
            let taken = sink.write(&SILENCE[..gap * 2]);
            self.written += taken as u64;
            self.head = CHUNK;
            if taken < gap {
                return;
            }
        }
        while self.written < played + self.target {
            if self.head == CHUNK {
                synth.render(&mut self.chunk);
                self.head = 0;
            }
            let taken = sink.write(&self.chunk[self.head * 2..]);
            self.head += taken;
            self.written += taken as u64;
            if self.head < CHUNK {
                return;
            }
        }
    }
}
