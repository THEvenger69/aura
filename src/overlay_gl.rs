use crate::ipc::VisualMode;
use glow::HasContext;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use std::cell::RefCell;
use std::ffi::{CString, c_char, c_void};
use std::rc::Rc;
use std::time::Instant;

const FRAG_SOURCE_BODY: &str = include_str!("../shaders/siri_border.frag");

const VERT_SOURCE_BODY: &str = r#"
out vec2 v_uv;
void main() {
    vec2 pos = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2);
    v_uv = pos;
    gl_Position = vec4(pos * 2.0 - 1.0, 0.0, 1.0);
}
"#;

struct GlResources {
    gl: glow::Context,
    program: glow::Program,
    vao: glow::VertexArray,
    u_resolution: Option<glow::UniformLocation>,
    u_time: Option<glow::UniformLocation>,
    u_intensity: Option<glow::UniformLocation>,
    u_audio_level: Option<glow::UniformLocation>,
    u_corner_radius: Option<glow::UniformLocation>,
    u_mode: Option<glow::UniformLocation>,
    _egl_lib: Option<libloading::Library>,
    _gles_lib: Option<libloading::Library>,
}

struct OverlayAnimState {
    target_visible: bool,
    intensity: f32,
    target_audio: f32,
    smoothed_audio: f32,
    corner_radius: f32,
    mode: VisualMode,
    start_instant: Instant,
    last_frame_us: Option<i64>,
    tick_running: bool,
}

#[derive(Clone)]
pub struct OverlayController {
    window: gtk4::Window,
    gl_area: gtk4::GLArea,
    state: Rc<RefCell<OverlayAnimState>>,
}

impl OverlayController {
    pub fn new() -> Self {
        let (mon_w, mon_h) = gtk4::gdk::Display::default()
            .and_then(|d| d.monitors().item(0))
            .and_then(|obj| obj.downcast::<gtk4::gdk::Monitor>().ok())
            .map(|m| {
                let g = m.geometry();
                (g.width().max(1920), g.height().max(1080))
            })
            .unwrap_or((1920, 1080));

        let window = gtk4::Window::builder()
            .decorated(false)
            .resizable(true)
            .title("Aura RGB Overlay")
            .default_width(mon_w)
            .default_height(mon_h)
            .build();

        // Configure Wayland wlr-layer-shell fullscreen click-through overlay
        window.init_layer_shell();
        window.set_namespace(Some("aura-overlay"));
        window.set_layer(Layer::Overlay);
        window.set_exclusive_zone(-1);
        window.set_keyboard_mode(KeyboardMode::None);
        window.set_anchor(Edge::Top, true);
        window.set_anchor(Edge::Bottom, true);
        window.set_anchor(Edge::Left, true);
        window.set_anchor(Edge::Right, true);

        window.add_css_class("aura-overlay-win");
        window.set_can_target(false);
        window.set_focusable(false);

        // Ensure the fullscreen layer-shell surface is ALWAYS transparent in the center,
        // even when Aura's standalone GTK HUD is suppressed in Dynamic Island mode.
        let css = gtk4::CssProvider::new();
        css.load_from_string("window.aura-overlay-win { background: transparent; }");
        if let Some(display) = gtk4::gdk::Display::default() {
            gtk4::style_context_add_provider_for_display(
                &display,
                &css,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }

        let gl_area = gtk4::GLArea::new();
        gl_area.set_has_depth_buffer(false);
        gl_area.set_has_stencil_buffer(false);
        gl_area.set_auto_render(false);
        gl_area.set_hexpand(true);
        gl_area.set_vexpand(true);
        gl_area.set_size_request(mon_w, mon_h);
        gl_area.set_can_target(false);
        gl_area.set_focusable(false);

        window.set_child(Some(&gl_area));

        // Enforce an empty Wayland wl_surface input region on map & every surface layout
        // so mouse clicks, hover, and scroll always pass straight through to desktop windows.
        window.connect_realize(|win| {
            if let Some(surface) = win.surface() {
                let empty = gtk4::cairo::Region::create();
                surface.set_input_region(Some(&empty));
                surface.connect_layout(|surf, _, _| {
                    let empty_region = gtk4::cairo::Region::create();
                    surf.set_input_region(Some(&empty_region));
                });
            }
        });
        window.connect_map(|win| {
            if let Some(surface) = win.surface() {
                let empty = gtk4::cairo::Region::create();
                surface.set_input_region(Some(&empty));
            }
        });

        let state = Rc::new(RefCell::new(OverlayAnimState {
            target_visible: false,
            intensity: 0.0,
            target_audio: 0.0,
            smoothed_audio: 0.0,
            corner_radius: 12.0,
            mode: VisualMode::Listening,
            start_instant: Instant::now(),
            last_frame_us: None,
            tick_running: false,
        }));

        let gl_res: Rc<RefCell<Option<GlResources>>> = Rc::new(RefCell::new(None));

        {
            let gl_res_init = Rc::clone(&gl_res);
            gl_area.connect_realize(move |area| {
                area.make_current();
                if area.error().is_some() {
                    return;
                }
                match init_glow_shader() {
                    Ok(res) => {
                        *gl_res_init.borrow_mut() = Some(res);
                    }
                    Err(err) => {
                        eprintln!("[aura] Erreur shader OpenGL/GLES : {err}");
                    }
                }
            });
        }

        {
            let gl_res_drop = Rc::clone(&gl_res);
            gl_area.connect_unrealize(move |area| {
                area.make_current();
                if let Some(res) = gl_res_drop.borrow_mut().take() {
                    unsafe {
                        res.gl.delete_program(res.program);
                        res.gl.delete_vertex_array(res.vao);
                    }
                }
            });
        }

        {
            let gl_res_render = Rc::clone(&gl_res);
            let state_render = Rc::clone(&state);
            gl_area.connect_render(move |area, _ctx| {
                let Some(ref res) = *gl_res_render.borrow() else {
                    return glib::Propagation::Stop;
                };
                let st = state_render.borrow();
                let scale = area.scale_factor().max(1);
                let w = (area.width() * scale).max(1);
                let h = (area.height() * scale).max(1);
                let elapsed = st.start_instant.elapsed().as_secs_f32();

                unsafe {
                    res.gl.viewport(0, 0, w, h);
                    res.gl.clear_color(0.0, 0.0, 0.0, 0.0);
                    res.gl.clear(glow::COLOR_BUFFER_BIT);

                    if st.intensity > 0.002 {
                        res.gl.use_program(Some(res.program));
                        res.gl
                            .uniform_2_f32(res.u_resolution.as_ref(), w as f32, h as f32);
                        res.gl.uniform_1_f32(res.u_time.as_ref(), elapsed);
                        res.gl
                            .uniform_1_f32(res.u_intensity.as_ref(), st.intensity);
                        res.gl
                            .uniform_1_f32(res.u_audio_level.as_ref(), st.smoothed_audio);
                        res.gl.uniform_1_f32(
                            res.u_corner_radius.as_ref(),
                            st.corner_radius * (scale as f32),
                        );
                        res.gl.uniform_1_i32(res.u_mode.as_ref(), st.mode as i32);

                        res.gl.bind_vertex_array(Some(res.vao));
                        res.gl.draw_arrays(glow::TRIANGLES, 0, 3);
                        res.gl.bind_vertex_array(None);
                        res.gl.use_program(None);
                    }
                }
                glib::Propagation::Stop
            });
        }

        Self {
            window,
            gl_area,
            state,
        }
    }

    pub fn show(&self, rounding: f32, mode: VisualMode) {
        let should_start_tick = {
            let mut st = self.state.borrow_mut();
            st.target_visible = true;
            st.corner_radius = rounding;
            st.mode = mode;
            if !st.tick_running {
                st.tick_running = true;
                st.last_frame_us = None;
                true
            } else {
                false
            }
        };

        if !self.window.is_visible() {
            self.window.set_visible(true);
        }
        if let Some(surf) = self.window.surface() {
            surf.set_input_region(Some(&gtk4::cairo::Region::create()));
        }

        if should_start_tick {
            self.start_tick_loop();
        }
    }

    pub fn hide(&self) {
        let mut st = self.state.borrow_mut();
        st.target_visible = false;
        st.target_audio = 0.0;
    }

    pub fn set_mode(&self, mode: VisualMode) {
        self.state.borrow_mut().mode = mode;
    }

    pub fn set_audio_level(&self, level: f32) {
        self.state.borrow_mut().target_audio = level.clamp(0.0, 1.0);
    }

    fn start_tick_loop(&self) {
        let state = Rc::clone(&self.state);
        let win = self.window.clone();
        self.gl_area.add_tick_callback(move |area, clock| {
            let now_us = clock.frame_time();
            let mut st = state.borrow_mut();
            let dt = match st.last_frame_us {
                Some(prev) => ((now_us - prev).max(1000) as f32 / 1_000_000.0).min(0.05),
                None => 1.0 / 60.0,
            };
            st.last_frame_us = Some(now_us);

            // Smooth 160ms fade-in / 140ms fade-out
            let target_i = if st.target_visible { 1.0 } else { 0.0 };
            let rate = if st.target_visible { 7.5 } else { 8.5 };
            st.intensity += (target_i - st.intensity) * (rate * dt).min(1.0);

            // Fast voice attack, silky decay
            let audio_rate = if st.target_audio > st.smoothed_audio {
                18.0
            } else {
                8.0
            };
            st.smoothed_audio += (st.target_audio - st.smoothed_audio) * (audio_rate * dt).min(1.0);

            area.queue_render();

            if !st.target_visible && st.intensity <= 0.008 {
                st.intensity = 0.0;
                st.smoothed_audio = 0.0;
                st.tick_running = false;
                st.last_frame_us = None;
                win.set_visible(false);
                return glib::ControlFlow::Break;
            }

            glib::ControlFlow::Continue
        });
    }
}

fn init_glow_shader() -> anyhow::Result<GlResources> {
    let egl_lib = unsafe { libloading::Library::new("libEGL.so.1").ok() };
    let gles_lib = unsafe {
        libloading::Library::new("libGLESv2.so.2")
            .or_else(|_| libloading::Library::new("libGL.so.1"))
            .ok()
    };

    let gl = unsafe {
        glow::Context::from_loader_function(|name| {
            let Ok(cname) = CString::new(name) else {
                return std::ptr::null();
            };
            if let Some(ref egl) = egl_lib
                && let Ok(get_proc) = egl
                    .get::<unsafe extern "C" fn(*const c_char) -> *const c_void>(
                        b"eglGetProcAddress\0",
                    )
            {
                let p = get_proc(cname.as_ptr());
                if !p.is_null() {
                    return p;
                }
            }
            if let Some(ref gles) = gles_lib
                && let Ok(sym) = gles.get::<*const c_void>(cname.as_bytes_with_nul())
            {
                return *sym;
            }
            std::ptr::null()
        })
    };

    let header = if gl.version().is_embedded {
        "#version 300 es\nprecision highp float;\n"
    } else {
        "#version 330 core\n"
    };

    let vert_src = format!("{header}{VERT_SOURCE_BODY}");
    let frag_src = format!("{header}{FRAG_SOURCE_BODY}");

    unsafe {
        let program = gl
            .create_program()
            .map_err(|e| anyhow::anyhow!("create_program: {e}"))?;

        let vs = gl
            .create_shader(glow::VERTEX_SHADER)
            .map_err(|e| anyhow::anyhow!("create_shader VS: {e}"))?;
        gl.shader_source(vs, &vert_src);
        gl.compile_shader(vs);
        if !gl.get_shader_compile_status(vs) {
            let log = gl.get_shader_info_log(vs);
            gl.delete_shader(vs);
            gl.delete_program(program);
            anyhow::bail!("VS compile error: {log}");
        }

        let fs = gl
            .create_shader(glow::FRAGMENT_SHADER)
            .map_err(|e| anyhow::anyhow!("create_shader FS: {e}"))?;
        gl.shader_source(fs, &frag_src);
        gl.compile_shader(fs);
        if !gl.get_shader_compile_status(fs) {
            let log = gl.get_shader_info_log(fs);
            gl.delete_shader(vs);
            gl.delete_shader(fs);
            gl.delete_program(program);
            anyhow::bail!("FS compile error: {log}");
        }

        gl.attach_shader(program, vs);
        gl.attach_shader(program, fs);
        gl.link_program(program);
        gl.delete_shader(vs);
        gl.delete_shader(fs);

        if !gl.get_program_link_status(program) {
            let log = gl.get_program_info_log(program);
            gl.delete_program(program);
            anyhow::bail!("GL program link error: {log}");
        }

        let vao = gl
            .create_vertex_array()
            .map_err(|e| anyhow::anyhow!("create_vertex_array: {e}"))?;

        let u_resolution = gl.get_uniform_location(program, "u_resolution");
        let u_time = gl.get_uniform_location(program, "u_time");
        let u_intensity = gl.get_uniform_location(program, "u_intensity");
        let u_audio_level = gl.get_uniform_location(program, "u_audio_level");
        let u_corner_radius = gl.get_uniform_location(program, "u_corner_radius");
        let u_mode = gl.get_uniform_location(program, "u_mode");

        Ok(GlResources {
            gl,
            program,
            vao,
            u_resolution,
            u_time,
            u_intensity,
            u_audio_level,
            u_corner_radius,
            u_mode,
            _egl_lib: egl_lib,
            _gles_lib: gles_lib,
        })
    }
}
