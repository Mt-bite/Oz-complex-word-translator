//! Minecraft Dungeons Raven rig & facial expressions (`src/raven/RavenRig.js`, `Raven.js`, `RavenFace.js`).

use std::f32::consts::{FRAC_PI_2, PI};

use crate::render3d::{Mat4, Mesh, Surface, Texture, Tri, Vec3};

use super::{
    clamp01, damp, euler_xyz, fill_rect, transform_mesh, AtlasPatch, Expression, FaceState, Mob,
    Pose,
};

const RAVEN_PNG: &[u8] = include_bytes!("../../../assets/models/raven.png");

const RAVEN_HEIGHT: f32 = 1.25;
const HOVER: f32 = 0.28;
const MODEL_PIXEL_HEIGHT: f32 = 11.5;
const TEX_SIZE: f32 = 64.0;
const DEG: f32 = PI / 180.0;
const FLAP_SPEED: f32 = 13.0;

// Raven eye & face atlas region (`RavenFace.js`).
const FX: u32 = 2;
const FY: u32 = 35;
const FW: u32 = 6;
const FH: u32 = 4;
const EYE_R: u32 = 3;
const EYE_L: u32 = 6;
const EYE_Y: u32 = 36;

const PINK: [u8; 3] = [0xef, 0x6f, 0x8c];
const PINK_LIGHT: [u8; 3] = [0xff, 0xd0, 0xdb];
const TEAR: [u8; 3] = [0x6f, 0xd0, 0xff];
const HAPPY_GLINT: [u8; 3] = [0xd8, 0xe3, 0xff];
const DARK: [u8; 3] = [0x1d, 0x22, 0x35];
const LID: [u8; 3] = [0x15, 0x19, 0x28];

fn map_uv(rect: [f32; 4], su: f32, sv: f32) -> [f32; 2] {
    let [u0, v0, u1, v1] = rect;
    [(u0 + su * (u1 - u0)) / TEX_SIZE, (v1 + sv * (v0 - v1)) / TEX_SIZE]
}

fn push_quad(tris: &mut Vec<Tri>, p: [Vec3; 4], normal: Vec3, rect: [f32; 4]) {
    // Corner order matches Three.js BoxGeometry/PlaneGeometry: v0=(0,1), v1=(1,1), v2=(0,0), v3=(1,0).
    let uv = [
        map_uv(rect, 0.0, 1.0),
        map_uv(rect, 1.0, 1.0),
        map_uv(rect, 0.0, 0.0),
        map_uv(rect, 1.0, 0.0),
    ];
    tris.push(Tri {
        pos: [p[0], p[2], p[1]],
        uv: [uv[0], uv[2], uv[1]],
        normal: [normal, normal, normal],
    });
    tris.push(Tri {
        pos: [p[2], p[3], p[1]],
        uv: [uv[2], uv[3], uv[1]],
        normal: [normal, normal, normal],
    });
}

fn box_uv_faces(x: f32, y: f32, z: f32, dx: f32, dy: f32, dz: f32, size_add: f32, faces: [[f32; 4]; 6]) -> Mesh {
    let cx = x + dx * 0.5;
    let cy = y + dy * 0.5;
    let cz = z + dz * 0.5;
    let hx = (dx + size_add * 2.0) * 0.5;
    let hy = (dy + size_add * 2.0) * 0.5;
    let hz = (dz + size_add * 2.0) * 0.5;

    let mut tris = Vec::with_capacity(12);
    // +X (East)
    push_quad(
        &mut tris,
        [
            Vec3::new(cx + hx, cy + hy, cz + hz),
            Vec3::new(cx + hx, cy + hy, cz - hz),
            Vec3::new(cx + hx, cy - hy, cz + hz),
            Vec3::new(cx + hx, cy - hy, cz - hz),
        ],
        Vec3::new(1.0, 0.0, 0.0),
        faces[0],
    );
    // -X (West)
    push_quad(
        &mut tris,
        [
            Vec3::new(cx - hx, cy + hy, cz - hz),
            Vec3::new(cx - hx, cy + hy, cz + hz),
            Vec3::new(cx - hx, cy - hy, cz - hz),
            Vec3::new(cx - hx, cy - hy, cz + hz),
        ],
        Vec3::new(-1.0, 0.0, 0.0),
        faces[1],
    );
    // +Y (Up)
    push_quad(
        &mut tris,
        [
            Vec3::new(cx - hx, cy + hy, cz - hz),
            Vec3::new(cx + hx, cy + hy, cz - hz),
            Vec3::new(cx - hx, cy + hy, cz + hz),
            Vec3::new(cx + hx, cy + hy, cz + hz),
        ],
        Vec3::new(0.0, 1.0, 0.0),
        faces[2],
    );
    // -Y (Down)
    push_quad(
        &mut tris,
        [
            Vec3::new(cx - hx, cy - hy, cz + hz),
            Vec3::new(cx + hx, cy - hy, cz + hz),
            Vec3::new(cx - hx, cy - hy, cz - hz),
            Vec3::new(cx + hx, cy - hy, cz - hz),
        ],
        Vec3::new(0.0, -1.0, 0.0),
        faces[3],
    );
    // +Z (South)
    push_quad(
        &mut tris,
        [
            Vec3::new(cx - hx, cy + hy, cz + hz),
            Vec3::new(cx + hx, cy + hy, cz + hz),
            Vec3::new(cx - hx, cy - hy, cz + hz),
            Vec3::new(cx + hx, cy - hy, cz + hz),
        ],
        Vec3::new(0.0, 0.0, 1.0),
        faces[4],
    );
    // -Z (North)
    push_quad(
        &mut tris,
        [
            Vec3::new(cx + hx, cy + hy, cz - hz),
            Vec3::new(cx - hx, cy + hy, cz - hz),
            Vec3::new(cx + hx, cy - hy, cz - hz),
            Vec3::new(cx - hx, cy - hy, cz - hz),
        ],
        Vec3::new(0.0, 0.0, -1.0),
        faces[5],
    );

    Mesh {
        triangles: tris,
        texture_id: 0,
        alpha_test: true,
        double_sided: false,
    }
}

fn box_offset(x: f32, y: f32, z: f32, dx: f32, dy: f32, dz: f32, u: f32, v: f32) -> Mesh {
    let faces = [
        [u, v + dz, u + dz, v + dz + dy],                         // +X
        [u + dz + dx, v + dz, u + 2.0 * dz + dx, v + dz + dy],    // -X
        [u + dz, v, u + dz + dx, v + dz],                         // +Y
        [u + dz + dx, v, u + dz + 2.0 * dx, v + dz],              // -Y
        [u + 2.0 * dz + dx, v + dz, u + 2.0 * dz + 2.0 * dx, v + dz + dy], // +Z
        [u + dz, v + dz, u + dz + dx, v + dz + dy],               // -Z
    ];
    box_uv_faces(x, y, z, dx, dy, dz, 0.0, faces)
}

fn cem_plane(x: f32, y: f32, z: f32, dx: f32, dy: f32, dz: f32, rect: [f32; 4], flip_north: bool) -> Mesh {
    let cx = x + dx * 0.5;
    let cy = y + dy * 0.5;
    let cz = z + dz * 0.5;
    let w = if dx == 0.0 { dz } else { dx };
    let hw = w * 0.5;
    let hh = dy * 0.5;
    let mut tris = Vec::with_capacity(2);
    push_quad(
        &mut tris,
        [
            Vec3::new(-hw, hh, 0.0),
            Vec3::new(hw, hh, 0.0),
            Vec3::new(-hw, -hh, 0.0),
            Vec3::new(hw, -hh, 0.0),
        ],
        Vec3::new(0.0, 0.0, 1.0),
        rect,
    );
    let mut mesh = Mesh {
        triangles: tris,
        texture_id: 0,
        alpha_test: true,
        double_sided: true,
    };
    let rot_y = if dx == 0.0 {
        -FRAC_PI_2
    } else if flip_north {
        PI
    } else {
        0.0
    };
    let m = Mat4::translation(cx, cy, cz).mul(&Mat4::rotation_y(rot_y));
    transform_mesh(&mut mesh, &m);
    mesh
}

fn merge_meshes(target: &mut Vec<Mesh>, mut m: Mesh) {
    if let Some(existing) = target
        .iter_mut()
        .find(|e| e.alpha_test == m.alpha_test && e.double_sided == m.double_sided)
    {
        existing.triangles.append(&mut m.triangles);
    } else {
        target.push(m);
    }
}

#[derive(PartialEq, Eq, Default)]
struct RavenFaceKey {
    open_l: i32,
    open_r: i32,
    happy: bool,
    heart: bool,
    brow: i8,
    tears: bool,
    sweat: bool,
    angry: bool,
}

struct RavenFace {
    base: AtlasPatch,
    last_key: Option<RavenFaceKey>,
}

impl RavenFace {
    fn new(tex: &Texture) -> Self {
        Self {
            base: AtlasPatch::capture(tex, FX, FY, FW, FH),
            last_key: None,
        }
    }

    fn apply(&mut self, tex: &mut Texture, face: &FaceState) {
        let c = face.params();
        let blink = face.blink_factor;
        let q = |v: f32| (v * 2.0).round() as i32;
        let key = RavenFaceKey {
            open_l: q((c.eye_open[0] * blink).min(1.0)),
            open_r: q((c.eye_open[1] * blink).min(1.0)),
            happy: c.happy > 0.5 || c.squeeze > 0.5,
            heart: c.heart > 0.5,
            brow: if c.brow > 0.4 {
                1
            } else if c.brow < -0.4 {
                -1
            } else {
                0
            },
            tears: c.tears > 0.4,
            sweat: c.sweat > 0.4,
            angry: c.brow > 0.6 && c.mouth_curve < 0.0,
        };
        if self.last_key.as_ref() == Some(&key) {
            return;
        }
        self.base.restore(tex);

        let draw_eye = |tex: &mut Texture, x: u32, open_q: i32| {
            let open = open_q as f32 / 2.0;
            if key.heart {
                fill_rect(tex, x, EYE_Y, 1, 1, PINK);
                fill_rect(tex, if x == EYE_R { 2 } else { 7 }, EYE_Y, 1, 1, PINK_LIGHT);
            } else if key.happy {
                fill_rect(tex, x, EYE_Y, 1, 1, HAPPY_GLINT);
            } else if open <= 0.25 {
                fill_rect(tex, x, EYE_Y, 1, 1, LID);
            } else if key.angry {
                fill_rect(tex, x, EYE_Y, 1, 1, [0xe6, 0x3b, 0x4b]);
                fill_rect(tex, if x == EYE_R { 2 } else { 7 }, EYE_Y, 1, 1, [0xff, 0x98, 0xa4]);
            }
        };
        draw_eye(tex, EYE_R, key.open_r);
        draw_eye(tex, EYE_L, key.open_l);

        if key.brow > 0 {
            fill_rect(tex, EYE_R, EYE_Y - 1, 1, 1, DARK);
            fill_rect(tex, EYE_L, EYE_Y - 1, 1, 1, DARK);
        } else if key.brow < 0 {
            fill_rect(tex, 2, EYE_Y - 1, 1, 1, DARK);
            fill_rect(tex, 7, EYE_Y - 1, 1, 1, DARK);
        }
        if key.tears {
            fill_rect(tex, EYE_R, EYE_Y + 1, 1, 1, TEAR);
            fill_rect(tex, EYE_L, EYE_Y + 1, 1, 1, TEAR);
        }
        if key.sweat {
            fill_rect(tex, 7, EYE_Y - 1, 1, 1, TEAR);
        }

        self.last_key = Some(key);
    }
}

pub struct Raven {
    tex: Texture,
    face_painter: RavenFace,
    face: FaceState,
    unit: f32,

    body_meshes: Vec<Mesh>,
    head_meshes: Vec<Mesh>,
    crest_meshes: Vec<Mesh>,
    wing_r_meshes: Vec<Mesh>,
    wing_l_meshes: Vec<Mesh>,
    tail_meshes: Vec<Mesh>,
    leg_r_meshes: Vec<Mesh>,
    leg_l_meshes: Vec<Mesh>,

    // Runtime animation state
    time: f32,
    flap_phase: f32,
    grounded: f32,
    walk_amount: f32,
    walk_phase: f32,
    hips_y: f32,
    torso_rot: [f32; 3],
    torso_scale: [f32; 3],
    body_rot_x: f32,
    head_rot: [f32; 3],
    crest_rot_x: f32,
    wing_r_rot: [f32; 3],
    wing_l_rot: [f32; 3],
    tail_rot_x: f32,
    leg_r_rot_x: f32,
    leg_l_rot_x: f32,
    pose: Pose,
}

impl Raven {
    pub fn new() -> Self {
        let tex = Texture::from_png_bytes(RAVEN_PNG);
        let face_painter = RavenFace::new(&tex);
        let unit = RAVEN_HEIGHT / MODEL_PIXEL_HEIGHT;

        // Body & back feather
        let mut body_meshes = Vec::new();
        merge_meshes(&mut body_meshes, box_offset(-1.5, -0.5, -2.5, 3.0, 6.0, 3.0, 2.0, 8.0));
        let mut back_feather = cem_plane(-1.0, -5.0, 0.0, 3.0, 5.0, 0.0, [18.0, 43.0, 15.0, 48.0], true);
        let bf_m = Mat4::translation(-0.5, -0.5, 0.5).mul(&Mat4::rotation_x(-45.0 * DEG));
        transform_mesh(&mut back_feather, &bf_m);
        merge_meshes(&mut body_meshes, back_feather);

        // Head & beak
        let mut head_meshes = Vec::new();
        merge_meshes(&mut head_meshes, box_offset(-1.0, -1.0, -1.0, 2.0, 3.0, 2.0, 2.0, 34.0));
        merge_meshes(&mut head_meshes, box_offset(-1.0, 2.0, -3.0, 2.0, 1.0, 4.0, 10.0, 32.0));
        merge_meshes(&mut head_meshes, box_offset(-0.5, 0.0, -3.0, 1.0, 2.0, 2.0, 10.0, 38.0));
        merge_meshes(
            &mut head_meshes,
            box_uv_faces(
                -0.5,
                1.0,
                -4.95,
                1.0,
                1.0,
                2.0,
                -0.01,
                [
                    [18.0, 40.0, 20.0, 41.0], // +X (East)
                    [18.0, 41.0, 20.0, 42.0], // -X (West)
                    [19.0, 42.0, 18.0, 40.0], // +Y (Up)
                    [20.0, 40.0, 19.0, 42.0], // -Y (Down)
                    [17.0, 41.0, 18.0, 42.0], // +Z (South)
                    [17.0, 41.0, 18.0, 42.0], // -Z (North)
                ],
            ),
        );

        // Crest (textureOffset [2, 53], dx == 0 -> [2, 57, 6, 60])
        let mut crest_meshes = Vec::new();
        merge_meshes(&mut crest_meshes, cem_plane(0.0, -1.0, 0.0, 0.0, 3.0, 4.0, [2.0, 57.0, 6.0, 60.0], false));

        // Wings
        let make_wing = |feather_offset_x: f32, feather_uv: [f32; 4]| -> Vec<Mesh> {
            let mut meshes = Vec::new();
            let rot_m = Mat4::translation(0.0, -2.5, 0.0).mul(&Mat4::rotation_y(-PI));
            let mut wing_box = box_offset(-0.5, -2.5, -1.5, 1.0, 5.0, 3.0, 19.0, 8.0);
            transform_mesh(&mut wing_box, &rot_m);
            merge_meshes(&mut meshes, wing_box);

            let fm = rot_m.mul(&Mat4::translation(feather_offset_x, 0.0, 0.0));
            let mut f1 = cem_plane(-0.5, -8.5, -1.5, 0.0, 6.0, 3.0, feather_uv, false);
            transform_mesh(&mut f1, &fm);
            merge_meshes(&mut meshes, f1);

            let mut f2 = cem_plane(-0.5, -4.5, -4.5, 0.0, 7.0, 3.0, [28.0, 43.0, 31.0, 50.0], false);
            transform_mesh(&mut f2, &fm);
            merge_meshes(&mut meshes, f2);
            meshes
        };
        let wing_r_meshes = make_wing(0.0, [19.0, 48.0, 22.0, 54.0]);
        let wing_l_meshes = make_wing(1.0, [23.0, 48.0, 26.0, 54.0]);

        // Tail
        let mut tail_meshes = Vec::new();
        merge_meshes(&mut tail_meshes, box_offset(-1.5, -3.0, -1.0, 3.0, 4.0, 1.0, 22.0, 1.0));
        merge_meshes(&mut tail_meshes, cem_plane(-1.5, -8.0, 0.0, 3.0, 5.0, 0.0, [30.0, 38.0, 27.0, 43.0], true));

        // Legs
        let leg_uv = [17.0, 19.0, 18.0, 21.0];
        let foot_uv = [16.0, 18.0, 17.0, 19.0];
        let leg_box = box_uv_faces(
            -0.5,
            -2.0,
            -0.5,
            1.0,
            2.0,
            1.0,
            0.0,
            [leg_uv, leg_uv, foot_uv, foot_uv, leg_uv, leg_uv],
        );
        let leg_r_meshes = vec![leg_box.clone()];
        let leg_l_meshes = vec![leg_box];

        Self {
            tex,
            face_painter,
            face: FaceState::new(),
            unit,
            body_meshes,
            head_meshes,
            crest_meshes,
            wing_r_meshes,
            wing_l_meshes,
            tail_meshes,
            leg_r_meshes,
            leg_l_meshes,
            time: 0.0,
            flap_phase: 0.0,
            grounded: 0.0,
            walk_amount: 0.0,
            walk_phase: 0.0,
            hips_y: HOVER,
            torso_rot: [0.0; 3],
            torso_scale: [1.0, 1.0, 1.0],
            body_rot_x: -0.32,
            head_rot: [0.32, 0.0, 0.0],
            crest_rot_x: 15.0 * DEG,
            wing_r_rot: [-0.06, 0.0, 1.28],
            wing_l_rot: [-0.06, 0.0, -1.28],
            tail_rot_x: -0.75,
            leg_r_rot_x: -0.65,
            leg_l_rot_x: -0.65,
            pose: Pose::default(),
        }
    }

    fn model_matrix(&self, root: &Mat4) -> Mat4 {
        let hips = Mat4::translation(0.0, self.hips_y, 0.0);
        let torso = euler_xyz(self.torso_rot[0], self.torso_rot[1], self.torso_rot[2]).mul(
            &Mat4::scale(self.torso_scale[0], self.torso_scale[1], self.torso_scale[2]),
        );
        let model = Mat4::rotation_y(PI).mul(&Mat4::scale(self.unit, self.unit, self.unit));
        root.mul(&hips).mul(&torso).mul(&model)
    }

    fn body_matrix(&self, model: &Mat4) -> Mat4 {
        model
            .mul(&Mat4::translation(0.0, 2.0, 0.0))
            .mul(&Mat4::rotation_x(self.body_rot_x))
    }

    fn head_matrix(&self, body: &Mat4) -> Mat4 {
        body.mul(&Mat4::translation(0.0, 5.5, -0.5)).mul(&euler_xyz(
            self.head_rot[0],
            self.head_rot[1],
            self.head_rot[2],
        ))
    }
}

impl Mob for Raven {
    fn height(&self) -> f32 {
        RAVEN_HEIGHT
    }

    fn half_width(&self) -> f32 {
        0.7
    }

    fn emote_lift(&self) -> f32 {
        0.72
    }

    fn set_expression(&mut self, e: Expression) {
        self.face.set_expression(e);
        self.face_painter.apply(&mut self.tex, &self.face);
    }

    fn apply_pose(
        &mut self,
        p: &Pose,
        breath: f32,
        walk_amount: f32,
        walk_phase: f32,
        lean: f32,
        climb: f32,
    ) {
        let sit = clamp01(p.sit);
        self.grounded = sit;
        self.walk_amount = walk_amount;
        self.walk_phase = walk_phase;
        self.pose = *p;

        let bob = (self.flap_phase + FRAC_PI_2).sin() * 0.03 * (1.0 - sit);
        self.hips_y = HOVER * (1.0 - sit) + p.body_y.max(0.0) + bob;
        self.torso_scale = [1.0 + breath * 0.004, 1.0 + breath * 0.01, 1.0];
        self.torso_rot = [
            (p.torso_pitch * 0.25) * (1.0 - 0.5 * sit) + lean * 0.45 - climb * 0.12,
            p.torso_yaw,
            p.torso_roll,
        ];
    }

    fn animate(&mut self, dt: f32) {
        self.time += dt;
        self.face.update(dt);
        let p = &self.pose;

        let flying = 1.0 - self.grounded;
        let body_tilt = -0.14 * self.grounded - 0.32 * flying;
        self.body_rot_x = body_tilt;

        self.head_rot[0] = damp(self.head_rot[0], -p.head_pitch * 0.75 - body_tilt, 10.0, dt);
        self.head_rot[1] = damp(self.head_rot[1], p.head_yaw * 0.75, 10.0, dt);
        self.head_rot[2] = damp(self.head_rot[2], -p.head_roll * 0.75, 10.0, dt);

        let move_amt = self.walk_amount;
        let flap_rate = FLAP_SPEED * (0.15 + 0.85 * flying) + move_amt * 2.5;
        self.flap_phase += dt * flap_rate;

        let flap = self.flap_phase.sin() * (0.02 * self.grounded + 0.58 * flying);
        let fold_back = 0.68 * self.grounded + 0.06 * flying;
        let spread_base = 1.28 * flying + 0.05 * self.grounded;
        let spread_r = (spread_base + flap + p.arm_raise_r * 0.35 + p.arm_swing_r * 0.2).clamp(0.02, 1.92);
        let spread_l = (spread_base + flap + p.arm_raise_l * 0.35 + p.arm_swing_l * 0.2).clamp(0.02, 1.92);

        self.wing_r_rot = [-(fold_back - clamp01(p.arm_raise_r) * 0.35), 0.0, spread_r];
        self.wing_l_rot = [-(fold_back - clamp01(p.arm_raise_l) * 0.35), 0.0, -spread_l];

        self.tail_rot_x = -(0.95 * self.grounded + 0.75 * flying) + (self.time * 2.4).sin() * 0.06;
        self.crest_rot_x = 0.26 + (self.time * 3.1).sin() * 0.04 - p.head_pitch * 0.15;

        let step = self.walk_phase.sin() * 0.55 * move_amt * self.grounded;
        self.leg_r_rot_x = -0.65 * flying + step - p.leg_swing_r * 0.7;
        self.leg_l_rot_x = -0.65 * flying - step - p.leg_swing_l * 0.7;

        self.face_painter.apply(&mut self.tex, &self.face);
    }

    fn head_world_pos(&self, root: &Mat4) -> Vec3 {
        let model = self.model_matrix(root);
        let body = self.body_matrix(&model);
        let head = self.head_matrix(&body);
        head.transform_point(Vec3::new(0.0, 0.0, 0.0))
    }

    fn render(&self, surface: &mut Surface, root: &Mat4, view_proj: &Mat4) {
        let textures = std::slice::from_ref(&self.tex);
        let model = self.model_matrix(root);
        let body = self.body_matrix(&model);
        let head = self.head_matrix(&body);
        let crest = head
            .mul(&Mat4::translation(0.0, 2.0, -2.0))
            .mul(&Mat4::rotation_x(self.crest_rot_x));
        let wing_r = body
            .mul(&Mat4::translation(1.5, 5.1, -0.8))
            .mul(&euler_xyz(self.wing_r_rot[0], self.wing_r_rot[1], self.wing_r_rot[2]));
        let wing_l = body
            .mul(&Mat4::translation(-1.5, 5.1, -0.8))
            .mul(&euler_xyz(self.wing_l_rot[0], self.wing_l_rot[1], self.wing_l_rot[2]));
        let tail = body
            .mul(&Mat4::translation(0.0, 0.9, 1.2))
            .mul(&Mat4::rotation_x(self.tail_rot_x));
        let leg_r = model
            .mul(&Mat4::translation(-1.0, 2.0, -1.0))
            .mul(&Mat4::rotation_x(self.leg_r_rot_x));
        let leg_l = model
            .mul(&Mat4::translation(1.0, 2.0, -1.0))
            .mul(&Mat4::rotation_x(self.leg_l_rot_x));

        let draw_list = |surface: &mut Surface, meshes: &[Mesh], m: &Mat4| {
            for mesh in meshes {
                surface.draw_mesh(mesh, m, view_proj, textures);
            }
        };

        draw_list(surface, &self.body_meshes, &body);
        draw_list(surface, &self.head_meshes, &head);
        draw_list(surface, &self.crest_meshes, &crest);
        draw_list(surface, &self.wing_r_meshes, &wing_r);
        draw_list(surface, &self.wing_l_meshes, &wing_l);
        draw_list(surface, &self.tail_meshes, &tail);
        draw_list(surface, &self.leg_r_meshes, &leg_r);
        draw_list(surface, &self.leg_l_meshes, &leg_l);
    }
}
