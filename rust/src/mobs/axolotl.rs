//! Minecraft Axolotl rig & AxolotlFace expressions (`src/axolotl/AxolotlRig.js`, `Axolotl.js`, `AxolotlFace.js`).

use std::f32::consts::PI;

use crate::render3d::{Mat4, Mesh, Surface, Texture, Vec3};

use super::{
    clamp01, damp, euler_xyz, fill_rect, load_glb_parts, mesh_bbox, translate_mesh, AtlasPatch,
    Expression, FaceState, Mob, Pose,
};

const AXOLOTL_GLB: &[u8] = include_bytes!("../../../assets/models/axolotl.glb");

const AXOLOTL_HEIGHT: f32 = 1.25;
const HOVER: f32 = 0.3;
const BODY_HEIGHT: f32 = 0.34;

// Face atlas region (`src/axolotl/AxolotlFace.js`): columns 4-13, rows 53-57.
const FX: u32 = 4;
const FY: u32 = 53;
const FW: u32 = 10;
const FH: u32 = 5;
const EYE_L: u32 = 4;
const EYE_R: u32 = 12;

const PINK: [u8; 3] = [0xef, 0x6f, 0x8c];
const TEAR: [u8; 3] = [0x6f, 0xd0, 0xff];
const DARK: [u8; 3] = [0x4a, 0x16, 0x36];
const LID: [u8; 3] = [0xb0, 0x4a, 0x7c];

fn match_axolotl_part(name: &str) -> Option<&'static str> {
    let (prefix, suffix) = name.rsplit_once('_')?;
    if suffix.is_empty() || !suffix.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    match prefix {
        "body" => Some("body"),
        "head" => Some("head"),
        "bone3" => Some("bone3"),
        "bone2" => Some("bone2"),
        "bone" => Some("bone"),
        "tail2" => Some("tail2"),
        "tail" => Some("tail"),
        "leg0" => Some("leg0"),
        "leg1" => Some("leg1"),
        "leg2" => Some("leg2"),
        "leg3" => Some("leg3"),
        _ => None,
    }
}

#[derive(PartialEq, Eq)]
enum AxolotlMouth {
    None,
    Open,
    Smile,
    Frown,
}

#[derive(PartialEq, Eq)]
struct AxolotlFaceKey {
    open_l: bool,
    open_r: bool,
    heart: bool,
    brow: i8,
    tears: bool,
    sweat: bool,
    mouth: AxolotlMouth,
}

struct AxolotlFace {
    base: AtlasPatch,
    last_key: Option<AxolotlFaceKey>,
}

impl AxolotlFace {
    fn new(tex: &Texture) -> Self {
        Self {
            base: AtlasPatch::capture(tex, FX, FY, FW, FH),
            last_key: None,
        }
    }

    #[inline]
    fn px(tex: &mut Texture, x: u32, t: u32, color: [u8; 3], w: u32, h: u32) {
        let y = FY + FH - 1 - t - (h - 1);
        fill_rect(tex, x, y, w, h, color);
    }

    fn apply(&mut self, tex: &mut Texture, face: &FaceState) {
        let c = face.params();
        let blink = face.blink_factor;
        let mouth = if c.mouth_open > 0.45 {
            AxolotlMouth::Open
        } else if c.mouth_curve > 0.7 {
            AxolotlMouth::Smile
        } else if c.mouth_curve < -0.3 {
            AxolotlMouth::Frown
        } else {
            AxolotlMouth::None
        };
        let key = AxolotlFaceKey {
            open_l: c.eye_open[0] * blink > 0.25,
            open_r: c.eye_open[1] * blink > 0.25,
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
            mouth,
        };
        if self.last_key.as_ref() == Some(&key) {
            return;
        }
        self.base.restore(tex);

        let draw_eye = |tex: &mut Texture, x: u32, open: bool| {
            if key.heart {
                Self::px(tex, x, 2, PINK, 2, 1);
            } else if !open {
                Self::px(tex, x, 2, LID, 2, 1);
            }
        };
        draw_eye(tex, EYE_L, key.open_l);
        draw_eye(tex, EYE_R, key.open_r);

        if key.brow < 0 {
            Self::px(tex, 4, 1, DARK, 1, 1);
            Self::px(tex, 13, 1, DARK, 1, 1);
        } else if key.brow > 0 {
            Self::px(tex, 5, 1, DARK, 1, 1);
            Self::px(tex, 12, 1, DARK, 1, 1);
        }
        if key.tears {
            Self::px(tex, 5, 3, TEAR, 1, 1);
            Self::px(tex, 12, 3, TEAR, 1, 1);
        }
        if key.sweat {
            Self::px(tex, 12, 0, TEAR, 1, 1);
        }
        match key.mouth {
            AxolotlMouth::None => {}
            AxolotlMouth::Open => Self::px(tex, 8, 3, DARK, 2, 1),
            AxolotlMouth::Smile => {
                Self::px(tex, 7, 3, DARK, 1, 1);
                Self::px(tex, 10, 3, DARK, 1, 1);
                Self::px(tex, 8, 4, DARK, 2, 1);
            }
            AxolotlMouth::Frown => {
                Self::px(tex, 7, 4, DARK, 1, 1);
                Self::px(tex, 10, 4, DARK, 1, 1);
                Self::px(tex, 8, 3, DARK, 2, 1);
            }
        }
        self.last_key = Some(key);
    }
}

struct HingedPart {
    offset: Vec3,
    mesh: Mesh,
}

impl HingedPart {
    fn new(mut mesh: Mesh, point: Vec3, parent_origin: Vec3) -> Self {
        translate_mesh(&mut mesh, point.scale(-1.0));
        Self {
            offset: point.sub(parent_origin),
            mesh,
        }
    }
}

pub struct Axolotl {
    tex: Texture,
    face_painter: AxolotlFace,
    face: FaceState,
    unit: f32,
    model_y: f32,
    leg_length: f32,

    body_mesh: Mesh,
    tail_base_mesh: Mesh,
    tail_tip: HingedPart,
    head_pivot: Vec3,
    head_mesh: Mesh,
    gills: [HingedPart; 3], // [top (bone3), right (bone), left (bone2)]
    legs: [HingedPart; 4],  // [leg0, leg1, leg2, leg3]

    time: f32,
    bob_phase: f32,
    tail_phase: f32,
    paddle_phase: f32,
    grounded: f32,
    walk_amount: f32,
    walk_phase: f32,
    hips_y: f32,
    torso_rot: [f32; 3],
    torso_scale: [f32; 3],
    head_rot: [f32; 3],
    tail_rot_y: f32,
    gill_top_rot_x: f32,
    gill_right_rot_z: f32,
    gill_left_rot_z: f32,
    leg_rot_x: [f32; 4],
    pose: Pose,
}

impl Axolotl {
    pub fn new() -> Self {
        let (mut parts, tex) = load_glb_parts(AXOLOTL_GLB, match_axolotl_part);
        let face_painter = AxolotlFace::new(&tex);

        let body_mesh = parts.remove("body").expect("axolotl body mesh");
        let tail_base_mesh = parts.remove("tail").expect("axolotl tail mesh");
        let (body_min, body_max) = mesh_bbox(&body_mesh);
        let unit = BODY_HEIGHT / (body_max.y - body_min.y).max(1e-5);
        let model_y = -body_min.y * unit;

        let mut head_mesh = parts.remove("head").expect("axolotl head mesh");
        let (h_min, h_max) = mesh_bbox(&head_mesh);
        let neck = Vec3::new(0.0, (h_min.y + h_max.y) * 0.5, h_max.z);
        translate_mesh(&mut head_mesh, neck.scale(-1.0));

        let top_mesh = parts.remove("bone3").expect("axolotl bone3 mesh");
        let (top_min, _) = mesh_bbox(&top_mesh);
        let gill_top = HingedPart::new(top_mesh, Vec3::new(0.0, top_min.y, top_min.z), neck);

        let right_mesh = parts.remove("bone").expect("axolotl bone mesh");
        let (r_min, r_max) = mesh_bbox(&right_mesh);
        let gill_right = HingedPart::new(
            right_mesh,
            Vec3::new(r_min.x, (r_min.y + r_max.y) * 0.5, r_min.z),
            neck,
        );

        let left_mesh = parts.remove("bone2").expect("axolotl bone2 mesh");
        let (l_min, l_max) = mesh_bbox(&left_mesh);
        let gill_left = HingedPart::new(
            left_mesh,
            Vec3::new(l_max.x, (l_min.y + l_max.y) * 0.5, l_min.z),
            neck,
        );

        let zero = Vec3::new(0.0, 0.0, 0.0);
        let mut leg_length = 0.34;
        let mut make_leg = |name: &str| -> HingedPart {
            let m = parts.remove(name).expect("axolotl leg mesh");
            let (bmin, bmax) = mesh_bbox(&m);
            leg_length = (body_min.y - bmin.y) * unit;
            HingedPart::new(
                m,
                Vec3::new((bmin.x + bmax.x) * 0.5, bmax.y, (bmin.z + bmax.z) * 0.5),
                zero,
            )
        };
        let legs = [
            make_leg("leg0"),
            make_leg("leg1"),
            make_leg("leg2"),
            make_leg("leg3"),
        ];

        let tail2_mesh = parts.remove("tail2").expect("axolotl tail2 mesh");
        let (tb_min, tb_max) = mesh_bbox(&tail2_mesh);
        let tail_tip = HingedPart::new(
            tail2_mesh,
            Vec3::new(0.0, (tb_min.y + tb_max.y) * 0.5, tb_min.z),
            zero,
        );

        Self {
            tex,
            face_painter,
            face: FaceState::new(),
            unit,
            model_y,
            leg_length,
            body_mesh,
            tail_base_mesh,
            tail_tip,
            head_pivot: neck,
            head_mesh,
            gills: [gill_top, gill_right, gill_left],
            legs,
            time: 0.0,
            bob_phase: 0.0,
            tail_phase: 0.0,
            paddle_phase: 0.0,
            grounded: 0.0,
            walk_amount: 0.0,
            walk_phase: 0.0,
            hips_y: HOVER,
            torso_rot: [0.0; 3],
            torso_scale: [1.0, 1.0, 1.0],
            head_rot: [0.0; 3],
            tail_rot_y: 0.0,
            gill_top_rot_x: 0.0,
            gill_right_rot_z: 0.08,
            gill_left_rot_z: -0.08,
            leg_rot_x: [-0.9; 4],
            pose: Pose::default(),
        }
    }

    fn model_matrix(&self, root: &Mat4) -> Mat4 {
        let hips = Mat4::translation(0.0, self.hips_y, 0.0);
        let torso = euler_xyz(self.torso_rot[0], self.torso_rot[1], self.torso_rot[2]).mul(
            &Mat4::scale(self.torso_scale[0], self.torso_scale[1], self.torso_scale[2]),
        );
        let model = Mat4::translation(0.0, self.model_y, 0.0)
            .mul(&Mat4::rotation_y(PI))
            .mul(&Mat4::scale(self.unit, self.unit, self.unit));
        root.mul(&hips).mul(&torso).mul(&model)
    }

    fn head_matrix(&self, model: &Mat4) -> Mat4 {
        model
            .mul(&Mat4::translation(
                self.head_pivot.x,
                self.head_pivot.y,
                self.head_pivot.z,
            ))
            .mul(&euler_xyz(
                self.head_rot[0],
                self.head_rot[1],
                self.head_rot[2],
            ))
    }
}

impl Mob for Axolotl {
    fn height(&self) -> f32 {
        AXOLOTL_HEIGHT
    }

    fn half_width(&self) -> f32 {
        0.9
    }

    fn emote_lift(&self) -> f32 {
        0.8
    }

    fn set_expression(&mut self, e: Expression) {
        self.face.set_expression(e);
        self.face_painter.apply(&mut self.tex, &self.face);
    }

    fn alias_state(&self, name: &'static str) -> &'static str {
        if name == "wave" {
            "happy"
        } else {
            name
        }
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

        let bob = self.bob_phase.sin() * 0.035 * (1.0 - sit);
        self.hips_y = HOVER * (1.0 - sit) + self.leg_length * sit + p.body_y + bob;
        self.torso_scale = [1.0 + breath * 0.004, 1.0 + breath * 0.01, 1.0];
        self.torso_rot = [
            p.torso_pitch * (1.0 - 0.6 * sit) + lean * 0.6 - climb * 0.15,
            p.torso_yaw,
            p.torso_roll,
        ];
    }

    fn animate(&mut self, dt: f32) {
        self.time += dt;
        self.bob_phase += dt * 2.6;
        self.face.update(dt);
        let p = &self.pose;

        self.head_rot[0] = damp(self.head_rot[0], -p.head_pitch * 0.7, 9.0, dt);
        self.head_rot[1] = damp(self.head_rot[1], p.head_yaw * 0.7, 9.0, dt);
        self.head_rot[2] = damp(self.head_rot[2], -p.head_roll * 0.7, 9.0, dt);

        let t = self.time;
        let swim = 1.0 - self.grounded;
        let move_amt = self.walk_amount;
        self.tail_phase += dt * (2.2 + 4.0 * move_amt);
        self.paddle_phase += dt * (3.0 + 3.0 * move_amt);

        self.tail_rot_y = self.tail_phase.sin() * (0.12 + 0.3 * move_amt + 0.08 * swim);

        self.gill_top_rot_x = -(t * 2.1).sin() * 0.08 - (p.arm_raise_l + p.arm_raise_r) * 0.15;
        self.gill_right_rot_z = 0.08 + (t * 2.3).sin() * 0.06 + p.arm_raise_r * 0.35 + p.arm_swing_r * 0.25;
        self.gill_left_rot_z =
            -(0.08 + (t * 2.3 + 1.0).sin() * 0.06 + p.arm_raise_l * 0.35 + p.arm_swing_l * 0.25);

        for i in 0..4 {
            let is_left = i == 0 || i == 3;
            let diag = if i == 0 || i == 2 { 0.0 } else { PI };
            let swing = if is_left {
                p.leg_swing_l
            } else {
                p.leg_swing_r
            };
            let paddle = (self.paddle_phase + diag).sin() * (0.25 + 0.2 * move_amt);
            let step = (self.walk_phase + diag).sin() * 0.5 * move_amt;
            self.leg_rot_x[i] = (-0.9 + paddle) * swim + step * self.grounded - swing * 0.8;
        }

        self.face_painter.apply(&mut self.tex, &self.face);
    }

    fn head_world_pos(&self, root: &Mat4) -> Vec3 {
        let model = self.model_matrix(root);
        let head = self.head_matrix(&model);
        head.transform_point(Vec3::new(0.0, 0.0, 0.0))
    }

    fn render(&self, surface: &mut Surface, root: &Mat4, view_proj: &Mat4) {
        let textures = std::slice::from_ref(&self.tex);
        let model = self.model_matrix(root);
        let head = self.head_matrix(&model);

        surface.draw_mesh(&self.body_mesh, &model, view_proj, textures);
        surface.draw_mesh(&self.tail_base_mesh, &model, view_proj, textures);

        let tail_m = model
            .mul(&Mat4::translation(
                self.tail_tip.offset.x,
                self.tail_tip.offset.y,
                self.tail_tip.offset.z,
            ))
            .mul(&Mat4::rotation_y(self.tail_rot_y));
        surface.draw_mesh(&self.tail_tip.mesh, &tail_m, view_proj, textures);

        surface.draw_mesh(&self.head_mesh, &head, view_proj, textures);

        let gill_rots = [
            Mat4::rotation_x(self.gill_top_rot_x),
            Mat4::rotation_z(self.gill_right_rot_z),
            Mat4::rotation_z(self.gill_left_rot_z),
        ];
        for (g, rot) in self.gills.iter().zip(gill_rots.iter()) {
            let m = head
                .mul(&Mat4::translation(g.offset.x, g.offset.y, g.offset.z))
                .mul(rot);
            surface.draw_mesh(&g.mesh, &m, view_proj, textures);
        }

        for (i, l) in self.legs.iter().enumerate() {
            let m = model
                .mul(&Mat4::translation(l.offset.x, l.offset.y, l.offset.z))
                .mul(&Mat4::rotation_x(self.leg_rot_x[i]));
            surface.draw_mesh(&l.mesh, &m, view_proj, textures);
        }
    }
}
