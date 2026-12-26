//! Pure-Rust CPU 3D software rasterizer targeting premultiplied BGRA buffers
//! suitable for Win32 `UpdateLayeredWindow`.

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    pub fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }

    pub fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }

    pub fn scale(self, s: f32) -> Self {
        Self::new(self.x * s, self.y * s, self.z * s)
    }

    pub fn dot(self, o: Self) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }

    pub fn cross(self, o: Self) -> Self {
        Self::new(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }

    pub fn length(self) -> f32 {
        self.dot(self).sqrt()
    }

    pub fn normalize(self) -> Self {
        let len = self.length();
        if len > 1e-12 {
            self.scale(1.0 / len)
        } else {
            Self::new(0.0, 0.0, 0.0)
        }
    }
}

/// Column-major 4x4 matrix matching Three.js/WebGL convention.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mat4(pub [f32; 16]);

impl Mat4 {
    pub fn identity() -> Self {
        Self([
            1.0, 0.0, 0.0, 0.0, // col 0
            0.0, 1.0, 0.0, 0.0, // col 1
            0.0, 0.0, 1.0, 0.0, // col 2
            0.0, 0.0, 0.0, 1.0, // col 3
        ])
    }

    pub fn translation(x: f32, y: f32, z: f32) -> Self {
        let mut m = Self::identity();
        m.0[12] = x;
        m.0[13] = y;
        m.0[14] = z;
        m
    }

    pub fn rotation_x(rad: f32) -> Self {
        let (s, c) = rad.sin_cos();
        Self([
            1.0, 0.0, 0.0, 0.0, // col 0
            0.0, c, s, 0.0, // col 1
            0.0, -s, c, 0.0, // col 2
            0.0, 0.0, 0.0, 1.0, // col 3
        ])
    }

    pub fn rotation_y(rad: f32) -> Self {
        let (s, c) = rad.sin_cos();
        Self([
            c, 0.0, -s, 0.0, // col 0
            0.0, 1.0, 0.0, 0.0, // col 1
            s, 0.0, c, 0.0, // col 2
            0.0, 0.0, 0.0, 1.0, // col 3
        ])
    }

    pub fn rotation_z(rad: f32) -> Self {
        let (s, c) = rad.sin_cos();
        Self([
            c, s, 0.0, 0.0, // col 0
            -s, c, 0.0, 0.0, // col 1
            0.0, 0.0, 1.0, 0.0, // col 2
            0.0, 0.0, 0.0, 1.0, // col 3
        ])
    }

    pub fn scale(x: f32, y: f32, z: f32) -> Self {
        Self([
            x, 0.0, 0.0, 0.0, // col 0
            0.0, y, 0.0, 0.0, // col 1
            0.0, 0.0, z, 0.0, // col 2
            0.0, 0.0, 0.0, 1.0, // col 3
        ])
    }

    pub fn mul(&self, rhs: &Self) -> Self {
        let a = &self.0;
        let b = &rhs.0;
        let mut out = [0.0f32; 16];
        for col in 0..4 {
            let b_col = col * 4;
            for row in 0..4 {
                out[b_col + row] = a[row] * b[b_col]
                    + a[4 + row] * b[b_col + 1]
                    + a[8 + row] * b[b_col + 2]
                    + a[12 + row] * b[b_col + 3];
            }
        }
        Self(out)
    }

    #[inline]
    fn transform_clip(&self, p: Vec3) -> [f32; 4] {
        let m = &self.0;
        [
            m[0] * p.x + m[4] * p.y + m[8] * p.z + m[12],
            m[1] * p.x + m[5] * p.y + m[9] * p.z + m[13],
            m[2] * p.x + m[6] * p.y + m[10] * p.z + m[14],
            m[3] * p.x + m[7] * p.y + m[11] * p.z + m[15],
        ]
    }

    pub fn transform_point(&self, p: Vec3) -> Vec3 {
        let [x, y, z, w] = self.transform_clip(p);
        if (w - 1.0).abs() > 1e-6 && w.abs() > 1e-8 {
            let inv_w = 1.0 / w;
            Vec3::new(x * inv_w, y * inv_w, z * inv_w)
        } else {
            Vec3::new(x, y, z)
        }
    }

    pub fn transform_dir(&self, d: Vec3) -> Vec3 {
        let m = &self.0;
        Vec3::new(
            m[0] * d.x + m[4] * d.y + m[8] * d.z,
            m[1] * d.x + m[5] * d.y + m[9] * d.z,
            m[2] * d.x + m[6] * d.y + m[10] * d.z,
        )
    }

    pub fn perspective(fov_y_rad: f32, aspect: f32, near: f32, far: f32) -> Self {
        let f = 1.0 / (fov_y_rad * 0.5).tan();
        let nf = 1.0 / (near - far);
        let safe_aspect = if aspect.abs() > 1e-8 { aspect } else { 1.0 };
        Self([
            f / safe_aspect,
            0.0,
            0.0,
            0.0,
            0.0,
            f,
            0.0,
            0.0,
            0.0,
            0.0,
            (far + near) * nf,
            -1.0,
            0.0,
            0.0,
            (2.0 * far * near) * nf,
            0.0,
        ])
    }

    pub fn look_at(eye: Vec3, target: Vec3, up: Vec3) -> Self {
        let f = target.sub(eye).normalize();
        let s = f.cross(up).normalize();
        let u = s.cross(f);
        Self([
            s.x,
            u.x,
            -f.x,
            0.0,
            s.y,
            u.y,
            -f.y,
            0.0,
            s.z,
            u.z,
            -f.z,
            0.0,
            -s.dot(eye),
            -u.dot(eye),
            f.dot(eye),
            1.0,
        ])
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Tri {
    pub pos: [Vec3; 3],
    pub uv: [[f32; 2]; 3],
    pub normal: [Vec3; 3],
}

#[derive(Debug, Clone)]
pub struct Texture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Texture {
    pub fn from_png_bytes(bytes: &[u8]) -> Texture {
        let fallback = || Texture {
            width: 1,
            height: 1,
            rgba: vec![255, 255, 255, 255],
        };

        let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
        decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let Ok(mut reader) = decoder.read_info() else {
            return fallback();
        };
        let mut buf = vec![0u8; reader.output_buffer_size()];
        let Ok(info) = reader.next_frame(&mut buf) else {
            return fallback();
        };
        let raw = &buf[..info.buffer_size()];
        let pixel_count = (info.width as usize).saturating_mul(info.height as usize);
        let rgba = match info.color_type {
            png::ColorType::Rgba => raw.to_vec(),
            png::ColorType::Rgb => {
                let mut out = Vec::with_capacity(pixel_count * 4);
                for px in raw.chunks_exact(3) {
                    out.extend_from_slice(&[px[0], px[1], px[2], 255]);
                }
                out
            }
            png::ColorType::GrayscaleAlpha => {
                let mut out = Vec::with_capacity(pixel_count * 4);
                for px in raw.chunks_exact(2) {
                    out.extend_from_slice(&[px[0], px[0], px[0], px[1]]);
                }
                out
            }
            png::ColorType::Grayscale => {
                let mut out = Vec::with_capacity(pixel_count * 4);
                for &g in raw {
                    out.extend_from_slice(&[g, g, g, 255]);
                }
                out
            }
            png::ColorType::Indexed => return fallback(),
        };

        if info.width == 0 || info.height == 0 || rgba.len() < pixel_count * 4 {
            return fallback();
        }
        Texture {
            width: info.width,
            height: info.height,
            rgba,
        }
    }

    pub fn sample_nearest(&self, u: f32, v: f32) -> [u8; 4] {
        let needed = (self.width as usize)
            .saturating_mul(self.height as usize)
            .saturating_mul(4);
        if self.width == 0 || self.height == 0 || needed == 0 || self.rgba.len() < needed {
            return [255, 255, 255, 255];
        }
        let u_c = if u.is_finite() { u.clamp(0.0, 1.0) } else { 0.0 };
        let v_c = if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 };
        let tx = ((u_c * self.width as f32) as u32).min(self.width - 1);
        let ty = ((v_c * self.height as f32) as u32).min(self.height - 1);
        let idx = ((ty as usize) * (self.width as usize) + (tx as usize)) * 4;
        [
            self.rgba[idx],
            self.rgba[idx + 1],
            self.rgba[idx + 2],
            self.rgba[idx + 3],
        ]
    }
}

#[derive(Debug, Clone)]
pub struct Mesh {
    pub triangles: Vec<Tri>,
    pub texture_id: usize,
    pub alpha_test: bool,
    pub double_sided: bool,
}

#[derive(Debug, Clone)]
pub struct Surface {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
    pub zbuf: Vec<f32>,
}

struct DirLight {
    dir: Vec3,
    rgb: [f32; 3],
}

fn stage_lights() -> [DirLight; 4] {
    // Matches src/core/Stage.js directional light positions, colors, and intensity ratios.
    const SCALE: f32 = 1.0 / 3.0;
    let rgb = |hex: u32, intensity: f32| -> [f32; 3] {
        let s = intensity * SCALE / 255.0;
        [
            ((hex >> 16) & 0xff) as f32 * s,
            ((hex >> 8) & 0xff) as f32 * s,
            (hex & 0xff) as f32 * s,
        ]
    };
    [
        DirLight {
            dir: Vec3::new(-3.5, 6.0, 6.0).normalize(),
            rgb: rgb(0xffffff, 2.2),
        },
        DirLight {
            dir: Vec3::new(5.0, 2.0, 4.0).normalize(),
            rgb: rgb(0xdfe9ff, 0.4),
        },
        DirLight {
            dir: Vec3::new(-5.0, 3.0, -5.0).normalize(),
            rgb: rgb(0x9fe8ff, 1.6),
        },
        DirLight {
            dir: Vec3::new(5.0, 4.0, -5.0).normalize(),
            rgb: rgb(0x9fe8ff, 1.3),
        },
    ]
}

#[inline]
fn compute_lighting(normal: Vec3, lights: &[DirLight; 4]) -> [f32; 3] {
    // Subtle cool-neutral ambient matching Stage.js RoomEnvironment (intensity 0.5).
    let mut r = 0.32f32;
    let mut g = 0.33f32;
    let mut b = 0.35f32;
    for light in lights {
        let ndl = normal.dot(light.dir).max(0.0);
        if ndl > 0.0 {
            r += ndl * light.rgb[0];
            g += ndl * light.rgb[1];
            b += ndl * light.rgb[2];
        }
    }
    [r.min(1.0), g.min(1.0), b.min(1.0)]
}

#[inline]
fn edge(ax: f32, ay: f32, bx: f32, by: f32, px: f32, py: f32) -> f32 {
    (bx - ax) * (py - ay) - (by - ay) * (px - ax)
}

#[inline]
pub(crate) fn blend_premul_pixel_slice(
    dst: &mut [u8],
    dst_w: u32,
    dst_h: u32,
    x: i32,
    y: i32,
    b: u8,
    g: u8,
    r: u8,
    a: u8,
) {
    if a == 0 || x < 0 || y < 0 || (x as u32) >= dst_w || (y as u32) >= dst_h {
        return;
    }
    let idx = ((y as usize) * (dst_w as usize) + (x as usize)) * 4;
    if idx + 3 >= dst.len() {
        return;
    }
    let sa = a as u32;
    let sb = b.min(a) as u32;
    let sg = g.min(a) as u32;
    let sr = r.min(a) as u32;
    let inv_a = 255 - sa;

    let db = dst[idx] as u32;
    let dg = dst[idx + 1] as u32;
    let dr = dst[idx + 2] as u32;
    let da = dst[idx + 3] as u32;

    let oa = (sa + (da * inv_a + 127) / 255).min(255);
    let ob = (sb + (db * inv_a + 127) / 255).min(oa);
    let og = (sg + (dg * inv_a + 127) / 255).min(oa);
    let or = (sr + (dr * inv_a + 127) / 255).min(oa);

    dst[idx] = ob as u8;
    dst[idx + 1] = og as u8;
    dst[idx + 2] = or as u8;
    dst[idx + 3] = oa as u8;
}

impl Surface {
    pub fn new(width: u32, height: u32) -> Self {
        let count = (width as usize).saturating_mul(height as usize);
        Self {
            width,
            height,
            bgra: vec![0; count * 4],
            zbuf: vec![f32::INFINITY; count],
        }
    }

    pub fn clear(&mut self) {
        self.bgra.fill(0);
        self.zbuf.fill(f32::INFINITY);
    }

    pub fn blend_premul_pixel(&mut self, x: i32, y: i32, b: u8, g: u8, r: u8, a: u8) {
        blend_premul_pixel_slice(&mut self.bgra, self.width, self.height, x, y, b, g, r, a);
    }

    pub fn draw_shadow_ellipse(&mut self, cx: f32, cy: f32, rx: f32, ry: f32, opacity: f32) {
        if self.height == 0 {
            return;
        }
        self.draw_shadow_ellipse_clamped(cx, cy, rx, ry, opacity, (self.height - 1) as i32);
    }

    pub fn draw_shadow_ellipse_clamped(
        &mut self,
        cx: f32,
        cy: f32,
        rx: f32,
        ry: f32,
        opacity: f32,
        max_y_inclusive: i32,
    ) {
        if self.width == 0
            || self.height == 0
            || max_y_inclusive < 0
            || !cx.is_finite()
            || !cy.is_finite()
            || rx <= 0.0
            || ry <= 0.0
            || opacity <= 0.0
        {
            return;
        }
        let op = opacity.clamp(0.0, 1.0);
        let min_x = (cx - rx).floor().max(0.0) as i32;
        let max_x = (cx + rx).ceil().min((self.width - 1) as f32) as i32;
        let min_y = (cy - ry).floor().max(0.0) as i32;
        let max_y = (cy + ry)
            .ceil()
            .min((self.height - 1) as f32)
            .min(max_y_inclusive as f32) as i32;
        if max_y < min_y {
            return;
        }

        for y in min_y..=max_y {
            let dy = (y as f32 + 0.5 - cy) / ry;
            let dy2 = dy * dy;
            if dy2 >= 1.0 {
                continue;
            }
            for x in min_x..=max_x {
                let dx = (x as f32 + 0.5 - cx) / rx;
                let d2 = dx * dx + dy2;
                if d2 < 1.0 {
                    let t = 1.0 - d2;
                    let a = (op * t * t * 255.0).round().clamp(0.0, 255.0) as u8;
                    if a > 0 {
                        self.blend_premul_pixel(x, y, 0, 0, 0, a);
                    }
                }
            }
        }
    }

    pub fn paint_hit_pad_ellipse_clamped(
        &mut self,
        cx: f32,
        cy: f32,
        rx: f32,
        ry: f32,
        max_y_inclusive: i32,
    ) {
        if self.width == 0
            || self.height == 0
            || max_y_inclusive < 0
            || !cx.is_finite()
            || !cy.is_finite()
            || rx <= 0.0
            || ry <= 0.0
        {
            return;
        }
        let w = self.width as usize;
        let min_x = (cx - rx).floor().max(0.0) as i32;
        let max_x = (cx + rx).ceil().min((self.width - 1) as f32) as i32;
        let min_y = (cy - ry).floor().max(0.0) as i32;
        let max_y = (cy + ry)
            .ceil()
            .min((self.height - 1) as f32)
            .min(max_y_inclusive as f32) as i32;
        if max_y < min_y {
            return;
        }

        for y in min_y..=max_y {
            let dy = (y as f32 + 0.5 - cy) / ry;
            let dy2 = dy * dy;
            if dy2 > 1.0 {
                continue;
            }
            for x in min_x..=max_x {
                let dx = (x as f32 + 0.5 - cx) / rx;
                if dx * dx + dy2 <= 1.0 {
                    let idx = ((y as usize) * w + (x as usize)) * 4;
                    if self.bgra[idx + 3] == 0 {
                        self.bgra[idx] = 0;
                        self.bgra[idx + 1] = 0;
                        self.bgra[idx + 2] = 0;
                        self.bgra[idx + 3] = 1;
                    }
                }
            }
        }
    }

    pub fn draw_mesh(
        &mut self,
        mesh: &Mesh,
        model: &Mat4,
        view_proj: &Mat4,
        textures: &[Texture],
    ) {
        if self.width == 0 || self.height == 0 {
            return;
        }
        let mvp = view_proj.mul(model);
        let lights = stage_lights();
        let tex = textures.get(mesh.texture_id);
        let wf = self.width as f32;
        let hf = self.height as f32;
        let max_w = (self.width as i32) - 1;
        let max_h = (self.height as i32) - 1;
        let stride = self.width as usize;

        for tri in &mesh.triangles {
            let clip = [
                mvp.transform_clip(tri.pos[0]),
                mvp.transform_clip(tri.pos[1]),
                mvp.transform_clip(tri.pos[2]),
            ];
            if clip[0][3] <= 1e-4 || clip[1][3] <= 1e-4 || clip[2][3] <= 1e-4 {
                continue;
            }

            let inv_w = [1.0 / clip[0][3], 1.0 / clip[1][3], 1.0 / clip[2][3]];
            let ndc_z = [
                clip[0][2] * inv_w[0],
                clip[1][2] * inv_w[1],
                clip[2][2] * inv_w[2],
            ];
            let sx = [
                (clip[0][0] * inv_w[0] * 0.5 + 0.5) * wf,
                (clip[1][0] * inv_w[1] * 0.5 + 0.5) * wf,
                (clip[2][0] * inv_w[2] * 0.5 + 0.5) * wf,
            ];
            let sy = [
                (0.5 - clip[0][1] * inv_w[0] * 0.5) * hf,
                (0.5 - clip[1][1] * inv_w[1] * 0.5) * hf,
                (0.5 - clip[2][1] * inv_w[2] * 0.5) * hf,
            ];

            // With Y flipped downward, CCW front-facing triangles have negative signed area.
            let area = (sx[1] - sx[0]) * (sy[2] - sy[0]) - (sy[1] - sy[0]) * (sx[2] - sx[0]);
            if area.abs() < 1e-6 {
                continue;
            }
            if !mesh.double_sided && area > 0.0 {
                continue;
            }
            let flip_normal = mesh.double_sided && area > 0.0;
            let inv_area = 1.0 / area;

            let min_x = sx[0].min(sx[1]).min(sx[2]).floor().max(0.0) as i32;
            let max_x = sx[0].max(sx[1]).max(sx[2]).ceil().min(max_w as f32) as i32;
            let min_y = sy[0].min(sy[1]).min(sy[2]).floor().max(0.0) as i32;
            let max_y = sy[0].max(sy[1]).max(sy[2]).ceil().min(max_h as f32) as i32;
            if min_x > max_x || min_y > max_y {
                continue;
            }

            let u_over_w = [
                tri.uv[0][0] * inv_w[0],
                tri.uv[1][0] * inv_w[1],
                tri.uv[2][0] * inv_w[2],
            ];
            let v_over_w = [
                tri.uv[0][1] * inv_w[0],
                tri.uv[1][1] * inv_w[1],
                tri.uv[2][1] * inv_w[2],
            ];
            let wn = [
                model.transform_dir(tri.normal[0]).normalize(),
                model.transform_dir(tri.normal[1]).normalize(),
                model.transform_dir(tri.normal[2]).normalize(),
            ];

            for y in min_y..=max_y {
                let py = y as f32 + 0.5;
                let row_offset = (y as usize) * stride;
                for x in min_x..=max_x {
                    let px = x as f32 + 0.5;
                    let w0 = edge(sx[1], sy[1], sx[2], sy[2], px, py) * inv_area;
                    if w0 < 0.0 {
                        continue;
                    }
                    let w1 = edge(sx[2], sy[2], sx[0], sy[0], px, py) * inv_area;
                    if w1 < 0.0 {
                        continue;
                    }
                    let w2 = edge(sx[0], sy[0], sx[1], sy[1], px, py) * inv_area;
                    if w2 < 0.0 {
                        continue;
                    }

                    let z_ndc = w0 * ndc_z[0] + w1 * ndc_z[1] + w2 * ndc_z[2];
                    if !(-1.0..=1.0).contains(&z_ndc) {
                        continue;
                    }
                    let pidx = row_offset + (x as usize);
                    if z_ndc >= self.zbuf[pidx] {
                        continue;
                    }

                    let iw = w0 * inv_w[0] + w1 * inv_w[1] + w2 * inv_w[2];
                    if iw <= 1e-8 {
                        continue;
                    }
                    let w_interp = 1.0 / iw;

                    let u = (w0 * u_over_w[0] + w1 * u_over_w[1] + w2 * u_over_w[2]) * w_interp;
                    let v = (w0 * v_over_w[0] + w1 * v_over_w[1] + w2 * v_over_w[2]) * w_interp;
                    let texel = tex
                        .map(|t| t.sample_nearest(u, v))
                        .unwrap_or([255, 255, 255, 255]);
                    let a = texel[3];
                    if mesh.alpha_test {
                        if a < 128 {
                            continue;
                        }
                    } else if a == 0 {
                        continue;
                    }

                    let p0 = w0 * inv_w[0] * w_interp;
                    let p1 = w1 * inv_w[1] * w_interp;
                    let p2 = w2 * inv_w[2] * w_interp;
                    let mut n = wn[0]
                        .scale(p0)
                        .add(wn[1].scale(p1))
                        .add(wn[2].scale(p2))
                        .normalize();
                    if flip_normal {
                        n = n.scale(-1.0);
                    }

                    let [lr, lg, lb] = compute_lighting(n, &lights);
                    let sr = (texel[0] as f32 * lr).round().clamp(0.0, 255.0) as u32;
                    let sg = (texel[1] as f32 * lg).round().clamp(0.0, 255.0) as u32;
                    let sb = (texel[2] as f32 * lb).round().clamp(0.0, 255.0) as u32;

                    let au = a as u32;
                    let pr = ((sr * au + 127) / 255) as u8;
                    let pg = ((sg * au + 127) / 255) as u8;
                    let pb = ((sb * au + 127) / 255) as u8;

                    if a == 255 {
                        self.zbuf[pidx] = z_ndc;
                        let bi = pidx * 4;
                        self.bgra[bi] = pb;
                        self.bgra[bi + 1] = pg;
                        self.bgra[bi + 2] = pr;
                        self.bgra[bi + 3] = 255;
                    } else {
                        if mesh.alpha_test {
                            self.zbuf[pidx] = z_ndc;
                        }
                        self.blend_premul_pixel(x, y, pb, pg, pr, a);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(surface: &Surface, x: u32, y: u32) -> [u8; 4] {
        let idx = ((y * surface.width + x) * 4) as usize;
        [
            surface.bgra[idx],
            surface.bgra[idx + 1],
            surface.bgra[idx + 2],
            surface.bgra[idx + 3],
        ]
    }

    fn make_quad(z: f32, half: f32) -> Mesh {
        let n = Vec3::new(0.0, 0.0, 1.0);
        let v0 = Vec3::new(-half, -half, z);
        let v1 = Vec3::new(half, -half, z);
        let v2 = Vec3::new(half, half, z);
        let v3 = Vec3::new(-half, half, z);
        Mesh {
            triangles: vec![
                Tri {
                    pos: [v0, v1, v2],
                    uv: [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0]],
                    normal: [n, n, n],
                },
                Tri {
                    pos: [v0, v2, v3],
                    uv: [[0.0, 1.0], [1.0, 0.0], [0.0, 0.0]],
                    normal: [n, n, n],
                },
            ],
            texture_id: 0,
            alpha_test: false,
            double_sided: false,
        }
    }

    fn camera_vp(aspect: f32) -> Mat4 {
        let proj = Mat4::perspective(28.0_f32.to_radians(), aspect, 0.1, 200.0);
        let view = Mat4::look_at(
            Vec3::new(0.0, 0.0, 5.0),
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
        );
        proj.mul(&view)
    }

    fn solid_tex(r: u8, g: u8, b: u8, a: u8) -> Texture {
        Texture {
            width: 1,
            height: 1,
            rgba: vec![r, g, b, a],
        }
    }

    #[test]
    fn premultiplied_bgra_invariant_after_render_and_shadow() {
        let mut surface = Surface::new(64, 64);
        let vp = camera_vp(1.0);
        let tex = Texture {
            width: 2,
            height: 2,
            rgba: vec![
                255, 180, 40, 200, // semi-transparent amber
                120, 200, 255, 128, // semi-transparent cyan
                255, 255, 255, 255, // opaque white
                200, 60, 100, 64, // faint rose
            ],
        };
        let quad = make_quad(0.0, 0.8);
        surface.draw_mesh(&quad, &Mat4::identity(), &vp, &[tex]);
        surface.draw_shadow_ellipse(32.0, 48.0, 20.0, 8.0, 0.28);
        surface.paint_hit_pad_ellipse_clamped(32.0, 32.0, 28.0, 28.0, 63);

        let mut any_opaque_or_semi = false;
        for chunk in surface.bgra.chunks_exact(4) {
            let [b, g, r, a] = [chunk[0], chunk[1], chunk[2], chunk[3]];
            assert!(
                b <= a && g <= a && r <= a,
                "premultiplied invariant violated: BGRA=({b}, {g}, {r}, {a})"
            );
            if a > 1 {
                any_opaque_or_semi = true;
            }
        }
        assert!(any_opaque_or_semi, "expected rendered pixels on surface");
    }

    #[test]
    fn hit_pad_writes_alpha_one_only_on_transparent_pixels() {
        let mut surface = Surface::new(64, 64);
        // Write one opaque pixel inside the pad ellipse.
        surface.blend_premul_pixel(30, 32, 10, 20, 200, 255);
        surface.paint_hit_pad_ellipse_clamped(32.0, 32.0, 16.0, 16.0, 63);

        assert_eq!(pixel(&surface, 32, 32), [0, 0, 0, 1]);
        assert_eq!(pixel(&surface, 30, 32), [10, 20, 200, 255]);
        assert_eq!(pixel(&surface, 0, 0), [0, 0, 0, 0]);
        assert_eq!(pixel(&surface, 63, 63), [0, 0, 0, 0]);
    }

    #[test]
    fn hit_pad_clamped_respects_max_y_row() {
        let mut surface = Surface::new(64, 64);
        surface.paint_hit_pad_ellipse_clamped(32.0, 32.0, 20.0, 24.0, 40);

        assert_eq!(pixel(&surface, 32, 32), [0, 0, 0, 1]);
        assert_eq!(pixel(&surface, 32, 40), [0, 0, 0, 1]);
        for y in 41..64 {
            for x in 0..64 {
                assert_eq!(
                    pixel(&surface, x, y)[3],
                    0,
                    "expected row {y} col {x} to stay click-through below max_y=40"
                );
            }
        }
    }

    #[test]
    fn z_buffer_occludes_far_triangle() {
        let mut surface = Surface::new(64, 64);
        let vp = camera_vp(1.0);
        let n = Vec3::new(0.0, 0.0, 1.0);

        // Draw NEAR red triangle first, then FAR blue triangle second.
        // Without a working z-buffer, blue would overwrite red.
        let near = Mesh {
            triangles: vec![Tri {
                pos: [
                    Vec3::new(-0.8, -0.8, 0.5),
                    Vec3::new(0.8, -0.8, 0.5),
                    Vec3::new(0.0, 0.8, 0.5),
                ],
                uv: [[0.0, 1.0], [1.0, 1.0], [0.5, 0.0]],
                normal: [n, n, n],
            }],
            texture_id: 0,
            alpha_test: false,
            double_sided: false,
        };
        let far = Mesh {
            triangles: vec![Tri {
                pos: [
                    Vec3::new(-0.9, -0.9, -1.0),
                    Vec3::new(0.9, -0.9, -1.0),
                    Vec3::new(0.0, 0.9, -1.0),
                ],
                uv: [[0.0, 1.0], [1.0, 1.0], [0.5, 0.0]],
                normal: [n, n, n],
            }],
            texture_id: 1,
            alpha_test: false,
            double_sided: false,
        };
        let textures = [solid_tex(255, 0, 0, 255), solid_tex(0, 0, 255, 255)];

        surface.draw_mesh(&near, &Mat4::identity(), &vp, &textures);
        surface.draw_mesh(&far, &Mat4::identity(), &vp, &textures);

        let [b, _g, r, a] = pixel(&surface, 32, 32);
        assert_eq!(a, 255);
        assert!(r > b, "expected red near triangle to win z-test: r={r}, b={b}");
    }

    #[test]
    fn alpha_test_discards_transparent_texels() {
        let mut surface = Surface::new(64, 64);
        let vp = camera_vp(1.0);
        // 3x3 texture with transparent hole in center pixel (1, 1).
        let mut rgba = Vec::with_capacity(9 * 4);
        for y in 0..3 {
            for x in 0..3 {
                if x == 1 && y == 1 {
                    rgba.extend_from_slice(&[255, 0, 0, 0]);
                } else {
                    rgba.extend_from_slice(&[0, 200, 0, 255]);
                }
            }
        }
        let tex = Texture {
            width: 3,
            height: 3,
            rgba,
        };
        let mut quad = make_quad(0.0, 0.8);
        quad.alpha_test = true;

        surface.draw_mesh(&quad, &Mat4::identity(), &vp, &[tex]);

        // Center maps to (1, 1) transparent hole -> stays alpha == 0.
        assert_eq!(pixel(&surface, 32, 32)[3], 0);
        // Off-center hits opaque green border -> alpha == 255.
        assert_eq!(pixel(&surface, 18, 32)[3], 255);
    }

    #[test]
    fn from_png_bytes_decodes_rgba_pixels() {
        let mut buf = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut buf, 2, 1);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().expect("png header");
            writer
                .write_image_data(&[255, 0, 0, 255, 0, 128, 255, 128])
                .expect("png data");
        }
        let tex = Texture::from_png_bytes(&buf);
        assert_eq!(tex.width, 2);
        assert_eq!(tex.height, 1);
        assert_eq!(tex.sample_nearest(0.1, 0.5), [255, 0, 0, 255]);
        assert_eq!(tex.sample_nearest(0.9, 0.5), [0, 128, 255, 128]);
    }

    #[test]
    fn shadow_ellipse_clamped_respects_max_y_row() {
        let mut surface = Surface::new(64, 64);
        surface.draw_shadow_ellipse_clamped(32.0, 48.0, 20.0, 20.0, 0.5, 40);

        assert!(pixel(&surface, 32, 36)[3] > 0);
        for y in 41..64 {
            for x in 0..64 {
                assert_eq!(
                    pixel(&surface, x, y)[3],
                    0,
                    "expected shadow row {y} col {x} to stay transparent below max_y=40"
                );
            }
        }
    }

    #[test]
    fn sample_nearest_handles_truncated_texture_without_panic() {
        let tex = Texture {
            width: 4,
            height: 4,
            rgba: vec![1, 2, 3, 255],
        };
        assert_eq!(tex.sample_nearest(0.9, 0.9), [255, 255, 255, 255]);
    }
}
