use eframe::egui;
use glam::Vec3;
use rustudio_core::{doc::Document, math::Xform};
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

pub struct BaseplateApp {
    render_state: Option<eframe::egui_wgpu::RenderState>,
    renderer: Option<Renderer>,
    document: Document,
    camera: Camera,
    lines: Vec<LineVertex>,
    prefs: CameraPrefs,
}

impl BaseplateApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let render_state = cc.wgpu_render_state.clone();
        let mut renderer = render_state.as_ref().map(|rs| Renderer::new(&rs.device, &rs.queue));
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
                texture: Some(texture),
                tex_mode: TexMode::Over,
                uvt: [TEXTURE_TILES, TEXTURE_TILES, 0.0, 0.0],
                emissive: [0.0; 3],
                tex_albedo: 1.0,
                surfaces: 0,
                material_id: 256,
                mat_layer: -1,
                surface_tint: None,
                cast_shadow: true,
            };
            renderer.set_item(rbx_dom_weak::new_ref(), vec![draw]);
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
        }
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

            let scroll = ui.input(|i| i.raw_scroll_delta.y);
            if response.hovered() && scroll.abs() > 0.01 {
                let forward = self.camera.forward();
                self.camera.zoom_toward(forward, scroll / 36.0, false, &self.prefs);
                self.clamp_camera_distance();
            }
        }

        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, egui::Color32::from_rgb(12, 17, 25));

        let (Some(rs), Some(renderer)) = (self.render_state.as_ref(), self.renderer.as_mut()) else {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "WGPU renderer unavailable",
                egui::FontId::proportional(18.0),
                egui::Color32::LIGHT_RED,
            );
            return;
        };

        let pixels_per_point = ui.ctx().pixels_per_point();
        let size = [
            (rect.width() * pixels_per_point).round().max(1.0) as u32,
            (rect.height() * pixels_per_point).round().max(1.0) as u32,
        ];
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

        if let Some(texture) = renderer.render(rs, size, &frame) {
            painter.image(
                texture,
                rect,
                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::Pos2::new(1.0, 1.0)),
                egui::Color32::WHITE,
            );
        } else {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Waiting for the GPU viewport",
                egui::FontId::proportional(18.0),
                egui::Color32::WHITE,
            );
        }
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
        ..Default::default()
    };
    if let Err(error) = eframe::run_native(
        "Baseplate Renderer",
        options,
        Box::new(|cc| Ok(Box::new(BaseplateApp::new(cc)))),
    ) {
        log::error!("Baseplate renderer stopped: {error}");
    }
}

pub fn run_desktop() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1280.0, 800.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Baseplate Renderer",
        options,
        Box::new(|cc| Ok(Box::new(BaseplateApp::new(cc)))),
    )
}
