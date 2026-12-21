//! State enter/update/exit handlers ported from `src/character/states.js`.
//!
//! Bounce-free landing: `drop` clamps cleanly at `lift = 0` without squash or floor bounce.

use std::f32::consts::PI;

use crate::mobs::{Expression, Pose};
use crate::settings::Settings;

use super::emotes::{EmoteKind, EmoteSystem};
use super::fsm::{Fidget, FidgetKind, Rng, Side, StateData, StateId, StateParams, Transition};
use super::locomotion::Locomotion;
use super::personality::Personality;

const IDLE_FACES: &[Expression] = &[
    Expression::Uwu,
    Expression::Smug,
    Expression::Deadpan,
    Expression::Nervous,
    Expression::Pouty,
    Expression::Love,
];

const WALK_FACES: &[Expression] = &[
    Expression::Neutral,
    Expression::Neutral,
    Expression::Happy,
    Expression::Uwu,
    Expression::Smug,
];

const WAVE_FACES: &[Expression] = &[Expression::Happy, Expression::Uwu, Expression::Happy];

const FIDGET_KINDS: &[FidgetKind] = &[
    FidgetKind::Tilt,
    FidgetKind::Tilt,
    FidgetKind::LookBack,
    FidgetKind::Shrug,
    FidgetKind::Hands,
    FidgetKind::Sway,
    FidgetKind::Face,
    FidgetKind::Face,
];

const DANCE_FACES: &[Expression] = &[Expression::Happy, Expression::Happy, Expression::Uwu];

#[inline]
fn clamp01(x: f32) -> f32 {
    x.clamp(0.0, 1.0)
}

#[inline]
fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = clamp01((x - a) / (b - a));
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn env(t: f32, a: f32, b: f32, fade: f32) -> f32 {
    smooth(a, a + fade, t) * (1.0 - smooth(b - fade, b, t))
}

#[inline]
fn hop(t: f32, start: f32, dur: f32, h: f32) -> f32 {
    let k = (t - start) / dur;
    if k > 0.0 && k < 1.0 {
        4.0 * h * k * (1.0 - k)
    } else {
        0.0
    }
}

#[inline]
fn dip(t: f32, at: f32, depth: f32, width: f32) -> f32 {
    depth * (1.0 - (t - at).abs() / width).max(0.0)
}

#[inline]
fn jump(overlay: &mut Pose, t: f32, start: f32, dur: f32, height: f32) {
    overlay.body_y += hop(t, start, dur, height);
    overlay.crouch += dip(t, start - 0.04, 0.07, 0.12) + dip(t, start + dur + 0.04, 0.06, 0.12);
}

#[inline]
fn then_state(p: &StateParams) -> Transition {
    Transition::to(p.then.unwrap_or(StateId::Idle))
}

pub(crate) struct StateCtx<'a> {
    pub target: &'a mut Pose,
    pub overlay: &'a mut Pose,
    pub pose_rate: &'a mut f32,
    pub look_hint: &'a mut Option<[f32; 2]>,
    pub expression: &'a mut Expression,
    pub loco: &'a mut Locomotion,
    pub brain: &'a Personality,
    pub emotes: &'a mut EmoteSystem,
    pub rng: &'a mut Rng,
    pub settings: &'a Settings,
    pub emote_lift: f32,
    pub scale: f32,
    pub lift: &'a mut f32,
    pub rest_lift: &'a mut f32,
    pub max_lift: f32,
    pub social_mode: bool,
    pub allow_auto_wake: bool,
    pub attention: Option<(f32, f32)>,
    pub carry_vx: f32,
}

impl StateCtx<'_> {
    fn spawn_emote(&mut self, kind: EmoteKind, side: f32) {
        let drift = self.rng.next_f32() - 0.5;
        self.emotes
            .spawn(kind, self.emote_lift, self.scale, side, drift);
    }
}

pub(crate) fn enter_state(
    state: StateId,
    p: &StateParams,
    s: &mut StateData,
    expr: &mut Expression,
    loco: &mut Locomotion,
    brain: &Personality,
    emotes: &mut EmoteSystem,
    rng: &mut Rng,
    emote_lift: f32,
    scale: f32,
    lift: f32,
    rest_lift: &mut f32,
    social_mode: bool,
    attention: Option<(f32, f32)>,
) {
    let spawn = |emotes: &mut EmoteSystem, rng: &mut Rng, kind: EmoteKind, side: f32| {
        let drift = rng.next_f32() - 0.5;
        emotes.spawn(kind, emote_lift, scale, side, drift);
    };

    match state {
        StateId::Boot => {
            *expr = Expression::Asleep;
        }
        StateId::Idle => {
            s.base_expr = if social_mode {
                Expression::Neutral
            } else {
                brain.idle_expression()
            };
            *expr = s.base_expr;
            s.duration = p.duration.unwrap_or_else(|| rng.range(4.0, 9.0));
            s.fidget = None;
            s.next_fidget = rng.range(1.5, 4.0);
        }
        StateId::Walk => {
            loco.walk_to(p.x.unwrap_or(loco.x));
            if let Some(target_lift) = p.lift {
                *rest_lift = target_lift;
            }
            *expr = p.mood.unwrap_or_else(|| rng.pick(WALK_FACES));
        }
        StateId::Happy => {
            *expr = Expression::Happy;
            spawn(emotes, rng, EmoteKind::Heart, 0.6);
        }
        StateId::Sad => {
            *expr = Expression::Pouty;
        }
        StateId::Sleepy => {
            *rest_lift = 0.0;
            *expr = Expression::Deadpan;
        }
        StateId::Sleep => {
            *rest_lift = 0.0;
            *expr = Expression::Asleep;
            s.next_z = 1.2;
        }
        StateId::Wake => {
            *expr = Expression::Deadpan;
        }
        StateId::Curious => {
            *expr = Expression::Curious;
            spawn(emotes, rng, EmoteKind::Question, 0.5);
            s.side = if rng.bool() { -1.0 } else { 1.0 };
            s.spot = [rng.range(-0.8, 0.8), rng.range(-0.3, 0.5)];
        }
        StateId::Surprised => {
            *expr = Expression::Surprised;
            spawn(emotes, rng, EmoteKind::Exclaim, 0.0);
        }
        StateId::Excited => {
            *expr = if rng.next_f32() < 0.4 {
                Expression::Love
            } else {
                Expression::Happy
            };
            spawn(emotes, rng, EmoteKind::Sparkle, 0.6);
        }
        StateId::Wave => {
            *expr = rng.pick(WAVE_FACES);
            s.wave_side = p.side.unwrap_or_else(|| {
                if let Some((ax, _)) = attention {
                    if ax > loco.x {
                        Side::L
                    } else {
                        Side::R
                    }
                } else if rng.bool() {
                    Side::L
                } else {
                    Side::R
                }
            });
        }
        StateId::Pet => {
            let count = p.count.unwrap_or(1);
            s.count = count;
            *expr = if count > 3 {
                Expression::Love
            } else {
                rng.pick(&[Expression::Uwu, Expression::Happy, Expression::Love])
            };
            let kind = if count > 3 {
                EmoteKind::Sparkle
            } else {
                EmoteKind::Heart
            };
            let side = if rng.bool() { -0.6 } else { 0.6 };
            spawn(emotes, rng, kind, side);
            s.side = if rng.bool() { -1.0 } else { 1.0 };
        }
        StateId::Carried => {
            loco.stop();
            *expr = Expression::Surprised;
            spawn(emotes, rng, EmoteKind::Exclaim, 0.0);
        }
        StateId::Settle => {
            *rest_lift = lift;
            loco.stop();
            *expr = if lift > 0.1 {
                Expression::Happy
            } else {
                Expression::Neutral
            };
            s.side = if rng.bool() { -1.0 } else { 1.0 };
        }
        StateId::Drop => {
            let sc = scale.max(1e-4);
            s.vx = p.vx.unwrap_or(0.0);
            s.vy = p.vy.unwrap_or(0.0);
            let speed = s.vx.hypot(s.vy) / sc;
            s.daze = 0.2 + 0.3 * clamp01(speed / 10.0);
            s.spin_dir = if s.vx == 0.0 { 1.0 } else { s.vx.signum() };
            s.recovered = false;
            *rest_lift = lift;
            *expr = Expression::Surprised;
        }
        StateId::Dance => {
            *expr = Expression::Happy;
            s.next_note = 0.2;
            s.note_side = 1.0;
        }
    }
}

pub(crate) fn exit_state(state: StateId, loco: &mut Locomotion) {
    if state == StateId::Walk {
        loco.stop();
    }
}

pub(crate) fn update_state(
    state: StateId,
    c: &mut StateCtx<'_>,
    dt: f32,
    t: f32,
    s: &mut StateData,
    p: &StateParams,
) -> Option<Transition> {
    match state {
        StateId::Boot => {
            *c.pose_rate = 4.0;
            c.target.head_pitch = if t < 1.3 { 0.4 } else { 0.0 };
            c.target.crouch = if t < 1.3 { 0.05 } else { 0.01 };
            let swing = if t < 1.3 { 0.15 } else { 0.0 };
            c.target.arm_swing_l = swing;
            c.target.arm_swing_r = swing;
            if t > 1.3 && *c.expression == Expression::Asleep {
                *c.expression = Expression::Neutral;
            }
            if t > 2.4 {
                return Some(Transition::with_params(
                    StateId::Wave,
                    StateParams {
                        then: Some(StateId::Idle),
                        ..StateParams::default()
                    },
                ));
            }
            None
        }
        StateId::Idle => {
            c.target.torso_roll = (t * 0.5).sin() * 0.025;
            c.target.crouch = 0.01 + 0.006 * (t * 0.9).sin();

            s.next_fidget -= dt;
            if s.fidget.is_none() && s.next_fidget <= 0.0 {
                let kind = c.rng.pick(FIDGET_KINDS);
                let dur = if kind == FidgetKind::Face {
                    *c.expression = c.rng.pick(IDLE_FACES);
                    c.rng.range(1.8, 2.8)
                } else {
                    c.rng.range(1.4, 2.4)
                };
                let side = if c.rng.bool() { -1.0 } else { 1.0 };
                s.fidget = Some(Fidget {
                    kind,
                    t0: t,
                    dur,
                    side,
                });
            }

            if let Some(f) = s.fidget {
                let k = (t - f.t0) / f.dur;
                if k >= 1.0 {
                    if f.kind == FidgetKind::Face {
                        *c.expression = s.base_expr;
                    }
                    s.fidget = None;
                    s.next_fidget = c.rng.range(2.0, 5.0);
                } else {
                    let e = (k * PI).sin();
                    match f.kind {
                        FidgetKind::Face => {
                            c.target.head_roll += 0.15 * f.side * e;
                        }
                        FidgetKind::Tilt => {
                            c.target.head_roll += 0.3 * f.side * e;
                        }
                        FidgetKind::LookBack => {
                            c.target.head_yaw += 0.75 * f.side * e;
                            *c.look_hint = Some([f.side * 0.8 * e, 0.1]);
                        }
                        FidgetKind::Shrug => {
                            c.target.arm_raise_l += 0.3 * e;
                            c.target.arm_raise_r += 0.3 * e;
                            c.target.head_roll += 0.12 * f.side * e;
                        }
                        FidgetKind::Hands => {
                            c.target.arm_swing_l = 0.55 * e;
                            c.target.arm_swing_r = 0.55 * e;
                            c.target.elbow_l = 1.0 * e;
                            c.target.elbow_r = 1.0 * e;
                            c.target.head_pitch += 0.3 * e;
                            *c.look_hint = Some([0.0, -0.7 * e]);
                        }
                        FidgetKind::Sway => {
                            let w = (k * PI * 2.0).sin();
                            c.target.torso_roll += 0.08 * f.side * w;
                            c.target.head_roll -= 0.1 * f.side * w;
                        }
                    }
                }
            }

            if t > s.duration {
                return Some(c.brain.next_action(
                    c.rng,
                    c.settings,
                    c.social_mode,
                    c.loco.x,
                    c.loco.min_x,
                    c.loco.max_x,
                    *c.rest_lift,
                    c.max_lift,
                    c.scale,
                ));
            }
            None
        }
        StateId::Walk => {
            c.target.torso_pitch = 0.05;
            if c.attention.is_none() {
                let sign = if c.loco.speed == 0.0 {
                    0.0
                } else {
                    c.loco.speed.signum()
                };
                *c.look_hint = Some([-sign * 0.35, -0.05]);
            }
            if c.loco.arrived() && (*c.rest_lift - *c.lift).abs() < 0.08 * c.scale && t > 0.3 {
                return Some(then_state(p));
            }
            if t > 30.0 {
                return Some(Transition::to(StateId::Idle));
            }
            None
        }
        StateId::Happy => {
            *c.pose_rate = 10.0;
            jump(c.overlay, t, 0.35, 0.42, 0.16);
            jump(c.overlay, t, 1.05, 0.42, 0.16);
            let up = env(t, 0.2, 2.4, 0.3);
            c.target.arm_raise_l = 2.3 * up;
            c.target.arm_raise_r = 2.3 * up;
            c.target.elbow_l = 0.4 * up;
            c.target.elbow_r = 0.4 * up;
            c.overlay.wrist_l = (t * 12.0).sin() * 0.4 * up;
            c.overlay.wrist_r = -(t * 12.0).sin() * 0.4 * up;
            c.target.head_pitch = -0.12 * up;
            if t > 1.8 && !s.second {
                s.second = true;
                c.spawn_emote(EmoteKind::Heart, -0.6);
            }
            if t > 3.0 {
                return Some(then_state(p));
            }
            None
        }
        StateId::Sad => {
            *c.pose_rate = 3.0;
            let crying = t > 1.3;
            c.target.head_pitch = if crying { 0.18 } else { 0.45 };
            c.target.torso_pitch = 0.14;
            c.target.crouch = 0.03;
            c.target.arm_swing_l = 0.15;
            c.target.arm_swing_r = 0.15;
            c.target.arm_raise_l = -0.08;
            c.target.arm_raise_r = -0.08;
            c.target.head_roll = 0.1 * (t * 0.7).sin();
            c.overlay.body_y = -0.012 * env(t, 1.5, 2.6, 0.5);
            *c.look_hint = Some([
                if crying { 0.15 } else { 0.2 } * (t * 0.5).sin(),
                if crying { -0.2 } else { -0.8 },
            ]);
            if t > 4.5 {
                return Some(then_state(p));
            }
            None
        }
        StateId::Sleepy => {
            *c.pose_rate = 4.0;
            let yawn = env(t, 0.5, 2.6, 0.5);
            c.target.arm_raise_l = 2.6 * yawn;
            c.target.arm_raise_r = 2.6 * yawn;
            c.target.elbow_l = 0.3 * yawn;
            c.target.elbow_r = 0.3 * yawn;
            c.target.torso_pitch = -0.1 * yawn;
            c.target.head_pitch = -0.25 * yawn;
            if t > 2.6 {
                let nod = ((t - 2.6) * 2.2).sin().max(0.0);
                c.target.head_pitch = 0.25 + nod * 0.15;
                c.target.crouch = 0.03;
            }
            if t > 5.5 {
                return Some(Transition::to(StateId::Sleep));
            }
            None
        }
        StateId::Sleep => {
            *c.pose_rate = 2.5;
            c.target.sit = 1.0;
            c.target.head_pitch = 0.5;
            c.target.head_roll = 0.15;
            c.target.torso_pitch = 0.18;
            c.target.arm_swing_l = 0.35;
            c.target.arm_swing_r = 0.35;
            c.target.elbow_l = 0.5;
            c.target.elbow_r = 0.5;
            s.next_z -= dt;
            if s.next_z <= 0.0 {
                c.spawn_emote(EmoteKind::Zzz, 0.5);
                s.next_z = 1.6;
            }
            if c.allow_auto_wake && c.brain.energy >= 1.0 && t > 20.0 {
                return Some(Transition::to(StateId::Wake));
            }
            None
        }
        StateId::Wake => {
            *c.pose_rate = 3.5;
            if t > 1.0 && *c.expression == Expression::Deadpan {
                *c.expression = Expression::Neutral;
            }
            let stretch = env(t, 1.0, 2.4, 0.4);
            c.target.arm_raise_l = 2.5 * stretch;
            c.target.arm_raise_r = 2.5 * stretch;
            c.target.torso_pitch = -0.08 * stretch;
            c.target.head_pitch = if t < 0.6 { 0.4 } else { -0.15 * stretch };
            if t > 3.0 {
                return Some(then_state(p));
            }
            None
        }
        StateId::Curious => {
            *c.pose_rate = 6.0;
            c.target.head_roll = 0.32 * s.side;
            c.target.torso_pitch = 0.12;
            c.target.head_pitch = 0.05;
            c.target.arm_swing_r = 1.3;
            c.target.elbow_r = 1.9;
            c.target.arm_raise_r = -0.1;
            c.overlay.head_roll = 0.04 * (t * 3.0).sin();
            if c.attention.is_none() {
                *c.look_hint = Some(s.spot);
            }
            if t > 4.0 {
                return Some(then_state(p));
            }
            None
        }
        StateId::Surprised => {
            *c.pose_rate = 16.0;
            c.target.sit = 0.0;
            jump(c.overlay, t, 0.06, 0.3, 0.12);
            c.target.arm_raise_l = 1.0;
            c.target.arm_raise_r = 1.0;
            c.target.elbow_l = 0.9;
            c.target.elbow_r = 0.9;
            c.target.torso_pitch = -0.12;
            c.target.head_pitch = -0.15;
            if t > 1.6 {
                return Some(then_state(p));
            }
            None
        }
        StateId::Excited => {
            *c.pose_rate = 10.0;
            let on = env(t, 0.0, 3.4, 0.3);
            c.overlay.body_y = (t * 8.0).sin().abs() * 0.07 * on;
            c.target.arm_raise_l = 1.5 * on;
            c.target.arm_raise_r = 1.5 * on;
            c.overlay.arm_raise_l = (t * 8.0).sin() * 0.6 * on;
            c.overlay.arm_raise_r = -(t * 8.0).sin() * 0.6 * on;
            c.target.elbow_l = 0.8 * on;
            c.target.elbow_r = 0.8 * on;
            c.overlay.head_roll = (t * 4.0).sin() * 0.12 * on;
            if t > 1.6 && !s.second {
                s.second = true;
                c.spawn_emote(EmoteKind::Sparkle, -0.6);
                *c.expression = Expression::Happy;
            }
            if t > 3.5 {
                return Some(then_state(p));
            }
            None
        }
        StateId::Wave => {
            *c.pose_rate = 9.0;
            let side = s.wave_side;
            let sign = side.sign();
            let up = env(t, 0.0, 2.7, 0.35);
            match side {
                Side::L => {
                    c.target.arm_raise_l = 2.5 * up;
                    c.target.elbow_l = 0.5 * up;
                    c.target.arm_swing_l = 0.25 * up;
                    c.overlay.arm_raise_l = (t * 9.0).sin() * 0.22 * up;
                    c.overlay.wrist_l = (t * 9.0 + 0.6).sin() * 0.45 * up;
                }
                Side::R => {
                    c.target.arm_raise_r = 2.5 * up;
                    c.target.elbow_r = 0.5 * up;
                    c.target.arm_swing_r = 0.25 * up;
                    c.overlay.arm_raise_r = (t * 9.0).sin() * 0.22 * up;
                    c.overlay.wrist_r = (t * 9.0 + 0.6).sin() * 0.45 * up;
                }
            }
            c.target.head_roll = 0.15 * sign * up;
            c.target.torso_roll = -0.05 * sign * up;
            if t > 2.8 {
                return Some(then_state(p));
            }
            None
        }
        StateId::Pet => {
            *c.pose_rate = 10.0;
            let on = env(t, 0.0, 1.8, 0.3);
            c.target.head_roll = 0.3 * s.side * on;
            c.target.head_pitch = 0.12 * on;
            c.target.crouch = 0.03 * on;
            c.overlay.body_y = (t * 9.0).sin().abs() * 0.02 * on;
            c.target.arm_raise_l = 0.6 * on;
            c.target.arm_raise_r = 0.6 * on;
            c.target.elbow_l = 1.2 * on;
            c.target.elbow_r = 1.2 * on;
            c.overlay.head_roll = (t * 5.0).sin() * 0.05 * on;
            if t > 1.9 {
                return Some(then_state(p));
            }
            None
        }
        StateId::Carried => {
            *c.pose_rate = 7.0;
            if t > 0.9 && *c.expression == Expression::Surprised {
                *c.expression = Expression::Nervous;
            }
            let vx = c.carry_vx;
            let sway = clamp01(vx.abs() / 6.0) * if vx == 0.0 { 0.0 } else { vx.signum() };
            c.target.sit = 0.0;
            c.target.arm_raise_l = 0.95;
            c.target.arm_raise_r = 0.95;
            c.target.elbow_l = 0.35;
            c.target.elbow_r = 0.35;
            c.target.leg_swing_l = 0.25 + (t * 5.0).sin() * 0.2 - sway * 0.4;
            c.target.leg_swing_r = 0.25 - (t * 5.0).sin() * 0.2 - sway * 0.4;
            c.target.torso_roll = -sway * 0.25;
            c.target.torso_pitch = sway * 0.1;
            c.target.head_roll = sway * 0.2;
            c.target.head_pitch = 0.1;
            *c.look_hint = Some([-sway * 0.5, -0.5]);
            None
        }
        StateId::Settle => {
            *c.pose_rate = 9.0;
            let k = (-t * 2.2).exp();
            c.overlay.body_y = (t * 9.0).sin() * 0.06 * k;
            c.overlay.torso_roll = (t * 7.0).sin() * 0.2 * k * s.side;
            c.target.head_roll = 0.15 * s.side * k;
            if t > 1.2 {
                return Some(then_state(p));
            }
            None
        }
        StateId::Drop => {
            *c.pose_rate = 12.0;
            let scale = c.scale.max(1e-4);
            let dazed = t < s.daze;
            if dazed {
                s.vy -= 5.5 * scale * dt;
                s.vx *= (-0.6 * dt).exp();
            } else {
                // Wings catch: thrust cancels velocity, gravity no longer wins.
                s.vy += -s.vy * (1.0 - (-7.0 * dt).exp());
                s.vx += -s.vx * (1.0 - (-3.0 * dt).exp());
                if !s.recovered {
                    s.recovered = true;
                    *c.expression = Expression::Nervous;
                }
            }
            *c.lift += s.vy * dt;
            if c.max_lift > 0.0 && *c.lift > c.max_lift {
                *c.lift = c.max_lift;
                s.vy = -s.vy.abs() * 0.35;
            }
            let mut x = c.loco.x + s.vx * dt;
            if x < c.loco.min_x || x > c.loco.max_x {
                x = x.clamp(c.loco.min_x, c.loco.max_x);
                s.vx = -s.vx * 0.45;
            }
            c.loco.x = x;
            c.loco.target_x = x;
            *c.rest_lift = *c.lift;

            let speed = s.vx.hypot(s.vy) / scale;
            let spin = if dazed { clamp01(speed / 6.0) } else { 0.0 };
            c.overlay.torso_roll = (t * 18.0).sin() * 0.6 * spin * s.spin_dir;
            c.overlay.torso_pitch = (t * 14.0).cos() * 0.4 * spin;
            c.target.torso_pitch += (s.vx / (8.0 * scale)) * 0.5 * (1.0 - spin);
            c.target.torso_roll += (-s.vx / (8.0 * scale)) * 0.3 * (1.0 - spin);
            c.target.head_pitch = -0.15;
            *c.look_hint = Some([0.0, 0.4]);

            // Bounce-free landing: clamp cleanly at floor level with no squash or rebound.
            if *c.lift <= 0.0 {
                *c.lift = 0.0;
                *c.rest_lift = 0.0;
                c.loco.stop();
                return Some(then_state(p));
            }
            if !dazed && speed < 0.5 {
                return Some(then_state(p));
            }
            None
        }
        StateId::Dance => {
            *c.pose_rate = 12.0;
            let beat = t * PI * 4.0;
            let on = env(t, 0.0, 6.0, 0.4);
            c.overlay.crouch = (0.03 + 0.03 * beat.sin()) * on;
            c.overlay.torso_roll = (beat * 0.5).sin() * 0.12 * on;
            c.overlay.head_roll = -(beat * 0.5).sin() * 0.2 * on;
            c.overlay.torso_yaw = (beat * 0.25).sin() * 0.2 * on;
            c.target.arm_raise_l = (1.2 + (beat * 0.5).sin() * 1.0) * on;
            c.target.arm_raise_r = (1.2 - (beat * 0.5).sin() * 1.0) * on;
            c.target.elbow_l = 0.9 * on;
            c.target.elbow_r = 0.9 * on;
            c.overlay.leg_swing_l = (beat * 0.5).sin().max(0.0) * 0.25 * on;
            c.overlay.leg_swing_r = (-(beat * 0.5).sin()).max(0.0) * 0.25 * on;
            s.next_note -= dt;
            if s.next_note <= 0.0 {
                let idx = (t / 1.1).floor() as usize % DANCE_FACES.len();
                *c.expression = DANCE_FACES[idx];
                c.spawn_emote(EmoteKind::Note, 0.6 * s.note_side);
                s.note_side *= -1.0;
                s.next_note = 1.1;
            }
            if t > 6.0 {
                return Some(then_state(p));
            }
            None
        }
    }
}
