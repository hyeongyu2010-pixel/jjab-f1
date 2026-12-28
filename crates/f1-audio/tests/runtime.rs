//! Real-time behaviour: no allocation, no underruns, CPU cost.

use f1_audio::{
    Car, Event, Frame, Listener, OtherCar, Producer, Sink, Synth, Wheel, DEFAULT_TARGET_FRAMES,
};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

struct Counting;

thread_local! {
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

// SAFETY: defers to the system allocator, only counting calls.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.with(|n| n.set(n.get() + 1));
        System.alloc(layout)
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout);
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// Everything sounding at once, with parameters that keep moving.
fn busy(synth: &mut Synth, tick: u32) {
    let t = f64::from(tick % 600) / 60.0;
    let others: [OtherCar; 8] = std::array::from_fn(|i| OtherCar {
        position: [10.0 * i as f64 - 40.0 + t, 1.0, 5.0],
        velocity: [30.0, 0.0, 0.0],
        speed: 30.0,
        has_driver: true,
        rpm: 8000.0 + 200.0 * t,
        throttle: 0.8,
    });
    if tick % 15 == 0 {
        synth.event(Event::Nitro(2));
        synth.event(Event::Go);
    }
    synth.update(&Frame {
        car: Some(Car {
            f1: true,
            rpm: 6000.0 + 500.0 * t,
            redline: 12_000.0,
            throttle: 1.0,
            gear: 1 + (tick / 40 % 8) as i32,
            speed: 8.0 * t,
            mgu_power: 1e5,
            wheels: [Wheel {
                fz: 3000.0,
                slip: 1.4,
                surface: 1,
            }; 4],
            ..Car::default()
        }),
        others: &others,
        listener: Listener {
            crowd: 0.5,
            ..Listener::default()
        },
    });
}

#[test]
fn does_not_allocate_after_construction() {
    let mut synth = Synth::new(0.7, 1);
    let mut pcm = [0.0f32; 1600];
    let before = ALLOCATIONS.with(Cell::get);
    for tick in 0..300 {
        busy(&mut synth, tick);
        synth.render(&mut pcm);
        assert!(pcm.iter().all(|v| v.is_finite()));
    }
    assert_eq!(ALLOCATIONS.with(Cell::get), before);
}

/// The engine's ring: 8192 frames, drained in 480-frame device blocks.
/// Late frames are discarded, missing ones are underruns.
#[derive(Default)]
struct Ring {
    queued: std::collections::VecDeque<u64>,
    written: u64,
    played: u64,
    underruns: u64,
}

impl Ring {
    fn drain_to(&mut self, clock: u64) {
        while self.played + 480 <= clock {
            for sample in self.played..self.played + 480 {
                while self.queued.front().is_some_and(|&s| s < sample) {
                    self.queued.pop_front();
                }
                if self.queued.front() == Some(&sample) {
                    self.queued.pop_front();
                } else {
                    self.underruns += 1;
                }
            }
            self.played += 480;
        }
    }
}

impl Sink for Ring {
    fn write(&mut self, pcm: &[f32]) -> usize {
        let taken = (pcm.len() / 2).min(8192 - self.queued.len());
        self.queued
            .extend(self.written..self.written + taken as u64);
        self.written += taken as u64;
        taken
    }

    fn played_frames(&self) -> u64 {
        self.played
    }
}

#[test]
fn producer_keeps_a_60_fps_game_fed() {
    let mut synth = Synth::new(0.7, 1);
    let mut producer = Producer::default();
    let mut ring = Ring::default();
    let mut clock = 0;
    for tick in 0..600u32 {
        producer.pump(&mut synth, &mut ring);
        assert!(ring.queued.len() <= DEFAULT_TARGET_FRAMES as usize + 256);
        // 60 fps, with a 33 ms frame once a second.
        clock += if tick % 60 == 30 { 1600 } else { 800 };
        ring.drain_to(clock);
    }
    assert_eq!(ring.underruns, 0);

    // A half-second stall leaves a gap, after which the stream is on time again.
    clock += 24_000;
    ring.drain_to(clock);
    assert!(ring.underruns > 0);
    for _ in 0..30 {
        producer.pump(&mut synth, &mut ring);
        clock += 800;
        ring.drain_to(clock);
    }
    let after = ring.underruns;
    for _ in 0..120 {
        producer.pump(&mut synth, &mut ring);
        clock += 800;
        ring.drain_to(clock);
    }
    assert_eq!(ring.underruns, after);
}

/// `cargo test -p f1-audio --release -- --ignored --nocapture cpu`
#[test]
#[ignore = "timing, run in release"]
fn cpu_cost() {
    let mut synth = Synth::new(0.7, 1);
    let mut pcm = [0.0f32; 1600];
    let mut times = Vec::with_capacity(3600);
    for tick in 0..3600 {
        let start = std::time::Instant::now();
        busy(&mut synth, tick);
        synth.render(&mut pcm);
        times.push(start.elapsed().as_secs_f64() * 1e3);
    }
    let total: f64 = times.iter().sum();
    times.sort_by(f64::total_cmp);
    println!(
        "per 60 fps frame: mean {:.3} ms, p99 {:.3} ms, max {:.3} ms; {:.1} % of one core",
        total / 3600.0,
        times[3564],
        times[3599],
        total / 600.0
    );
}
