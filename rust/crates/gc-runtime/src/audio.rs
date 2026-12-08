//! Audio output path: AI DMA buffers (interleaved stereo s16, big-endian, as the game's DAC
//! mixer writes them) are copied here in real time and drained by the host audio stream.
//!
//! The game delivers audio in bursts (one AI buffer, ~17.5 ms, per AI interrupt, and interrupt
//! delivery itself is jittery), while the host device pulls at a steady rate. A small jitter
//! buffer absorbs that: playback starts once `TARGET_MS` is queued, an underrun outputs silence
//! and re-primes instead of crackling sample by sample, and the consumer nudges its rate
//! (at most ±0.5 %) to keep the queue near the target rather than dropping audio on overflow.

use std::collections::VecDeque;
use std::num::{NonZeroU32, NonZeroUsize};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// Queue depth to (re)start playback at, and the level the rate control steers towards.
const TARGET_MS: usize = 60;
/// Hard cap before old audio is dropped (only reached if the host stops pulling).
const MAX_MS: usize = 500;
/// Bound how many source frames the output callback takes under one queue lock.
const PULL_FRAMES: usize = 1024;

/// Diagnostics for the trace: underruns (queue ran dry while playing) and overflow drops.
pub static UNDERRUNS: AtomicU64 = AtomicU64::new(0);
pub static DROPPED_FRAMES: AtomicU64 = AtomicU64::new(0);
/// Output level probe: frames pushed and their summed squared amplitude (both channels, >> 8),
/// so the watchdog can report the RMS level per window (silence = music stopped).
pub static PUSHED: AtomicU64 = AtomicU64::new(0);
pub static SUMSQ: AtomicU64 = AtomicU64::new(0);

struct Queue {
    samples: VecDeque<[i16; 2]>,
    /// Sample rate of what is queued (32000 or 48000).
    rate: u32,
    /// Playing (false while (re)priming the jitter buffer).
    primed: bool,
}

pub struct AudioShared {
    queue: Mutex<Queue>,
}

impl Default for AudioShared {
    fn default() -> Self {
        Self {
            queue: Mutex::new(Queue {
                samples: VecDeque::new(),
                rate: 32_000,
                primed: false,
            }),
        }
    }
}

impl Queue {
    fn frames(&self, ms: usize) -> usize {
        self.rate as usize * ms / 1000
    }
}

impl AudioShared {
    pub fn push_be(&self, bytes: &[u8], rate: u32) {
        let mut queue = self.queue.lock().unwrap();
        queue.rate = rate;
        let max = queue.frames(MAX_MS);
        let mut sq = 0u64;
        for f in bytes.chunks_exact(4) {
            let s = [
                i16::from_be_bytes([f[0], f[1]]),
                i16::from_be_bytes([f[2], f[3]]),
            ];
            sq += ((s[0] as i64 * s[0] as i64 + s[1] as i64 * s[1] as i64) >> 8) as u64;
            queue.samples.push_back(s);
        }
        PUSHED.fetch_add((bytes.len() / 4) as u64, Relaxed);
        SUMSQ.fetch_add(sq, Relaxed);
        if queue.samples.len() > max {
            let n = queue.samples.len() - max;
            DROPPED_FRAMES.fetch_add(n as u64, Relaxed);
            queue.samples.drain(..n);
        }
    }

    /// Frames currently queued.
    pub fn queued(&self) -> usize {
        self.queue.lock().unwrap().samples.len()
    }

    /// Source frames per output frame. The additional drift correction drains the queue faster
    /// above its target and slower below it (bounded to ±0.5%).
    fn resample_step(&self, out_rate: NonZeroU32) -> f64 {
        let queue = self.queue.lock().unwrap();
        let target = queue.frames(TARGET_MS).max(1) as f64;
        let err = (queue.samples.len() as f64 - target) / target;
        let trim = 1.0 + (err * 0.005).clamp(-0.005, 0.005);
        f64::from(queue.rate) / f64::from(out_rate.get()) * trim
    }

    /// Fill caller-owned storage with queued frames. A short read outputs silence and re-primes.
    fn pop_into(&self, out: &mut [[i16; 2]]) {
        let mut queue = self.queue.lock().unwrap();
        if !queue.primed {
            if queue.samples.len() < queue.frames(TARGET_MS) {
                out.fill([0, 0]);
                return;
            }
            queue.primed = true;
        }
        let count = out.len().min(queue.samples.len());
        for (dst, src) in out.iter_mut().zip(queue.samples.drain(..count)) {
            *dst = src;
        }
        if count < out.len() {
            UNDERRUNS.fetch_add(1, Relaxed);
            queue.primed = false;
            out[count..].fill([0, 0]);
        }
    }
}

/// Per-stream linear resampler with reusable scratch storage.
pub struct OutputMixer {
    channels: NonZeroUsize,
    rate: NonZeroU32,
    phase: f64,
    current: [i16; 2],
    next: [i16; 2],
    scratch: [[i16; 2]; PULL_FRAMES],
}

impl OutputMixer {
    pub fn new(channels: NonZeroUsize, rate: NonZeroU32) -> Self {
        Self {
            channels,
            rate,
            phase: 0.0,
            current: [0; 2],
            next: [0; 2],
            scratch: [[0; 2]; PULL_FRAMES],
        }
    }

    /// Render a device callback. Each queue read supplies a bounded block, and interpolation
    /// happens after the queue lock is released. The last read consumes only this callback's
    /// input frames, so the scratch block adds no extra queueing.
    pub fn write(&mut self, source: &AudioShared, output: &mut [f32], volume: f32) {
        if output.is_empty() {
            return;
        }

        let channels = self.channels.get();
        let step = source.resample_step(self.rate);
        let end = self.phase + output.len().div_ceil(channels) as f64 * step;
        let needed = end as usize;
        let mut consumed = 0;
        let mut cursor = 0;
        let mut length = 0;
        let gain = volume / 32768.0;

        for (index, frame) in output.chunks_mut(channels).enumerate() {
            let position = self.phase + (index + 1) as f64 * step;
            let target = position as usize;
            while consumed < target {
                if cursor == length {
                    length = (needed - consumed).min(self.scratch.len());
                    source.pop_into(&mut self.scratch[..length]);
                    cursor = 0;
                }
                // When downsampling, only the final pair of source frames is interpolated.
                let advance = (target - consumed).min(length - cursor);
                cursor += advance;
                consumed += advance;
                self.current = if advance == 1 {
                    self.next
                } else {
                    self.scratch[cursor - 2]
                };
                self.next = self.scratch[cursor - 1];
            }

            let t = (position - target as f64) as f32;
            // AI DMA stores (right, left), while the device plays (left, right).
            let right = (self.current[0] as f32 * (1.0 - t) + self.next[0] as f32 * t) * gain;
            let left = (self.current[1] as f32 * (1.0 - t) + self.next[1] as f32 * t) * gain;
            for (channel, sample) in frame.iter_mut().enumerate() {
                *sample = if channel % 2 == 0 { left } else { right };
            }
        }
        self.phase = end - needed as f64;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push_frames(audio: &AudioShared, rate: u32, frames: impl IntoIterator<Item = [i16; 2]>) {
        let bytes: Vec<u8> = frames
            .into_iter()
            .flat_map(|[right, left]| right.to_be_bytes().into_iter().chain(left.to_be_bytes()))
            .collect();
        audio.push_be(&bytes, rate);
    }

    #[test]
    fn block_reads_preserve_pcm_order_and_reprime_after_an_underrun() {
        let audio = AudioShared::default();
        let target = TARGET_MS * 32;
        let mut frame = [[1, 1]];
        push_frames(&audio, 32_000, std::iter::repeat_n([-123, 456], target - 1));
        audio.pop_into(&mut frame);
        assert_eq!(frame, [[0, 0]]);
        assert_eq!(audio.queued(), target - 1);

        push_frames(&audio, 32_000, [[789, -1011]]);
        let mut block = vec![[1, 1]; target + 1];
        audio.pop_into(&mut block);
        assert!(
            block[..target - 1]
                .iter()
                .all(|&frame| frame == [-123, 456])
        );
        assert_eq!(block[target - 1..], [[789, -1011], [0, 0]]);
        assert_eq!(audio.queued(), 0);

        push_frames(&audio, 32_000, [[5, -6]]);
        audio.pop_into(&mut frame);
        assert_eq!(frame, [[0, 0]]);
        assert_eq!(audio.queued(), 1);
        push_frames(&audio, 32_000, std::iter::repeat_n([7, -8], target - 1));
        audio.pop_into(&mut frame);
        assert_eq!(frame, [[5, -6]]);
    }

    #[test]
    fn queue_keeps_newest_frames_when_full() {
        let audio = AudioShared::default();
        let max = MAX_MS * 32;
        push_frames(
            &audio,
            32_000,
            (0..max + 3).map(|i| [i as i16, -(i as i16)]),
        );
        assert_eq!(audio.queued(), max);
        let mut block = [[0; 2]; 2];
        audio.pop_into(&mut block);
        assert_eq!(block, [[3, -3], [4, -4]]);
    }

    #[test]
    fn mixer_interpolates_and_maps_stereo_with_volume() {
        let audio = AudioShared::default();
        let target = TARGET_MS * 32;
        push_frames(&audio, 32_000, std::iter::repeat_n([-16_384, 8192], target));
        let mut mixer = OutputMixer::new(
            NonZeroUsize::new(2).unwrap(),
            NonZeroU32::new(64_000).unwrap(),
        );
        let mut output = [0.0; 8];
        mixer.write(&audio, &mut output[..6], 0.5);
        assert_eq!(audio.queued(), target - 1);
        // Keep the queue trim at 1.0 so this isolates phase continuity across callbacks.
        push_frames(&audio, 32_000, [[-16_384, 8192]]);
        mixer.write(&audio, &mut output[6..], 0.5);
        assert_eq!(output, [0.0, 0.0, 0.0, 0.0, 0.0625, -0.125, 0.125, -0.25]);
        assert_eq!(audio.queued(), target - 1);
    }

    #[test]
    fn mixer_downsamples_across_blocks_without_extra_pull() {
        let audio = AudioShared::default();
        let target = TARGET_MS * 48;
        push_frames(&audio, 48_000, (0..target).map(|i| [i as i16, -(i as i16)]));
        let mut mixer = OutputMixer::new(
            NonZeroUsize::new(2).unwrap(),
            NonZeroU32::new(16_000).unwrap(),
        );
        let mut output = [0.0; PULL_FRAMES + 10];
        mixer.write(&audio, &mut output, 1.0);
        for (i, frame) in output.chunks_exact(2).enumerate() {
            let expected = (3 * i + 1) as f32 / 32768.0;
            assert_eq!(frame, [-expected, expected]);
        }
        assert_eq!(audio.queued(), target - 3 * (output.len() / 2));
    }
}
