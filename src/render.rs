//! Podgląd 3D w OpenGL (glow) osadzony w egui przez PaintCallback.

use eframe::egui_glow;
use eframe::glow::{self, HasContext};

use crate::geometry::Mesh;

pub type Mat4 = [f32; 16];

pub fn mat_mul(a: &Mat4, b: &Mat4) -> Mat4 {
    let mut r = [0.0; 16];
    for c in 0..4 {
        for rr in 0..4 {
            r[c * 4 + rr] = (0..4).map(|k| a[k * 4 + rr] * b[c * 4 + k]).sum();
        }
    }
    r
}

pub fn perspective(fovy: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
    let f = 1.0 / (fovy / 2.0).tan();
    let mut m = [0.0; 16];
    m[0] = f / aspect;
    m[5] = f;
    m[10] = (far + near) / (near - far);
    m[11] = -1.0;
    m[14] = 2.0 * far * near / (near - far);
    m
}

fn norm(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-9);
    [v[0] / l, v[1] / l, v[2] / l]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn look_at(eye: [f32; 3], target: [f32; 3], up: [f32; 3]) -> Mat4 {
    let f = norm([target[0] - eye[0], target[1] - eye[1], target[2] - eye[2]]);
    let s = norm(cross(f, up));
    let u = cross(s, f);
    [
        s[0], u[0], -f[0], 0.0, //
        s[1], u[1], -f[1], 0.0, //
        s[2], u[2], -f[2], 0.0, //
        -dot(s, eye), -dot(u, eye), dot(f, eye), 1.0,
    ]
}

/// Kamera orbitalna (oś Z w górę).
#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub target: [f32; 3],
}

impl Camera {
    pub fn iso(size: [f32; 3]) -> Self {
        let r = (size[0].powi(2) + size[1].powi(2) + size[2].powi(2)).sqrt().max(20.0);
        Self {
            yaw: -2.25,
            pitch: 0.55,
            distance: r * 1.9,
            target: [0.0, 0.0, size[2] * 0.35],
        }
    }

    pub fn eye(&self) -> [f32; 3] {
        let (cp, sp) = (self.pitch.cos(), self.pitch.sin());
        [
            self.target[0] + self.distance * cp * self.yaw.cos(),
            self.target[1] + self.distance * cp * self.yaw.sin(),
            self.target[2] + self.distance * sp,
        ]
    }

    pub fn view_proj(&self, aspect: f32) -> Mat4 {
        let view = look_at(self.eye(), self.target, [0.0, 0.0, 1.0]);
        let proj = perspective(0.75, aspect, self.distance * 0.01, self.distance * 20.0 + 2000.0);
        mat_mul(&proj, &view)
    }

    pub fn pan(&mut self, dx: f32, dy: f32) {
        let eye = self.eye();
        let f = norm([
            self.target[0] - eye[0],
            self.target[1] - eye[1],
            self.target[2] - eye[2],
        ]);
        let s = norm(cross(f, [0.0, 0.0, 1.0]));
        let u = cross(s, f);
        let k = self.distance * 0.0015;
        for i in 0..3 {
            self.target[i] += (-s[i] * dx + u[i] * dy) * k;
        }
    }

    /// Rzut punktu świata na ekran (do nakładek HUD).
    pub fn project(&self, p: [f32; 3], rect: eframe::egui::Rect) -> Option<eframe::egui::Pos2> {
        let m = self.view_proj(rect.width() / rect.height());
        let x = m[0] * p[0] + m[4] * p[1] + m[8] * p[2] + m[12];
        let y = m[1] * p[0] + m[5] * p[1] + m[9] * p[2] + m[13];
        let w = m[3] * p[0] + m[7] * p[1] + m[11] * p[2] + m[15];
        if w <= 0.0 {
            return None;
        }
        Some(eframe::egui::pos2(
            rect.left() + (x / w * 0.5 + 0.5) * rect.width(),
            rect.top() + (0.5 - y / w * 0.5) * rect.height(),
        ))
    }
}

/// Dane przekazywane do callbacku rysowania na dany kadr.
#[derive(Clone, Copy)]
pub struct FrameUniforms {
    pub view_proj: Mat4,
    pub eye: [f32; 3],
    pub color: [f32; 3],
    pub layer_height: f32,
    pub show_layers: bool,
    pub model_offset: [f32; 3],
}

/// Wierzchołek: pozycja(3) + normalna(3) + kolor(3).
const STRIDE: i32 = 9 * 4;

pub struct Viewport3D {
    program: glow::Program,
    mesh_vao: glow::VertexArray,
    mesh_vbo: glow::Buffer,
    mesh_count: i32,
    line_vao: glow::VertexArray,
    line_vbo: glow::Buffer,
    line_count: i32,
    pending_mesh: Option<Vec<f32>>,
    pending_lines: Option<Vec<f32>>,
}

const VS: &str = r#"
in vec3 a_pos;
in vec3 a_normal;
in vec3 a_color;
uniform mat4 u_vp;
uniform vec3 u_offset;
uniform float u_lit;
out vec3 v_pos;
out vec3 v_normal;
out vec3 v_color;
void main() {
    vec3 p = a_pos + u_offset * u_lit;
    v_pos = p;
    v_normal = a_normal;
    v_color = a_color;
    gl_Position = u_vp * vec4(p, 1.0);
}
"#;

const FS: &str = r#"
precision highp float;
in vec3 v_pos;
in vec3 v_normal;
in vec3 v_color;
uniform vec3 u_color;
uniform vec3 u_eye;
uniform float u_lit;
uniform float u_layer;
uniform float u_show_layers;
out vec4 out_color;
void main() {
    if (u_lit < 0.5) {
        out_color = vec4(v_color, 1.0);
        return;
    }
    vec3 n = normalize(v_normal);
    vec3 v = normalize(u_eye - v_pos);
    if (dot(n, v) < 0.0) n = -n;
    vec3 key = normalize(vec3(-0.35, -0.85, 0.75));
    vec3 fill = normalize(vec3(-0.9, 0.3, 0.2));
    float diff = max(dot(n, key), 0.0) * 0.8 + max(dot(n, fill), 0.0) * 0.18;
    float hemi = 0.5 + 0.5 * n.z;
    vec3 h = normalize(key + v);
    float spec = pow(max(dot(n, h), 0.0), 48.0) * 0.25;
    float rim = pow(1.0 - max(dot(n, v), 0.0), 3.0) * 0.18;
    vec3 base = u_color;
    vec3 c = base * (0.22 + 0.18 * hemi + 0.8 * diff) + vec3(spec + rim);
    if (u_show_layers > 0.5 && abs(n.z) < 0.9) {
        float t = v_pos.z / u_layer;
        float fw = max(fwidth(t), 1e-4);
        float d = abs(fract(t + 0.5) - 0.5) / fw;
        float line = 1.0 - clamp(d - 0.5, 0.0, 1.0);
        float fade = clamp(1.6 - fw * 3.0, 0.0, 1.0);
        c *= 1.0 - 0.32 * line * fade;
    }
    out_color = vec4(pow(c, vec3(1.0)), 1.0);
}
"#;

impl Viewport3D {
    pub fn new(gl: &glow::Context) -> Result<Self, String> {
        let sv = egui_glow::ShaderVersion::get(gl);
        if !sv.is_new_shader_interface() {
            return Err(format!("Nieobsługiwana wersja GLSL: {sv:?}"));
        }
        unsafe {
            let program = gl.create_program()?;
            let mut shaders = Vec::new();
            for (kind, src) in [(glow::VERTEX_SHADER, VS), (glow::FRAGMENT_SHADER, FS)] {
                let s = gl.create_shader(kind)?;
                gl.shader_source(s, &format!("{}\n{}", sv.version_declaration(), src));
                gl.compile_shader(s);
                if !gl.get_shader_compile_status(s) {
                    return Err(gl.get_shader_info_log(s));
                }
                gl.attach_shader(program, s);
                shaders.push(s);
            }
            gl.bind_attrib_location(program, 0, "a_pos");
            gl.bind_attrib_location(program, 1, "a_normal");
            gl.bind_attrib_location(program, 2, "a_color");
            gl.link_program(program);
            if !gl.get_program_link_status(program) {
                return Err(gl.get_program_info_log(program));
            }
            for s in shaders {
                gl.detach_shader(program, s);
                gl.delete_shader(s);
            }
            let make = |gl: &glow::Context| -> Result<(glow::VertexArray, glow::Buffer), String> {
                let vao = gl.create_vertex_array()?;
                let vbo = gl.create_buffer()?;
                gl.bind_vertex_array(Some(vao));
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
                for (i, off) in [(0u32, 0i32), (1, 12), (2, 24)] {
                    gl.enable_vertex_attrib_array(i);
                    gl.vertex_attrib_pointer_f32(i, 3, glow::FLOAT, false, STRIDE, off);
                }
                gl.bind_vertex_array(None);
                gl.bind_buffer(glow::ARRAY_BUFFER, None);
                Ok((vao, vbo))
            };
            let (mesh_vao, mesh_vbo) = make(gl)?;
            let (line_vao, line_vbo) = make(gl)?;
            Ok(Self {
                program,
                mesh_vao,
                mesh_vbo,
                mesh_count: 0,
                line_vao,
                line_vbo,
                line_count: 0,
                pending_mesh: None,
                pending_lines: None,
            })
        }
    }

    /// Siatka modelu jest centrowana w XY (offset podawany w uniformie).
    pub fn set_mesh(&mut self, mesh: &Mesh) {
        let mut v = Vec::with_capacity(mesh.tris.len() * 27);
        for t in &mesh.tris {
            let n = Mesh::normal(t);
            for p in t {
                v.extend_from_slice(p);
                v.extend_from_slice(&n);
                v.extend_from_slice(&[0.0, 0.0, 0.0]);
            }
        }
        self.pending_mesh = Some(v);
    }

    /// Linie: (start, koniec, kolor).
    pub fn set_lines(&mut self, lines: &[([f32; 3], [f32; 3], [f32; 3])]) {
        let mut v = Vec::with_capacity(lines.len() * 18);
        for (a, b, c) in lines {
            for p in [a, b] {
                v.extend_from_slice(p);
                v.extend_from_slice(&[0.0, 0.0, 1.0]);
                v.extend_from_slice(c);
            }
        }
        self.pending_lines = Some(v);
    }

    fn upload(gl: &glow::Context, vbo: glow::Buffer, data: &[f32]) {
        let bytes: Vec<u8> = data.iter().flat_map(|f| f.to_le_bytes()).collect();
        unsafe {
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &bytes, glow::STATIC_DRAW);
            gl.bind_buffer(glow::ARRAY_BUFFER, None);
        }
    }

    pub fn paint(&mut self, gl: &glow::Context, u: &FrameUniforms) {
        if let Some(d) = self.pending_mesh.take() {
            Self::upload(gl, self.mesh_vbo, &d);
            self.mesh_count = (d.len() / 9) as i32;
        }
        if let Some(d) = self.pending_lines.take() {
            Self::upload(gl, self.line_vbo, &d);
            self.line_count = (d.len() / 9) as i32;
        }
        unsafe {
            gl.clear_depth_f32(1.0);
            gl.clear(glow::DEPTH_BUFFER_BIT);
            gl.enable(glow::DEPTH_TEST);
            gl.depth_func(glow::LEQUAL);
            gl.depth_mask(true);
            gl.disable(glow::BLEND);
            gl.disable(glow::CULL_FACE);
            gl.use_program(Some(self.program));
            let loc = |n: &str| gl.get_uniform_location(self.program, n);
            gl.uniform_matrix_4_f32_slice(loc("u_vp").as_ref(), false, &u.view_proj);
            gl.uniform_3_f32(loc("u_eye").as_ref(), u.eye[0], u.eye[1], u.eye[2]);
            gl.uniform_3_f32(loc("u_color").as_ref(), u.color[0], u.color[1], u.color[2]);
            gl.uniform_3_f32(
                loc("u_offset").as_ref(),
                u.model_offset[0],
                u.model_offset[1],
                u.model_offset[2],
            );
            gl.uniform_1_f32(loc("u_layer").as_ref(), u.layer_height.max(0.01));
            gl.uniform_1_f32(loc("u_show_layers").as_ref(), if u.show_layers { 1.0 } else { 0.0 });

            // Stół i siatka (bez oświetlenia).
            gl.uniform_1_f32(loc("u_lit").as_ref(), 0.0);
            gl.bind_vertex_array(Some(self.line_vao));
            gl.draw_arrays(glow::LINES, 0, self.line_count);

            // Model.
            gl.uniform_1_f32(loc("u_lit").as_ref(), 1.0);
            gl.enable(glow::POLYGON_OFFSET_FILL);
            gl.polygon_offset(1.0, 1.0);
            gl.bind_vertex_array(Some(self.mesh_vao));
            gl.draw_arrays(glow::TRIANGLES, 0, self.mesh_count);
            gl.disable(glow::POLYGON_OFFSET_FILL);

            gl.bind_vertex_array(None);
            gl.use_program(None);
            gl.disable(glow::DEPTH_TEST);
            gl.enable(glow::BLEND);
        }
    }

    pub fn destroy(&self, gl: &glow::Context) {
        unsafe {
            gl.delete_program(self.program);
            gl.delete_vertex_array(self.mesh_vao);
            gl.delete_vertex_array(self.line_vao);
            gl.delete_buffer(self.mesh_vbo);
            gl.delete_buffer(self.line_vbo);
        }
    }
}
