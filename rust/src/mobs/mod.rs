//! Procedural and glTF-backed 3D mob rigs (Raven, Bee, Axolotl) with facial expressions.

mod axolotl;
mod bee;
mod raven;

use std::collections::HashMap;

use crate::render3d::{Mat4, Mesh, Surface, Texture, Tri, Vec3};
use crate::settings::MobKind;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Pose {
    pub sit: f32,
    pub body_y: f32,
    pub crouch: f32,
    pub torso_pitch: f32,
    pub torso_yaw: f32,
    pub torso_roll: f32,
    pub head_pitch: f32,
    pub head_yaw: f32,
    pub head_roll: f32,
    pub arm_raise_l: f32,
    pub arm_raise_r: f32,
    pub arm_swing_l: f32,
    pub arm_swing_r: f32,
    pub elbow_l: f32,
    pub elbow_r: f32,
    pub wrist_l: f32,
    pub wrist_r: f32,
    pub leg_swing_l: f32,
    pub leg_swing_r: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Expression {
    #[default]
    Neutral,
    Happy,
    Uwu,
    Smug,
    Deadpan,
    Nervous,
    Pouty,
    Love,
    Asleep,
    Surprised,
    Curious,
}

pub trait Mob {
    fn height(&self) -> f32;
    fn half_width(&self) -> f32;
    fn emote_lift(&self) -> f32;
    fn set_expression(&mut self, e: Expression);
    fn apply_pose(
        &mut self,
        p: &Pose,
        breath: f32,
        walk_amount: f32,
        walk_phase: f32,
        lean: f32,
        climb: f32,
    );
    fn animate(&mut self, dt: f32);
    fn head_world_pos(&self, root: &Mat4) -> Vec3;
    fn render(&self, surface: &mut Surface, root: &Mat4, view_proj: &Mat4);
    fn alias_state(&self, name: &'static str) -> &'static str {
        name
    }
}

pub fn create_mob(kind: MobKind) -> Box<dyn Mob> {
    match kind {
        MobKind::Raven => Box::new(raven::Raven::new()),
        MobKind::Bee => Box::new(bee::Bee::new()),
        MobKind::Axolotl => Box::new(axolotl::Axolotl::new()),
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct FaceParams {
    pub eye_open: [f32; 2],
    pub happy: f32,
    pub squeeze: f32,
    pub heart: f32,
    pub brow: f32,
    pub blush: f32,
    pub tears: f32,
    pub sweat: f32,
    pub mouth_curve: f32,
    pub mouth_open: f32,
    pub cat: f32,
}

impl FaceParams {
    /// Exact parameter mapping from `src/bee/face/expressions.js`.
    pub(crate) fn from_expression(e: Expression) -> Self {
        let base = Self {
            eye_open: [1.0, 1.0],
            happy: 0.0,
            squeeze: 0.0,
            heart: 0.0,
            brow: 0.0,
            blush: 0.0,
            tears: 0.0,
            sweat: 0.0,
            mouth_curve: 0.45,
            mouth_open: 0.0,
            cat: 0.0,
        };
        match e {
            Expression::Neutral => base,
            Expression::Happy => Self {
                happy: 1.0,
                mouth_curve: 1.0,
                mouth_open: 0.45,
                blush: 0.8,
                ..base
            },
            Expression::Uwu => Self {
                happy: 1.0,
                cat: 1.0,
                blush: 0.9,
                ..base
            },
            Expression::Smug => Self {
                eye_open: [0.42, 0.42],
                brow: 0.2,
                mouth_curve: 0.7,
                blush: 0.25,
                ..base
            },
            Expression::Deadpan => Self {
                eye_open: [0.1, 0.1],
                mouth_curve: 0.0,
                ..base
            },
            Expression::Nervous => Self {
                happy: 1.0,
                mouth_curve: 0.25,
                sweat: 1.0,
                ..base
            },
            Expression::Pouty => Self {
                eye_open: [0.85, 0.85],
                brow: 0.65,
                mouth_curve: -0.35,
                blush: 0.8,
                ..base
            },
            Expression::Love => Self {
                heart: 1.0,
                mouth_curve: 1.0,
                mouth_open: 0.3,
                blush: 1.0,
                ..base
            },
            Expression::Asleep => Self {
                eye_open: [0.0, 0.0],
                mouth_curve: 0.2,
                mouth_open: 0.12,
                ..base
            },
            Expression::Surprised => Self {
                mouth_curve: 0.0,
                mouth_open: 1.0,
                ..base
            },
            Expression::Curious => Self {
                eye_open: [1.0, 0.72],
                brow: 0.15,
                mouth_curve: 0.0,
                mouth_open: 0.18,
                ..base
            },
        }
    }
}

/// Manages expression selection and deterministic periodic blinking matching `FaceDisplay.js`.
pub(crate) struct FaceState {
    pub expression: Expression,
    pub blink_phase: f32,
    pub blink_factor: f32,
    pub next_blink: f32,
    blink_counter: u32,
}

impl FaceState {
    pub(crate) fn new() -> Self {
        Self {
            expression: Expression::Neutral,
            blink_phase: -1.0,
            blink_factor: 1.0,
            next_blink: 2.6,
            blink_counter: 0,
        }
    }

    pub(crate) fn set_expression(&mut self, e: Expression) {
        self.expression = e;
    }

    pub(crate) fn params(&self) -> FaceParams {
        FaceParams::from_expression(self.expression)
    }

    pub(crate) fn update(&mut self, dt: f32) {
        if self.blink_phase < 0.0 {
            self.next_blink -= dt;
            if self.next_blink <= 0.0 {
                self.blink_phase = 0.0;
                self.blink_counter = self.blink_counter.wrapping_add(1);
                // Match occasional double-blink cadence from FaceDisplay.js without external rng.
                self.next_blink = if self.blink_counter % 7 == 0 {
                    0.22
                } else {
                    2.4 + ((self.blink_counter % 4) as f32) * 0.85
                };
            }
        }
        if self.blink_phase < 0.0 {
            self.blink_factor = 1.0;
            return;
        }
        self.blink_phase += dt / 0.18;
        if self.blink_phase >= 1.0 {
            self.blink_phase = -1.0;
            self.blink_factor = 1.0;
        } else {
            self.blink_factor = 1.0 - (self.blink_phase * std::f32::consts::PI).sin();
        }
    }
}

/// Snapshot of a texture sub-rectangle used to restore unmodified base face pixels.
pub(crate) struct AtlasPatch {
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    pixels: Vec<u8>,
}

impl AtlasPatch {
    pub(crate) fn capture(tex: &Texture, x: u32, y: u32, w: u32, h: u32) -> Self {
        let mut pixels = Vec::with_capacity((w * h * 4) as usize);
        for row in y..y + h {
            for col in x..x + w {
                if col < tex.width && row < tex.height {
                    let i = ((row * tex.width + col) * 4) as usize;
                    pixels.extend_from_slice(&tex.rgba[i..i + 4]);
                } else {
                    pixels.extend_from_slice(&[0, 0, 0, 0]);
                }
            }
        }
        Self { x, y, w, h, pixels }
    }

    pub(crate) fn restore(&self, tex: &mut Texture) {
        for dy in 0..self.h {
            let row = self.y + dy;
            if row >= tex.height {
                continue;
            }
            for dx in 0..self.w {
                let col = self.x + dx;
                if col >= tex.width {
                    continue;
                }
                let src = ((dy * self.w + dx) * 4) as usize;
                let dst = ((row * tex.width + col) * 4) as usize;
                tex.rgba[dst..dst + 4].copy_from_slice(&self.pixels[src..src + 4]);
            }
        }
    }
}

#[inline]
pub(crate) fn sample_rgb(tex: &Texture, x: u32, y: u32) -> [u8; 3] {
    if x >= tex.width || y >= tex.height {
        return [0, 0, 0];
    }
    let i = ((y * tex.width + x) * 4) as usize;
    [tex.rgba[i], tex.rgba[i + 1], tex.rgba[i + 2]]
}

#[inline]
pub(crate) fn fill_rect(tex: &mut Texture, x: u32, y: u32, w: u32, h: u32, rgb: [u8; 3]) {
    for row in y..y + h {
        if row >= tex.height {
            continue;
        }
        for col in x..x + w {
            if col >= tex.width {
                continue;
            }
            let i = ((row * tex.width + col) * 4) as usize;
            tex.rgba[i] = rgb[0];
            tex.rgba[i + 1] = rgb[1];
            tex.rgba[i + 2] = rgb[2];
            tex.rgba[i + 3] = 255;
        }
    }
}

#[inline]
pub(crate) fn clamp01(x: f32) -> f32 {
    x.clamp(0.0, 1.0)
}

pub(crate) use crate::damp;

/// Euler XYZ rotation matching Three.js default `Object3D.rotation` (`Rx * Ry * Rz`).
#[inline]
pub(crate) fn euler_xyz(rx: f32, ry: f32, rz: f32) -> Mat4 {
    Mat4::rotation_x(rx)
        .mul(&Mat4::rotation_y(ry))
        .mul(&Mat4::rotation_z(rz))
}

#[inline]
pub(crate) fn mat_from_cols(cols: [[f32; 4]; 4]) -> Mat4 {
    Mat4([
        cols[0][0], cols[0][1], cols[0][2], cols[0][3], cols[1][0], cols[1][1], cols[1][2],
        cols[1][3], cols[2][0], cols[2][1], cols[2][2], cols[2][3], cols[3][0], cols[3][1],
        cols[3][2], cols[3][3],
    ])
}

pub(crate) fn transform_mesh(mesh: &mut Mesh, m: &Mat4) {
    for tri in &mut mesh.triangles {
        for i in 0..3 {
            tri.pos[i] = m.transform_point(tri.pos[i]);
            tri.normal[i] = m.transform_dir(tri.normal[i]).normalize();
        }
    }
}

pub(crate) fn translate_mesh(mesh: &mut Mesh, offset: Vec3) {
    for tri in &mut mesh.triangles {
        for p in &mut tri.pos {
            *p = p.add(offset);
        }
    }
}

pub(crate) fn mesh_bbox(mesh: &Mesh) -> (Vec3, Vec3) {
    let mut min = Vec3::new(f32::INFINITY, f32::INFINITY, f32::INFINITY);
    let mut max = Vec3::new(f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
    for tri in &mesh.triangles {
        for p in &tri.pos {
            min.x = min.x.min(p.x);
            min.y = min.y.min(p.y);
            min.z = min.z.min(p.z);
            max.x = max.x.max(p.x);
            max.y = max.y.max(p.y);
            max.z = max.z.max(p.z);
        }
    }
    (min, max)
}

fn gltf_image_to_texture(img: &gltf::image::Data) -> Texture {
    let pixel_count = (img.width as usize).saturating_mul(img.height as usize);
    let rgba = match img.format {
        gltf::image::Format::R8G8B8A8 => img.pixels.clone(),
        gltf::image::Format::R8G8B8 => {
            let mut out = Vec::with_capacity(pixel_count * 4);
            for px in img.pixels.chunks_exact(3) {
                out.extend_from_slice(&[px[0], px[1], px[2], 255]);
            }
            out
        }
        gltf::image::Format::R8G8 => {
            let mut out = Vec::with_capacity(pixel_count * 4);
            for px in img.pixels.chunks_exact(2) {
                out.extend_from_slice(&[px[0], px[0], px[0], px[1]]);
            }
            out
        }
        gltf::image::Format::R8 => {
            let mut out = Vec::with_capacity(pixel_count * 4);
            for &g in &img.pixels {
                out.extend_from_slice(&[g, g, g, 255]);
            }
            out
        }
        _ => {
            return Texture {
                width: 1,
                height: 1,
                rgba: vec![255, 255, 255, 255],
            };
        }
    };
    let needed = pixel_count.saturating_mul(4);
    if img.width == 0 || img.height == 0 || needed == 0 || rgba.len() < needed {
        return Texture {
            width: 1,
            height: 1,
            rgba: vec![255, 255, 255, 255],
        };
    }
    Texture {
        width: img.width,
        height: img.height,
        rgba,
    }
}

fn extract_gltf_mesh(
    gltf_mesh: gltf::Mesh<'_>,
    world: &Mat4,
    buffers: &[gltf::buffer::Data],
) -> Mesh {
    let mut triangles = Vec::new();
    for prim in gltf_mesh.primitives() {
        if prim.mode() != gltf::mesh::Mode::Triangles {
            continue;
        }
        let reader = prim.reader(|buf| Some(&buffers[buf.index()]));
        let positions: Vec<[f32; 3]> = match reader.read_positions() {
            Some(iter) => iter.collect(),
            None => continue,
        };
        let normals: Vec<[f32; 3]> = reader
            .read_normals()
            .map(|iter| iter.collect())
            .unwrap_or_default();
        let uvs: Vec<[f32; 2]> = reader
            .read_tex_coords(0)
            .map(|tc| tc.into_f32().collect())
            .unwrap_or_default();
        let indices: Vec<u32> = reader
            .read_indices()
            .map(|ind| ind.into_u32().collect())
            .unwrap_or_else(|| (0..positions.len() as u32).collect());

        for tri_idx in indices.chunks_exact(3) {
            let i0 = tri_idx[0] as usize;
            let i1 = tri_idx[1] as usize;
            let i2 = tri_idx[2] as usize;
            if i0 >= positions.len() || i1 >= positions.len() || i2 >= positions.len() {
                continue;
            }
            let p0 = world.transform_point(Vec3::new(
                positions[i0][0],
                positions[i0][1],
                positions[i0][2],
            ));
            let p1 = world.transform_point(Vec3::new(
                positions[i1][0],
                positions[i1][1],
                positions[i1][2],
            ));
            let p2 = world.transform_point(Vec3::new(
                positions[i2][0],
                positions[i2][1],
                positions[i2][2],
            ));
            let face_n = p1.sub(p0).cross(p2.sub(p0)).normalize();
            let get_n = |idx: usize| -> Vec3 {
                normals
                    .get(idx)
                    .map(|n| world.transform_dir(Vec3::new(n[0], n[1], n[2])).normalize())
                    .unwrap_or(face_n)
            };
            let get_uv = |idx: usize| -> [f32; 2] { uvs.get(idx).copied().unwrap_or([0.0, 0.0]) };
            triangles.push(Tri {
                pos: [p0, p1, p2],
                uv: [get_uv(i0), get_uv(i1), get_uv(i2)],
                normal: [get_n(i0), get_n(i1), get_n(i2)],
            });
        }
    }
    Mesh {
        triangles,
        texture_id: 0,
        alpha_test: true,
        double_sided: true,
    }
}

fn find_first_mesh(
    node: gltf::Node<'_>,
    parent_world: &Mat4,
    buffers: &[gltf::buffer::Data],
) -> Option<Mesh> {
    let world = parent_world.mul(&mat_from_cols(node.transform().matrix()));
    if let Some(m) = node.mesh() {
        return Some(extract_gltf_mesh(m, &world, buffers));
    }
    for child in node.children() {
        if let Some(found) = find_first_mesh(child, &world, buffers) {
            return Some(found);
        }
    }
    None
}

/// Imports an embedded GLB, collects the first descendant mesh for each node whose name maps via
/// `match_name`, baked into model space, alongside the model's base color texture.
pub(crate) fn load_glb_parts(
    bytes: &[u8],
    match_name: impl Fn(&str) -> Option<&'static str>,
) -> (HashMap<&'static str, Mesh>, Texture) {
    let (doc, buffers, images) = gltf::import_slice(bytes).expect("valid embedded glb");
    let texture = images
        .first()
        .map(gltf_image_to_texture)
        .unwrap_or(Texture {
            width: 1,
            height: 1,
            rgba: vec![255, 255, 255, 255],
        });

    let mut parts: HashMap<&'static str, Mesh> = HashMap::new();
    let identity = Mat4::identity();
    if let Some(scene) = doc.default_scene().or_else(|| doc.scenes().next()) {
        fn walk(
            node: gltf::Node<'_>,
            parent_world: &Mat4,
            buffers: &[gltf::buffer::Data],
            match_name: &dyn Fn(&str) -> Option<&'static str>,
            parts: &mut HashMap<&'static str, Mesh>,
        ) {
            if let Some(name) = node.name() {
                if let Some(key) = match_name(name) {
                    if !parts.contains_key(key) {
                        if let Some(mesh) = find_first_mesh(node.clone(), parent_world, buffers) {
                            parts.insert(key, mesh);
                        }
                    }
                }
            }
            let world = parent_world.mul(&mat_from_cols(node.transform().matrix()));
            for child in node.children() {
                walk(child, &world, buffers, match_name, parts);
            }
        }
        for node in scene.nodes() {
            walk(node, &identity, &buffers, &match_name, &mut parts);
        }
    }

    (parts, texture)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stage_camera(width: u32, height: u32) -> Mat4 {
        const CAMERA_FOV_DEG: f32 = 28.0;
        const PIXELS_PER_UNIT: f32 = 100.0;
        let aspect = width as f32 / height as f32;
        let half_height = height as f32 / (2.0 * PIXELS_PER_UNIT);
        let cam_z = half_height / (CAMERA_FOV_DEG * 0.5).to_radians().tan();
        let proj = Mat4::perspective(CAMERA_FOV_DEG.to_radians(), aspect, 0.1, 200.0);
        let view = Mat4::look_at(
            Vec3::new(0.0, 0.65, cam_z),
            Vec3::new(0.0, 0.65, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
        );
        proj.mul(&view)
    }

    #[test]
    fn all_three_mobs_load_and_render_opaque_pixels() {
        let vp = stage_camera(180, 200);
        let root = Mat4::identity();
        let pose = Pose::default();
        for kind in [MobKind::Raven, MobKind::Bee, MobKind::Axolotl] {
            let mut mob = create_mob(kind);
            mob.apply_pose(&pose, 0.0, 0.0, 0.0, 0.0, 0.0);
            mob.animate(1.0 / 60.0);
            let mut surface = Surface::new(180, 200);
            mob.render(&mut surface, &root, &vp);

            let mut opaque = 0usize;
            for chunk in surface.bgra.chunks_exact(4) {
                let [b, g, r, a] = [chunk[0], chunk[1], chunk[2], chunk[3]];
                assert!(
                    b <= a && g <= a && r <= a,
                    "{kind:?}: premultiplied invariant violated BGRA=({b}, {g}, {r}, {a})"
                );
                if a == 255 {
                    opaque += 1;
                }
            }
            assert!(
                opaque > 500,
                "{kind:?}: expected > 500 opaque pixels, got {opaque}"
            );
        }
    }

    #[test]
    fn axolotl_aliases_wave_to_happy() {
        assert_eq!(create_mob(MobKind::Axolotl).alias_state("wave"), "happy");
    }

    #[test]
    fn raven_head_world_pos_is_above_root() {
        let mut raven = create_mob(MobKind::Raven);
        raven.apply_pose(&Pose::default(), 0.0, 0.0, 0.0, 0.0, 0.0);
        assert!(raven.head_world_pos(&Mat4::identity()).y > 0.3);
    }

    #[test]
    fn expressions_change_rendered_pixels() {
        let vp = stage_camera(180, 200);
        let root = Mat4::identity();
        for kind in [MobKind::Raven, MobKind::Bee, MobKind::Axolotl] {
            // Turn Raven slightly so its side-mounted eyes face the camera directly.
            let pose = Pose {
                torso_yaw: if kind == MobKind::Raven { 0.85 } else { 0.0 },
                ..Pose::default()
            };
            let mut mob = create_mob(kind);
            mob.apply_pose(&pose, 0.0, 0.0, 0.0, 0.0, 0.0);
            mob.set_expression(Expression::Neutral);
            let mut s_neutral = Surface::new(180, 200);
            mob.render(&mut s_neutral, &root, &vp);

            mob.set_expression(Expression::Love);
            let mut s_love = Surface::new(180, 200);
            mob.render(&mut s_love, &root, &vp);

            mob.set_expression(Expression::Asleep);
            let mut s_asleep = Surface::new(180, 200);
            mob.render(&mut s_asleep, &root, &vp);

            assert_ne!(
                s_neutral.bgra, s_love.bgra,
                "{kind:?}: Love expression did not change rendered pixels"
            );
            assert_ne!(
                s_neutral.bgra, s_asleep.bgra,
                "{kind:?}: Asleep expression did not change rendered pixels"
            );
        }
    }
}
