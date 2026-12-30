//! The browser build. The engine's page script (`platform/web/host.js`) runs
//! the loop, input, sound and storage; this draws the game with WebGPU into the
//! canvas after each update. `web/boot.js` joins the two.

use std::cell::RefCell;
use wasm_bindgen::prelude::*;

/// What `engine::gpu` gives the native hosts, which it lacks in a browser.
pub mod gpu {
    use std::{cell::RefCell, rc::Rc};
    pub use wgpu;

    pub struct GpuFrame<'a> {
        pub adapter: &'a wgpu::Adapter,
        pub device: &'a wgpu::Device,
        pub queue: &'a wgpu::Queue,
        pub encoder: &'a mut wgpu::CommandEncoder,
        pub target: &'a wgpu::TextureView,
        pub format: wgpu::TextureFormat,
        pub size: [u32; 2],
    }

    pub trait GpuRenderer {
        fn features(&self, adapter: &wgpu::Adapter) -> wgpu::Features;
        fn limits(&self, adapter: &wgpu::Adapter, base: wgpu::Limits) -> wgpu::Limits;
        fn frame_latency(&self) -> u32;
        fn paced_by_vsync(&self) -> bool;
        fn presentation_halved(&self, key: &str) -> bool;
        fn presentation_was_halved(&mut self, key: &str);
        fn prefer_vulkan(&self) -> bool;
        fn device_created(&mut self);
        fn render(&mut self, frame: GpuFrame<'_>) -> Result<(), String>;
    }

    pub type SharedGpuRenderer = Rc<RefCell<dyn GpuRenderer>>;
}

use gpu::{GpuFrame, SharedGpuRenderer};

struct Gpu {
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    /// The sRGB view of the canvas; the renderer writes linear values.
    format: wgpu::TextureFormat,
    configured: bool,
}

std::thread_local! {
    static GPU: RefCell<Option<Gpu>> = const { RefCell::new(None) };
    static HOOK: RefCell<Option<SharedGpuRenderer>> = const { RefCell::new(None) };
}

/// Ask for the graphics device, which a browser only gives asynchronously.
#[wasm_bindgen]
pub async fn f1_prepare(canvas: web_sys::HtmlCanvasElement) -> Result<(), JsValue> {
    std::panic::set_hook(Box::new(|info| {
        web_sys_log(&info.to_string());
    }));
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = wgpu::Backends::BROWSER_WEBGPU;
    let instance = wgpu::Instance::new(descriptor);
    let surface = instance
        .create_surface(wgpu::SurfaceTarget::Canvas(canvas))
        .map_err(|e| e.to_string())?;
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            ..Default::default()
        })
        .await
        .map_err(|_| "no-adapter")?;
    let limits = f1_render::required_limits(
        &adapter,
        wgpu::Limits::default().using_resolution(adapter.limits()),
    );
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor {
            label: Some("f1"),
            required_features: f1_render::optional_features(&adapter),
            required_limits: limits,
            ..Default::default()
        })
        .await
        .map_err(|e| e.to_string())?;
    device.on_uncaptured_error(std::sync::Arc::new(|e| {
        web_sys_log(&format!("WebGPU: {e}"))
    }));
    let base = surface.get_capabilities(&adapter).formats[0];
    let format = base.add_srgb_suffix();
    let config = wgpu::SurfaceConfiguration {
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        format: base,
        width: 1,
        height: 1,
        present_mode: wgpu::PresentMode::Fifo,
        desired_maximum_frame_latency: 1,
        color_space: wgpu::SurfaceColorSpace::Auto,
        alpha_mode: wgpu::CompositeAlphaMode::Auto,
        view_formats: if format == base { vec![] } else { vec![format] },
    };
    GPU.set(Some(Gpu {
        adapter,
        device,
        queue,
        surface,
        config,
        format,
        configured: false,
    }));
    Ok(())
}

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = console, js_name = error)]
    fn web_sys_log(text: &str);
}

/// Open the game. Does not return: the engine's host takes over.
#[wasm_bindgen]
pub fn f1_start() -> Result<(), JsValue> {
    crate::run::web().map_err(|e| e.into())
}

pub(crate) fn install(hook: SharedGpuRenderer) {
    hook.borrow_mut().device_created();
    HOOK.set(Some(hook));
}

/// Draw the frame the last update prepared, at the canvas's size.
#[wasm_bindgen]
pub fn f1_draw(width: u32, height: u32) -> Result<(), JsValue> {
    let Some(hook) = HOOK.with_borrow(Clone::clone) else {
        return Ok(());
    };
    GPU.with_borrow_mut(|gpu| {
        let Some(g) = gpu else {
            return Ok(());
        };
        let (width, height) = (width.max(1), height.max(1));
        if !g.configured || (g.config.width, g.config.height) != (width, height) {
            (g.config.width, g.config.height) = (width, height);
            g.surface.configure(&g.device, &g.config);
            g.configured = true;
        }
        let frame = match g.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame)
            | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
            _ => {
                g.configured = false;
                return Ok(());
            }
        };
        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(g.format),
            ..Default::default()
        });
        let mut encoder = g.device.create_command_encoder(&Default::default());
        hook.borrow_mut().render(GpuFrame {
            adapter: &g.adapter,
            device: &g.device,
            queue: &g.queue,
            encoder: &mut encoder,
            target: &view,
            format: g.format,
            size: [width, height],
        })?;
        g.queue.submit([encoder.finish()]);
        g.queue.present(frame);
        Ok::<(), String>(())
    })
    .map_err(|e| e.into())
}
