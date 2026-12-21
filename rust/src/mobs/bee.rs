//! Minecraft Bee rig & PixelFace expressions (`src/bee/BeeRig.js`, `Bee.js`, `PixelFace.js`).

use std::f32::consts::PI;

use crate::render3d::{Mat4, Mesh, Surface, Texture, Vec3};

use super::{
    clamp01, euler_xyz, fill_rect, load_glb_parts, mesh_bbox, sample_rgb, translate_mesh,
    AtlasPatch, Expression, FaceState, Mob, Pose,
};

const BEE_GLB: &[u8] = include_bytes!("../../../assets/models/bee.glb");

const BEE_HEIGHT: f32 = 1.25;
const HOVER: f32 = 0.32;
const BODY_HEIGHT: f32 = 0.7;
const FLAP_SPEED: f32 = 42.0;
const LEG_LENGTH: f32 = 0.2;

const PART_PREFIXES: &[&str] = &[
    "torso",
    "right_antenna",
    "left_antenna",
    "stinger",
    "back_legs",
    "middle_legs",
    "front_legs",
    "right_wing",
    "left_wing",
];

// Face atlas region (`src/bee/face/PixelFace.js`): columns 10-16, rows 47-53.
const FX: u32 = 10;
const FY: u32 = 47;
const FW: u32 = 7;
const FH: u32 = 7;
const EYE_L: u32 = 10;
const EYE_R: u32 = 15;

const PINK: [u8; 3] = [0xef, 0x6f, 0x8c];
const PINK_LIGHT: [u8; 3] = [0xff, 0xd0, 0xdb];
const BLUSH: [u8; 3] = [0xe8, 0x90, 0x5a];
const TEAR: [u8; 3] = [0x6f, 0xd0, 0xff];
const RED: [u8; 3] = [0xd8, 0x30, 0x2a];
const RED_LIGHT: [u8; 3] = [0xff, 0x8a, 0x6b];
const DARK: [u8; 3] = [0x1e, 0x1a, 0x16];
const TEAL_LIGHT: [u8; 3] = [0xbf, 0xf4, 0xf6];

#[derive(PartialEq, Eq)]
enum BeeMouth {
    None,
    Open,
    Smile,
    Frown,
    Cat,
}

#[derive(PartialEq, Eq)]
struct BeeFaceKey {
    open_l: i32,
    open_r: i32,
    happy: bool,
    squeeze: bool,
    heart: bool,
    brow: i8,
    blush: bool,
    tears: bool,
    sweat: bool,
    mouth: BeeMouth,
    angry: bool,
}

struct PixelFace {
    base: AtlasPatch,
    yellow: [u8; 3],
    teal: [u8; 3],
    last_key: Option<BeeFaceKey>,
}

impl PixelFace {
    fn new(tex: &Texture) -> Self {
        Self {
            base: AtlasPatch::capture(tex, FX, FY, FW, FH),
            yellow: sample_rgb(tex, 13, 49),
            teal: sample_rgb(tex, 11, 50),
            last_key: None,
        }
    }

    #[inline]
    fn px(tex: &mut Texture, x: u32, t: u32, color: [u8; 3], w: u32, h: u32) {
        let y = 53 - t - (h - 1);
        fill_rect(tex, x, y, w, h, color);
    }

    fn apply(&mut self, tex: &mut Texture, face: &FaceState) {
        let c = face.params();
        let blink = face.blink_factor;
        let q = |v: f32| (v * 4.0).round() as i32;
        let mouth = if c.mouth_open > 0.45 {
            BeeMouth::Open
        } else if c.mouth_curve > 0.7 {
            BeeMouth::Smile
        } else if c.mouth_curve < -0.3 {
            BeeMouth::Frown
        } else if c.cat > 0.5 {
            BeeMouth::Cat
        } else {
            BeeMouth::None
        };
        let key = BeeFaceKey {
            open_l: q((c.eye_open[0] * blink).min(1.0)),
            open_r: q((c.eye_open[1] * blink).min(1.0)),
            happy: c.happy > 0.5,
            squeeze: c.squeeze > 0.5,
            heart: c.heart > 0.5,
            brow: if c.brow > 0.4 {
                1
            } else if c.brow < -0.4 {
                -1
            } else {
                0
            },
            blush: c.blush > 0.4,
            tears: c.tears > 0.4,
            sweat: c.sweat > 0.4,
            mouth,
            angry: c.brow > 0.6 && c.mouth_curve < 0.0,
        };
        if self.last_key.as_ref() == Some(&key) {
            return;
        }
        self.base.restore(tex);

        let draw_eye = |tex: &mut Texture, x: u32, open_q: i32| {
            let open = open_q as f32 / 4.0;
            let inner = if x == EYE_L { 1 } else { 0 };
            let outer = 1 - inner;
            let teal = if key.angry { RED } else { self.teal };
            let light = if key.angry { RED_LIGHT } else { TEAL_LIGHT };
            Self::px(tex, x, 3, self.yellow, 2, 3);
            if key.heart {
                Self::px(tex, x, 3, PINK, 2, 2);
                Self::px(tex, x + outer, 3, PINK_LIGHT, 1, 1);
            } else if key.happy || key.squeeze {
                Self::px(tex, x, 3, DARK, 2, 1);
                Self::px(tex, x + outer, 4, DARK, 1, 1);
            } else if open <= 0.25 {
                Self::px(tex, x, 5, DARK, 2, 1);
            } else if open <= 0.6 {
                Self::px(tex, x, 4, DARK, 2, 2);
                Self::px(tex, x + inner, 4, teal, 1, 1);
            } else {
                Self::px(tex, x, 3, DARK, 2, 3);
                Self::px(tex, x + inner, 3, teal, 1, 1);
                Self::px(tex, x + inner, 4, light, 1, 1);
            }
        };

        draw_eye(tex, EYE_L, key.open_l);
        draw_eye(tex, EYE_R, key.open_r);

        if key.brow < 0 {
            Self::px(tex, 11, 2, DARK, 1, 1);
            Self::px(tex, 15, 2, DARK, 1, 1);
        } else if key.brow > 0 {
            Self::px(tex, 10, 2, DARK, 1, 1);
            Self::px(tex, 16, 2, DARK, 1, 1);
        }
        if key.blush {
            Self::px(tex, 10, 6, BLUSH, 1, 1);
            Self::px(tex, 16, 6, BLUSH, 1, 1);
        }
        if key.tears {
            Self::px(tex, 11, 6, TEAR, 1, 1);
            Self::px(tex, 15, 6, TEAR, 1, 1);
        }
        if key.sweat {
            Self::px(tex, 16, 1, TEAR, 1, 1);
        }
        match key.mouth {
            BeeMouth::None => {}
            BeeMouth::Open => Self::px(tex, 13, 5, DARK, 1, 2),
            BeeMouth::Smile => {
                Self::px(tex, 12, 5, DARK, 1, 1);
                Self::px(tex, 14, 5, DARK, 1, 1);
                Self::px(tex, 13, 6, DARK, 1, 1);
            }
            BeeMouth::Frown => {
                Self::px(tex, 12, 6, DARK, 1, 1);
                Self::px(tex, 14, 6, DARK, 1, 1);
                Self::px(tex, 13, 5, DARK, 1, 1);
            }
            BeeMouth::Cat => {
                Self::px(tex, 12, 5, DARK, 1, 1);
                Self::px(tex, 14, 5, DARK, 1, 1);
                Self::px(tex, 13, 6, DARK, 1, 1);
                Self::px(tex, 13, 4, DARK, 1, 1);
            }
        }
        self.last_key = Some(key);
    }
}

struct HingedPart {
    pivot: Vec3,
    mesh: Mesh,
}

impl HingedPart {
    fn new(mut mesh: Mesh, pivot: Vec3) -> Self {
        translate_mesh(&mut mesh, pivot.scale(-1.0));
        Self { pivot, mesh }
    }
}

pub struct Bee {
    tex: Texture,
    face_painter: PixelFace,
    face: FaceState,
    unit: f32,
    model_y: f32,

    torso_mesh: Mesh,
    stinger_mesh: Mesh,
    wings: [HingedPart; 2],    // [right, left]
    antennae: [HingedPart; 2], // [right, left]
    legs: [HingedPart; 3],     // [front, middle, back]

    flap_phase: f32,
    bob_phase: f32,
    grounded: f32,
    hips_y: f32,
    torso_rot: [f32; 3],
    torso_scale: [f32; 3],
    wing_rot_z: [f32; 2],
    ant_rot: [[f32; 3]; 2], // [right, left]
    leg_rot_x: [f32; 3],
}

impl Bee {
    pub fn new() -> Self {
        let (mut parts, tex) = load_glb_parts(BEE_GLB, |name| {
            PART_PREFIXES.iter().copied().find(|p| name.starts_with(p))
        });
        let face_painter = PixelFace::new(&tex);

        let torso_mesh = parts.remove("torso").expect("bee torso mesh");
        let stinger_mesh = parts.remove("stinger").expect("bee stinger mesh");
        let (t_min, t_max) = mesh_bbox(&torso_mesh);
        let unit = BODY_HEIGHT / (t_max.y - t_min.y).max(1e-5);
        let model_y = -t_min.y * unit;

        let make_wing = |m: Mesh, right: bool| -> HingedPart {
            let (bmin, bmax) = mesh_bbox(&m);
            let inner = if right { bmin.x } else { bmax.x };
            HingedPart::new(m, Vec3::new(inner, bmax.y, (bmin.z + bmax.z) * 0.5))
        };
        let make_ant = |m: Mesh| -> HingedPart {
            let (bmin, bmax) = mesh_bbox(&m);
            HingedPart::new(
                m,
                Vec3::new(
                    (bmin.x + bmax.x) * 0.5,
                    bmin.y + (bmax.y - bmin.y) * 0.3,
                    bmax.z,
                ),
            )
        };
        let make_leg = |m: Mesh| -> HingedPart {
            let (bmin, bmax) = mesh_bbox(&m);
            HingedPart::new(m, Vec3::new(0.0, bmax.y, (bmin.z + bmax.z) * 0.5))
        };

        let wings = [
            make_wing(parts.remove("right_wing").expect("bee right_wing mesh"), true),
            make_wing(parts.remove("left_wing").expect("bee left_wing mesh"), false),
        ];
        let antennae = [
            make_ant(parts.remove("right_antenna").expect("bee right_antenna mesh")),
            make_ant(parts.remove("left_antenna").expect("bee left_antenna mesh")),
        ];
        let legs = [
            make_leg(parts.remove("front_legs").expect("bee front_legs mesh")),
            make_leg(parts.remove("middle_legs").expect("bee middle_legs mesh")),
            make_leg(parts.remove("back_legs").expect("bee back_legs mesh")),
        ];

        Self {
            tex,
            face_painter,
            face: FaceState::new(),
            unit,
            model_y,
            torso_mesh,
            stinger_mesh,
            wings,
            antennae,
            legs,
            flap_phase: 0.0,
            bob_phase: 0.0,
            grounded: 0.0,
            hips_y: HOVER,
            torso_rot: [0.0; 3],
            torso_scale: [1.0, 1.0, 1.0],
            wing_rot_z: [0.15, -0.15],
            ant_rot: [[0.0, 0.0, -0.1], [0.0, 0.0, 0.1]],
            leg_rot_x: [-0.55; 3],
        }
    }

    fn torso_world(&self, root: &Mat4) -> Mat4 {
        let hips = Mat4::translation(0.0, self.hips_y, 0.0);
        let torso = euler_xyz(self.torso_rot[0], self.torso_rot[1], self.torso_rot[2]).mul(
            &Mat4::scale(self.torso_scale[0], self.torso_scale[1], self.torso_scale[2]),
        );
        root.mul(&hips).mul(&torso)
    }

    fn model_world(&self, root: &Mat4) -> Mat4 {
        let model = Mat4::translation(0.0, self.model_y, 0.0)
            .mul(&Mat4::rotation_y(PI))
            .mul(&Mat4::scale(self.unit, self.unit, self.unit));
        self.torso_world(root).mul(&model)
    }
}

impl Mob for Bee {
    fn height(&self) -> f32 {
        BEE_HEIGHT
    }

    fn half_width(&self) -> f32 {
        0.75
    }

    fn emote_lift(&self) -> f32 {
        0.95
    }

    fn set_expression(&mut self, e: Expression) {
        self.face.set_expression(e);
        self.face_painter.apply(&mut self.tex, &self.face);
    }

    fn apply_pose(
        &mut self,
        p: &Pose,
        breath: f32,
        _walk_amount: f32,
        _walk_phase: f32,
        lean: f32,
        climb: f32,
    ) {
        let sit = clamp01(p.sit);
        self.grounded = sit;

        let bob = self.bob_phase.sin() * 0.045 * (1.0 - sit);
        self.hips_y = HOVER * (1.0 - sit) + LEG_LENGTH * sit + p.body_y + bob;
        self.torso_scale = [1.0 + breath * 0.004, 1.0 + breath * 0.01, 1.0];
        self.torso_rot = [
            (p.torso_pitch * 0.5 + p.head_pitch * 0.45) * (1.0 - 0.6 * sit) + lean - climb * 0.18,
            p.torso_yaw + p.head_yaw * 0.6,
            p.torso_roll + p.head_roll * 0.8,
        ];

        self.ant_rot[1] = [
            p.arm_raise_l * 0.3 + p.head_pitch * 0.3,
            0.0,
            0.1 + p.arm_swing_l * 0.3 + p.wrist_l * 0.4,
        ];
        self.ant_rot[0] = [
            p.arm_raise_r * 0.3 + p.head_pitch * 0.3,
            0.0,
            -0.1 - p.arm_swing_r * 0.3 - p.wrist_r * 0.4,
        ];
        for i in 0..3 {
            let swing = if i % 2 == 0 {
                p.leg_swing_l
            } else {
                p.leg_swing_r
            };
            self.leg_rot_x[i] = -0.55 * (1.0 - sit) - swing * 0.8;
        }
    }

    fn animate(&mut self, dt: f32) {
        self.bob_phase += dt * 3.2;
        self.face.update(dt);
        let flying = 1.0 - self.grounded;
        self.flap_phase += dt * FLAP_SPEED * (0.25 + 0.75 * flying);
        let flap = self.flap_phase.sin() * (0.08 + 0.3 * flying);
        let rest = 0.15 * flying;
        self.wing_rot_z[0] = flap + rest;
        self.wing_rot_z[1] = -flap - rest;
        self.face_painter.apply(&mut self.tex, &self.face);
    }

    fn head_world_pos(&self, root: &Mat4) -> Vec3 {
        self.torso_world(root).transform_point(Vec3::new(0.0, 0.0, 0.0))
    }

    fn render(&self, surface: &mut Surface, root: &Mat4, view_proj: &Mat4) {
        let textures = std::slice::from_ref(&self.tex);
        let model = self.model_world(root);

        surface.draw_mesh(&self.torso_mesh, &model, view_proj, textures);
        surface.draw_mesh(&self.stinger_mesh, &model, view_proj, textures);

        for (i, w) in self.wings.iter().enumerate() {
            let m = model
                .mul(&Mat4::translation(w.pivot.x, w.pivot.y, w.pivot.z))
                .mul(&Mat4::rotation_z(self.wing_rot_z[i]));
            surface.draw_mesh(&w.mesh, &m, view_proj, textures);
        }
        for (i, a) in self.antennae.iter().enumerate() {
            let r = self.ant_rot[i];
            let m = model
                .mul(&Mat4::translation(a.pivot.x, a.pivot.y, a.pivot.z))
                .mul(&euler_xyz(r[0], r[1], r[2]));
            surface.draw_mesh(&a.mesh, &m, view_proj, textures);
        }
        for (i, l) in self.legs.iter().enumerate() {
            let m = model
                .mul(&Mat4::translation(l.pivot.x, l.pivot.y, l.pivot.z))
                .mul(&Mat4::rotation_x(self.leg_rot_x[i]));
            surface.draw_mesh(&l.mesh, &m, view_proj, textures);
        }
    }
}
