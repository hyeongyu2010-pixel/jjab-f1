//! `f1-render` as the engine's GPU renderer, with GPU timing for `--stats`.
#[cfg(target_family = "wasm")]
pub use crate::web::gpu::SharedGpuRenderer;
#[cfg(target_family = "wasm")]
use crate::web::gpu::{wgpu, GpuFrame, GpuRenderer};
#[cfg(not(target_family = "wasm"))]
pub use engine::gpu::SharedGpuRenderer;
#[cfg(not(target_family = "wasm"))]
use engine::gpu::{wgpu, GpuFrame, GpuRenderer};
use f1_render::{Marks, RenderTarget, Renderer};
use std::collections::{BTreeMap, BTreeSet};
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};
use web_time::Instant;

/// What the hook and the game share besides the renderer.
#[derive(Default)]
pub struct FrameInfo {
    /// Displays where vsync halves the frame rate (`Store::presentation`);
    /// `None` until read.
    pub halved: Option<BTreeSet<String>>,
    /// `halved` grew and is not yet saved.
    pub halved_unsaved: bool,
    /// Size of the engine's frame target, from the last frame.
    pub size: [u32; 2],
    /// Wall time between rendered frames, seconds.
    pub intervals: Vec<f32>,
    /// CPU time to record the frame's commands, milliseconds.
    pub encode: Vec<f32>,
    /// GPU time of the renderer's commands, milliseconds.
    pub gpu: Vec<f32>,
    /// GPU milliseconds per pass.
    pub passes: BTreeMap<&'static str, Vec<f32>>,
    pub adapter: String,
}

impl FrameInfo {
    /// Rate over the last half second or so.
    pub fn fps(&self) -> f32 {
        let recent = &self.intervals[self.intervals.len().saturating_sub(30)..];
        let total: f32 = recent.iter().sum();
        if total > 0. {
            recent.len() as f32 / total
        } else {
            60.
        }
    }
}

/// Timestamps between the passes, read back a few frames later.
struct Timer {
    set: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    read: wgpu::Buffer,
    /// The readback buffer is mapped.
    ready: Arc<AtomicBool>,
    pending: bool,
    mapping: bool,
    period: f32,
    /// Labels of the frame being read back.
    labels: Vec<&'static str>,
}

const MARKS: u32 = 64;

impl Timer {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Option<Self> {
        let needed =
            wgpu::Features::TIMESTAMP_QUERY | wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS;
        if !device.features().contains(needed) {
            return None;
        }
        let buffer = |usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("frame time"),
                size: u64::from(MARKS) * 8,
                usage,
                mapped_at_creation: false,
            })
        };
        Some(Self {
            set: device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("frame time"),
                ty: wgpu::QueryType::Timestamp,
                count: MARKS,
            }),
            resolve: buffer(wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC),
            read: buffer(wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST),
            ready: Arc::default(),
            pending: false,
            mapping: false,
            period: queue.get_timestamp_period(),
            labels: Vec::new(),
        })
    }

    /// Collect a finished measurement. True if a new one can start.
    fn collect(&mut self, info: &mut FrameInfo) -> bool {
        if self.mapping && self.ready.load(Ordering::Acquire) {
            {
                let data = self.read.slice(..).get_mapped_range().expect("mapped");
                let at = |i: usize| {
                    u64::from_le_bytes(data[i * 8..i * 8 + 8].try_into().expect("8 bytes"))
                };
                let ms =
                    |a: usize, b: usize| at(b).saturating_sub(at(a)) as f32 * self.period / 1e6;
                if info.gpu.len() < 100_000 && self.labels.len() > 1 {
                    info.gpu.push(ms(0, self.labels.len() - 1));
                    // Split screen repeats labels: sum them for the frame.
                    let mut frame = BTreeMap::new();
                    for (i, &label) in self.labels.iter().enumerate().skip(1) {
                        *frame.entry(label).or_insert(0.) += ms(i - 1, i);
                    }
                    for (label, t) in frame {
                        info.passes.entry(label).or_default().push(t);
                    }
                }
            }
            self.read.unmap();
            self.ready.store(false, Ordering::Release);
            self.mapping = false;
        } else if self.pending {
            // The host submitted the copy with last frame's commands.
            let ready = self.ready.clone();
            self.read
                .slice(..)
                .map_async(wgpu::MapMode::Read, move |r| {
                    if r.is_ok() {
                        ready.store(true, Ordering::Release);
                    }
                });
            self.pending = false;
            self.mapping = true;
        }
        !self.pending && !self.mapping
    }
}

pub struct Hook {
    renderer: Rc<RefCell<Renderer>>,
    info: Rc<RefCell<FrameInfo>>,
    /// Fixed time step for deterministic captures; wall clock otherwise.
    step: Option<f32>,
    profile: bool,
    timer: Option<Timer>,
    last: Option<Instant>,
}

impl Hook {
    pub fn new(
        renderer: Rc<RefCell<Renderer>>,
        info: Rc<RefCell<FrameInfo>>,
        step: Option<f32>,
        profile: bool,
    ) -> Self {
        Self {
            renderer,
            info,
            step,
            profile,
            timer: None,
            last: None,
        }
    }
}

impl GpuRenderer for Hook {
    fn features(&self, adapter: &wgpu::Adapter) -> wgpu::Features {
        let mut features = f1_render::optional_features(adapter);
        if self.profile {
            features |= adapter.features()
                & (wgpu::Features::TIMESTAMP_QUERY
                    | wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS);
        }
        features
    }

    fn limits(&self, adapter: &wgpu::Adapter, base: wgpu::Limits) -> wgpu::Limits {
        f1_render::required_limits(adapter, base)
    }

    // One queued frame instead of two, to show input sooner.
    fn frame_latency(&self) -> u32 {
        1
    }

    // The display alone paces the loop; the world has its own fixed step.
    fn paced_by_vsync(&self) -> bool {
        true
    }

    fn presentation_halved(&self, key: &str) -> bool {
        let info = self.info.borrow();
        info.halved.as_ref().is_some_and(|h| h.contains(key))
    }

    fn presentation_was_halved(&mut self, key: &str) {
        let mut info = self.info.borrow_mut();
        let halved = info.halved.get_or_insert_default();
        info.halved_unsaved |= halved.insert(key.into());
    }

    // A third less GPU time than Direct3D 12 on the Intel Arc it was timed on.
    fn prefer_vulkan(&self) -> bool {
        true
    }

    fn device_created(&mut self) {
        self.renderer.borrow_mut().reset_device();
        self.timer = None;
    }

    fn render(&mut self, frame: GpuFrame<'_>) -> Result<(), String> {
        let now = Instant::now();
        let elapsed = self.last.map(|t| (now - t).as_secs_f32());
        self.last = Some(now);
        let mut info = self.info.borrow_mut();
        info.size = frame.size;
        if info.adapter.is_empty() {
            let a = frame.adapter.get_info();
            info.adapter = format!("{} ({:?})", a.name, a.backend);
        }
        if let Some(t) = elapsed {
            if info.intervals.len() < 100_000 {
                info.intervals.push(t);
            }
        }
        let dt = self.step.or(elapsed).unwrap_or(1. / 60.).min(0.1);
        if self.profile && self.timer.is_none() {
            self.timer = Timer::new(frame.device, frame.queue);
        }
        let measure = match &mut self.timer {
            Some(t) => {
                let _ = frame.device.poll(wgpu::PollType::Poll);
                t.collect(&mut info)
            }
            None => false,
        };
        if let (true, Some(t)) = (measure, &self.timer) {
            let mut marks = Marks {
                set: t.set.clone(),
                labels: Vec::new(),
                capacity: MARKS,
            };
            marks.mark(frame.encoder, "start");
            self.renderer.borrow_mut().marks = Some(marks);
        }
        let start = Instant::now();
        {
            // A loading screen draws no scene: upload the circuit meanwhile.
            let mut r = self.renderer.borrow_mut();
            if !r.scene {
                r.flush_uploads(frame.device, frame.queue);
            }
        }
        self.renderer.borrow_mut().render(
            RenderTarget {
                adapter: frame.adapter,
                device: frame.device,
                queue: frame.queue,
                encoder: &mut *frame.encoder,
                view: frame.target,
                format: frame.format,
                size: frame.size,
            },
            dt,
        )?;
        if info.encode.len() < 100_000 {
            info.encode.push(start.elapsed().as_secs_f32() * 1000.);
        }
        let marks = self.renderer.borrow_mut().marks.take();
        if let (Some(mut marks), Some(t)) = (marks, &mut self.timer) {
            marks.mark(frame.encoder, "canvas and ui");
            let count = marks.labels.len() as u32;
            frame
                .encoder
                .resolve_query_set(&t.set, 0..count, &t.resolve, 0);
            frame
                .encoder
                .copy_buffer_to_buffer(&t.resolve, 0, &t.read, 0, u64::from(count) * 8);
            t.labels = marks.labels;
            t.pending = true;
        }
        Ok(())
    }
}
