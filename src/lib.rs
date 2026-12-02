use eframe::egui;
use glam::Vec3;
use rustudio_core::{doc::Document, math::Xform};
use std::time::Instant;
use rustudio_render::{
    camera::{Camera, CameraMode, CameraPrefs},
    lighting,
    render::{Frame, LineVertex, MeshKind, PartDraw, Renderer, TexMode},
    sun_shadow,
    water::WaterLook,
};

const BASEPLATE_SIZE: f32 = 2048.0;
const BASEPLATE_THICKNESS: f32 = 16.0;
const BASEPLATE_TOP: f32 = 0.0;
const TEXTURE_TILES: f32 = 256.0;

fn renderer_wgpu_options() -> eframe::egui_wgpu::WgpuConfiguration {
    let mut setup = eframe::egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    setup.instance_descriptor.backends = eframe::egui_wgpu::wgpu::Backends::VULKAN;
    setup.instance_descriptor.flags =
        eframe::egui_wgpu::wgpu::InstanceFlags::empty().with_env();
    let descriptor = setup.device_descriptor.clone();
    setup.native_adapter_selector = Some(std::sync::Arc::new(|adapters, surface| {
        rustudio_render::gpu_caps::rank_adapters(adapters, surface)
            .into_iter()
            .next()
            .ok_or_else(|| format!("no Vulkan adapter can draw to this window ({} found)", adapters.len()))
    }));
    setup.device_descriptor = std::sync::Arc::new(move |adapter| {
        let mut device = descriptor(adapter);
        device.required_limits = rustudio_render::gpu_caps::required_limits(&adapter.limits());
        device.required_features |= adapter.features()
            & eframe::egui_wgpu::wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES;
        device.required_features |= rustudio_render::gpu_timing::features(adapter.features());
        device.required_features |= adapter.features()
            & eframe::egui_wgpu::wgpu::Features::PIPELINE_CACHE;
        if std::env::var("RUSTUDIO_GPU_MEMORY").ok().as_deref() != Some("performance") {
            device.memory_hints = eframe::egui_wgpu::wgpu::MemoryHints::MemoryUsage;
        }
        device
    });
    eframe::egui_wgpu::WgpuConfiguration {
        wgpu_setup: eframe::egui_wgpu::WgpuSetup::CreateNew(setup),
        ..Default::default()
    }
}

pub struct BaseplateApp {
    render_state: Option<eframe::egui_wgpu::RenderState>,
    renderer: Option<Renderer>,
    document: Document,
    camera: Camera,
    lines: Vec<LineVertex>,
    prefs: CameraPrefs,
    logo: egui::TextureHandle,
    gpu_info: String,
    gpu_driver: String,
    gpu_limits: String,
    frame_count: u64,
    last_frame_ms: f32,
    viewport_pixels: [u32; 2],
    render_status: String,
    submit_status: String,
    render_error: String,
    last_texture: Option<egui::TextureId>,
    last_stats: rustudio_render::render::RenderStats,
}

impl BaseplateApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let render_state = cc.wgpu_render_state.clone();
        let decoded_logo = image::load_from_memory(include_bytes!("../assets/roblox-studio-icon.png"))
            .expect("embedded Roblox Studio logo is invalid")
            .to_rgba8();
        let logo = cc.egui_ctx.load_texture(
            "roblox-studio-logo",
            egui::ColorImage::from_rgba_unmultiplied(
                [decoded_logo.width() as usize, decoded_logo.height() as usize],
                decoded_logo.as_raw(),
            ),
            egui::TextureOptions::LINEAR,
        );
        let mut gpu_info = String::from("Unavailable");
        let mut gpu_driver = String::from("Unavailable");
        let mut gpu_limits = String::from("Unavailable");
        let mut render_status = String::from("WGPU RenderState unavailable");
        if let Some(rs) = render_state.as_ref() {
            let info = rs.adapter.get_info();
            log::info!(
                "Rustudio renderer GPU: {} | backend={:?} | device={:?} | driver={} {}",
                info.name,
                info.backend,
                info.device_type,
                info.driver,
                info.driver_info
            );
            if info.backend != eframe::egui_wgpu::wgpu::Backend::Vulkan {
                log::error!("Vulkan was requested but WGPU selected {:?}", info.backend);
            }
        }
        let mut renderer = render_state.as_ref().map(|rs| {
            let info = rs.adapter.get_info();
            let caps = rustudio_render::gpu_caps::GpuCaps::of_adapter(&rs.adapter, &rs.device);
            let weak_gpu = rustudio_render::gpu_caps::decide_lowend(&caps);
            gpu_info = format!("{} | {:?} | {:?}", info.name, info.backend, info.device_type);
            gpu_driver = format!("{} {}", info.driver, info.driver_info);
            gpu_limits = format!(
                "texture {} | sampled {} | storage {} | compute {}",
                caps.limits.max_texture_dimension_2d,
                caps.limits.max_sampled_textures_per_shader_stage,
                caps.limits.max_storage_buffers_per_shader_stage,
                caps.compute()
            );
            render_status = format!("Renderer initialized | weak GPU={weak_gpu}");
            Renderer::with_caps(&rs.device, &rs.queue, &caps)
        });
        if let (Some(rs), Some(renderer)) = (render_state.as_ref(), renderer.as_mut()) {
            let texture = renderer.add_texture(&rs.device, &rs.queue, 64, 64, &stud_texture());
            let draw = PartDraw {
                xf: Xform { pos: Vec3::new(0.0, -8.0, 0.0), rot: glam::Mat3::IDENTITY },
                size: Vec3::new(BASEPLATE_SIZE, BASEPLATE_THICKNESS, BASEPLATE_SIZE),
                color: [0.127, 0.127, 0.127],
                alpha: 1.0,
                mesh: MeshKind::Block,
                material: 0.0,
                placeholder: false,
                hover: false,
                reflectance: 0.0,
                custom_mesh: None,
                texture: None,
                tex_mode: TexMode::None,
                uvt: PartDraw::NO_UVT,
                emissive: [0.0; 3],
                tex_albedo: 1.0,
                surfaces: 0,
                material_id: 256,
                mat_layer: -1,
                surface_tint: None,
                cast_shadow: true,
            };
            renderer.set_item(rbx_dom_weak::new_ref(), vec![draw]);

            let positions = [
                Vec3::new(-0.5, 0.5, -0.5),
                Vec3::new(-0.5, 0.5, 0.5),
                Vec3::new(0.5, 0.5, 0.5),
                Vec3::new(-0.5, 0.5, -0.5),
                Vec3::new(0.5, 0.5, 0.5),
                Vec3::new(0.5, 0.5, -0.5),
            ];
            let normals = [Vec3::Y; 6];
            let uvs = [
                glam::Vec2::new(0.0, 0.0),
                glam::Vec2::new(0.0, 1.0),
                glam::Vec2::new(1.0, 1.0),
                glam::Vec2::new(0.0, 0.0),
                glam::Vec2::new(1.0, 1.0),
                glam::Vec2::new(1.0, 0.0),
            ];
            let plane_mesh = renderer.add_mesh(&rs.device, &positions, &normals, &uvs);
            let top = PartDraw {
                xf: Xform { pos: Vec3::new(0.0, 0.001, 0.0), rot: glam::Mat3::IDENTITY },
                size: Vec3::new(BASEPLATE_SIZE, 0.002, BASEPLATE_SIZE),
                color: [0.127, 0.127, 0.127],
                alpha: 1.0,
                mesh: MeshKind::Block,
                material: 0.0,
                placeholder: false,
                hover: false,
                reflectance: 0.0,
                custom_mesh: Some(plane_mesh),
                texture: Some(texture),
                tex_mode: TexMode::Over,
                uvt: [TEXTURE_TILES, TEXTURE_TILES, 0.0, 0.0],
                emissive: [0.0; 3],
                tex_albedo: 1.0,
                surfaces: 0,
                material_id: 256,
                mat_layer: -1,
                surface_tint: None,
                cast_shadow: false,
            };
            renderer.set_item(rbx_dom_weak::new_ref(), vec![top]);

            let spawn = PartDraw {
                xf: Xform { pos: Vec3::new(0.0, 0.5, 0.0), rot: glam::Mat3::IDENTITY },
                size: Vec3::new(12.0, 1.0, 12.0),
                color: [0.408, 0.404, 0.419],
                alpha: 1.0,
                mesh: MeshKind::Block,
                material: 0.0,
                placeholder: false,
                hover: false,
                reflectance: 0.0,
                custom_mesh: None,
                texture: None,
                tex_mode: TexMode::None,
                uvt: PartDraw::NO_UVT,
                emissive: [0.0; 3],
                tex_albedo: 1.0,
                surfaces: 0,
                material_id: 256,
                mat_layer: -1,
                surface_tint: None,
                cast_shadow: true,
            };
            renderer.set_item(rbx_dom_weak::new_ref(), vec![spawn]);

            let mark_texture = renderer.add_texture(
                &rs.device,
                &rs.queue,
                128,
                128,
                &spawn_mark_texture(),
            );
            let mark_mesh = plane_mesh;
            let mark = PartDraw {
                xf: Xform { pos: Vec3::new(0.0, 1.012, 0.0), rot: glam::Mat3::IDENTITY },
                size: Vec3::new(12.0, 0.02, 12.0),
                color: [1.0; 3],
                alpha: 1.0,
                mesh: MeshKind::Block,
                material: 0.0,
                placeholder: false,
                hover: false,
                reflectance: 0.0,
                custom_mesh: Some(mark_mesh),
                texture: Some(mark_texture),
                tex_mode: TexMode::Decal,
                uvt: PartDraw::NO_UVT,
                emissive: [0.0; 3],
                tex_albedo: 1.0,
                surfaces: 0,
                material_id: 256,
                mat_layer: -1,
                surface_tint: None,
                cast_shadow: false,
            };
            renderer.set_item(rbx_dom_weak::new_ref(), vec![mark]);
        }

        let mut camera = Camera::default();
        camera.mode = CameraMode::Orbit;
        camera.pos = Vec3::new(1220.0, 940.0, 1220.0);
        camera.yaw = std::f32::consts::FRAC_PI_4;
        camera.pitch = (-camera.pos.y / camera.pos.length()).asin();
        camera.focus = Vec3::ZERO;
        camera.fov_deg = 50.0;

        Self {
            render_state,
            renderer,
            document: Document::new_place(),
            camera,
            lines: baseplate_lines(),
            prefs: CameraPrefs::default(),
            logo,
            gpu_info,
            gpu_driver,
            gpu_limits,
            frame_count: 0,
            last_frame_ms: 0.0,
            viewport_pixels: [0, 0],
            render_status,
            submit_status: "not submitted yet".into(),
            render_error: String::new(),
            last_texture: None,
            last_stats: rustudio_render::render::RenderStats::default(),
        }
    }

    fn draw_debug_overlay(&self, painter: &egui::Painter, rect: egui::Rect) {
        let stats = self.last_stats;
        let distance = self.camera.pos.distance(self.camera.focus);
        let short = |value: &str, max: usize| value.chars().take(max).collect::<String>();
        let error_text = if self.render_error.is_empty() {
            "none".to_string()
        } else {
            short(&self.render_error, 36)
        };
        let details = format!(
            "API      Vulkan-only
STATE    {}
GPU      {}
DRIVER   {}
LIMITS   {}
FRAME    #{}  {:.1} ms  {}x{}
SCENE    {} items  {} batches
DRAW     {} instances  {} calls  {} culled
CAMERA   {:.0},{:.0},{:.0}  d={:.0}
TARGET   {:?}
SUBMIT   {}
ERROR    {}",
            short(&self.render_status, 36),
            short(&self.gpu_info, 43),
            short(&self.gpu_driver, 43),
            short(&self.gpu_limits, 43),
            self.frame_count,
            self.last_frame_ms,
            self.viewport_pixels[0],
            self.viewport_pixels[1],
            stats.items,
            stats.batches,
            stats.drawn_instances,
            stats.draw_calls,
            stats.culled_batches,
            self.camera.pos.x,
            self.camera.pos.y,
            self.camera.pos.z,
            distance,
            self.last_texture,
            short(&self.submit_status, 34),
            error_text,
        );
        let width = rect.width().min(410.0).max(220.0);
        let height = 68.0 + details.lines().count() as f32 * 13.0;
        let panel = egui::Rect::from_min_size(
            rect.min + egui::vec2(9.0, 9.0),
            egui::vec2(width, height),
        );
        painter.rect_filled(
            panel,
            8.0,
            egui::Color32::from_rgba_unmultiplied(5, 8, 13, 232),
        );
        painter.image(
            self.logo.id(),
            egui::Rect::from_min_size(panel.min + egui::vec2(9.0, 8.0), egui::vec2(44.0, 44.0)),
            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );
        painter.text(
            panel.min + egui::vec2(61.0, 11.0),
            egui::Align2::LEFT_TOP,
            "Roblox Studio",
            egui::FontId::proportional(17.0),
            egui::Color32::WHITE,
        );
        painter.text(
            panel.min + egui::vec2(10.0, 57.0),
            egui::Align2::LEFT_TOP,
            details,
            egui::FontId::monospace(10.0),
            egui::Color32::from_rgb(220, 229, 240),
        );
    }

    fn clamp_camera_distance(&mut self) {
        let distance = self.camera.pos.distance(self.camera.focus);
        if distance < 35.0 {
            self.camera.pos = self.camera.focus - self.camera.forward() * 35.0;
        } else if distance > 12_000.0 {
            self.camera.pos = self.camera.focus - self.camera.forward() * 12_000.0;
        }
    }

    fn draw_viewport(&mut self, ui: &mut egui::Ui) {
        let (rect, response) =
            ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
        let frame_started = Instant::now();
        self.frame_count = self.frame_count.saturating_add(1);

        let multi_touch = ui.input(|i| i.multi_touch());
        if let Some(touch) = multi_touch {
            if touch.zoom_delta.is_finite() && touch.zoom_delta > 0.0 {
                let forward = self.camera.forward();
                self.camera.zoom_toward(forward, touch.zoom_delta.ln() * 4.0, false, &self.prefs);
            }
            self.camera.pan(touch.translation_delta.x, touch.translation_delta.y, &self.prefs);
            self.clamp_camera_distance();
        } else {
            let delta = ui.input(|i| i.pointer.delta());
            if response.dragged_by(egui::PointerButton::Primary) {
                self.camera.orbit(delta.x, delta.y, &self.prefs);
            } else if response.dragged_by(egui::PointerButton::Secondary)
                || response.dragged_by(egui::PointerButton::Middle)
            {
                self.camera.pan(delta.x, delta.y, &self.prefs);
            }

            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if response.hovered() && scroll.abs() > 0.01 {
                let forward = self.camera.forward();
                self.camera.zoom_toward(forward, scroll / 36.0, false, &self.prefs);
                self.clamp_camera_distance();
            }
        }

        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, egui::Color32::from_rgb(12, 17, 25));

        if self.render_state.is_none() || self.renderer.is_none() {
            self.render_status = "WGPU renderer unavailable".into();
            self.last_texture = None;
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Vulkan viewport unavailable — diagnostics below",
                egui::FontId::proportional(16.0),
                egui::Color32::LIGHT_RED,
            );
            self.draw_debug_overlay(&painter, rect);
            return;
        }
        let rs = self.render_state.as_ref().unwrap();
        let renderer = self.renderer.as_mut().unwrap();

        let pixels_per_point = ui.ctx().pixels_per_point();
        let size = [
            (rect.width() * pixels_per_point).round().max(1.0) as u32,
            (rect.height() * pixels_per_point).round().max(1.0) as u32,
        ];
        self.viewport_pixels = size;
        let view = egui::Rect::from_min_size(egui::Pos2::ZERO, rect.size());
        let mut lighting = lighting::globals(
            &self.document,
            &self.camera,
            view,
            0,
            false,
            &[Vec3::ZERO; 6],
            &[Vec3::ZERO; 6],
        );
        let aspect = rect.width() / rect.height().max(1.0);
        let tan_half = (self.camera.fov_deg.to_radians() * 0.5).tan();
        let cascades = sun_shadow::cascades(
            self.camera.pos,
            self.camera.forward(),
            [tan_half * aspect, tan_half],
            lighting.sun,
            lighting.shadow_softness,
        );
        let frame = Frame {
            globals: lighting.globals,
            postfx: lighting.postfx,
            quality: None,
            cull_view_proj: self.camera.view_proj(view),
            fov_y: self.camera.fov_deg.to_radians(),
            lights: &[],
            shadows: lighting.shadows,
            sun_cascades: cascades,
            overlay: &[],
            lines: &self.lines,
            sky: true,
            water: WaterLook::default(),
            clouds: None,
            probe: None,
        };

        let render_attempt = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let texture = renderer.render(rs, size, &frame);
            renderer.finish_frame(rs);
            texture
        }));
        let submit_attempt = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            rustudio_render::render_thread::wait();
        }));
        self.last_frame_ms = frame_started.elapsed().as_secs_f32() * 1000.0;
        self.last_stats = renderer.stats;
        match (render_attempt, submit_attempt) {
            (Ok(Some(texture)), Ok(())) => {
                self.last_texture = Some(texture);
                self.render_status = "RENDERED".into();
                self.submit_status = "scene + post FX submitted".into();
                self.render_error.clear();
            }
            (Ok(None), Ok(())) => {
                self.last_texture = None;
                self.render_status = "NO RENDER TARGET".into();
                self.submit_status = "scene + post FX submitted".into();
                self.render_error = "Renderer returned no texture".into();
            }
            (Err(error), submit_attempt) => {
                self.last_texture = None;
                self.render_status = "RENDER PANIC".into();
                self.submit_status = if submit_attempt.is_ok() {
                    "GPU queue drained"
                } else {
                    "submission failed"
                }.into();
                self.render_error = error
                    .downcast_ref::<String>()
                    .cloned()
                    .or_else(|| error.downcast_ref::<&str>().map(|s| s.to_string()))
                    .unwrap_or_else(|| "unknown renderer panic".into());
                log::error!("Rustudio frame renderer panic: {}", self.render_error);
            }
            (Ok(_), Err(error)) => {
                self.last_texture = None;
                self.render_status = "GPU SUBMISSION PANIC".into();
                self.submit_status = "render worker failed".into();
                self.render_error = error
                    .downcast_ref::<String>()
                    .cloned()
                    .or_else(|| error.downcast_ref::<&str>().map(|s| s.to_string()))
                    .unwrap_or_else(|| "unknown render-thread panic".into());
                log::error!("Rustudio render-thread submission panic: {}", self.render_error);
            }
        }
        if let Some(texture) = self.last_texture {
            painter.image(
                texture,
                rect,
                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::Pos2::new(1.0, 1.0)),
                egui::Color32::WHITE,
            );
        } else {
            painter.rect_filled(rect, 0.0, egui::Color32::from_rgb(18, 21, 29));
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "GPU viewport unavailable — see diagnostics",
                egui::FontId::proportional(16.0),
                egui::Color32::WHITE,
            );
        }
        self.draw_debug_overlay(&painter, rect);
    }
}

impl eframe::App for BaseplateApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.draw_viewport(ui);
    }
}

fn stud_texture() -> Vec<u8> {
    let mut pixels = vec![0u8; 64 * 64 * 4];
    for cy in [8i32, 24, 40, 56] {
        for cx in [8i32, 24, 40, 56] {
            for y in -4i32..=4 {
                for x in -4i32..=4 {
                    let d2 = x * x + y * y;
                    if d2 > 16 {
                        continue;
                    }
                    let px = (cx + x) as usize;
                    let py = (cy + y) as usize;
                    let i = (py * 64 + px) * 4;
                    let (r, g, b, a) = if d2 <= 4 && x + y < 0 {
                        (210, 210, 210, 38)
                    } else if d2 <= 10 {
                        (20, 20, 20, 62)
                    } else {
                        (35, 35, 35, 34)
                    };
                    pixels[i..i + 4].copy_from_slice(&[r, g, b, a]);
                }
            }
        }
    }
    pixels
}

fn spawn_mark_texture() -> Vec<u8> {
    let mut pixels = vec![0u8; 128 * 128 * 4];
    for y in 0..128i32 {
        for x in 0..128i32 {
            let dx = x - 64;
            let dy = y - 64;
            let radius = ((dx * dx + dy * dy) as f32).sqrt();
            let ring = (radius - 48.0).abs() <= 5.0;
            let stem = dx.abs() <= 4 && (-18..=25).contains(&dy);
            let head = dy <= -12 && dy >= -38 && dx.abs() <= (-dy - 10) / 2;
            if ring || stem || head {
                let i = ((y as usize * 128) + x as usize) * 4;
                pixels[i..i + 4].copy_from_slice(&[245, 250, 246, 235]);
            }
        }
    }
    pixels
}

fn baseplate_lines() -> Vec<LineVertex> {
    let half = BASEPLATE_SIZE * 0.5;
    let mut lines = Vec::with_capacity(260);
    for i in 0..=64 {
        let p = -half + i as f32 * (BASEPLATE_SIZE / 64.0);
        let color = if i == 32 {
            [0.16, 0.16, 0.16, 0.28]
        } else if i % 8 == 0 {
            [0.08, 0.08, 0.08, 0.12]
        } else {
            [0.045, 0.045, 0.045, 0.045]
        };
        lines.push(LineVertex { pos: [-half, BASEPLATE_TOP + 0.04, p], color });
        lines.push(LineVertex { pos: [half, BASEPLATE_TOP + 0.04, p], color });
        lines.push(LineVertex { pos: [p, BASEPLATE_TOP + 0.04, -half], color });
        lines.push(LineVertex { pos: [p, BASEPLATE_TOP + 0.04, half], color });
    }
    lines
}

#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(app: winit::platform::android::activity::AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default().with_max_level(log::LevelFilter::Info),
    );
    let options = eframe::NativeOptions {
        android_app: Some(app),
        wgpu_options: renderer_wgpu_options(),
        ..Default::default()
    };
    if let Err(error) = eframe::run_native(
        "Roblox Studio",
        options,
        Box::new(|cc| Ok(Box::new(BaseplateApp::new(cc)))),
    ) {
        log::error!("Baseplate renderer stopped: {error}");
    }
}

pub fn run_desktop() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1280.0, 800.0]),
        wgpu_options: renderer_wgpu_options(),
        ..Default::default()
    };
    eframe::run_native(
        "Roblox Studio",
        options,
        Box::new(|cc| Ok(Box::new(BaseplateApp::new(cc)))),
    )
}
