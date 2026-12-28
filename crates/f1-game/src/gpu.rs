//! `f1-render` as the engine's GPU renderer.
use engine::gpu::{wgpu, GpuFrame, GpuRenderer};
use f1_render::{RenderTarget, Renderer};
use std::{cell::RefCell, rc::Rc, time::Instant};

/// What the hook and the game share besides the renderer.
#[derive(Default)]
pub struct FrameInfo {
    /// Size of the engine's frame target, from the last frame.
    pub size: [u32; 2],
    /// Wall time between rendered frames, seconds.
    pub intervals: Vec<f32>,
}

pub struct Hook {
    pub renderer: Rc<RefCell<Renderer>>,
    pub info: Rc<RefCell<FrameInfo>>,
    /// Fixed time step for deterministic captures; wall clock otherwise.
    pub step: Option<f32>,
    pub last: Option<Instant>,
}

impl GpuRenderer for Hook {
    fn features(&self, adapter: &wgpu::Adapter) -> wgpu::Features {
        f1_render::optional_features(adapter)
    }

    fn limits(&self, adapter: &wgpu::Adapter, base: wgpu::Limits) -> wgpu::Limits {
        f1_render::required_limits(adapter, base)
    }

    fn device_created(&mut self) {
        self.renderer.borrow_mut().reset_device();
    }

    fn render(&mut self, frame: GpuFrame<'_>) -> Result<(), String> {
        let now = Instant::now();
        let elapsed = self.last.map(|t| (now - t).as_secs_f32());
        self.last = Some(now);
        {
            let mut info = self.info.borrow_mut();
            info.size = frame.size;
            if let Some(t) = elapsed {
                if info.intervals.len() < 100_000 {
                    info.intervals.push(t);
                }
            }
        }
        let dt = self.step.or(elapsed).unwrap_or(1. / 60.).min(0.1);
        self.renderer.borrow_mut().render(
            RenderTarget {
                adapter: frame.adapter,
                device: frame.device,
                queue: frame.queue,
                encoder: frame.encoder,
                view: frame.target,
                format: frame.format,
                size: frame.size,
            },
            dt,
        )
    }
}
