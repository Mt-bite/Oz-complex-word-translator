//! Character FSM, locomotion, personality, and floating emotes.
//!
//! Ported from `src/character/*.js`, `src/animation/StateMachine.js`, `src/animation/Pose.js`,
//! and pointer interaction rules in `src/interaction/PointerDirector.js`.

pub mod emotes;
pub mod fsm;
pub mod locomotion;
pub mod personality;
pub mod states;

pub use emotes::{Emote, EmoteKind, PIXELS_PER_UNIT};

use crate::mobs::{Expression, Mob, Pose};
use crate::settings::Settings;

use emotes::EmoteSystem;
use fsm::{Rng, StateId, StateMachine, StateParams};
use locomotion::Locomotion;
use personality::Personality;

/// Seconds in which rapid pets accumulate toward the dance trigger (`PointerDirector.js`).
const PET_WINDOW: f32 = 3.0;
/// Release speed (scale-relative world units/s) below which release settles instead of throwing.
const THROW_SPEED: f32 = 3.5;
/// Gaze plane distance in front of the pet (`PointerDirector.js`).
const GAZE_DEPTH: f32 = 4.0;

#[inline]
fn damp(cur: f32, target: f32, rate: f32, dt: f32) -> f32 {
    cur + (target - cur) * (1.0 - (-rate * dt).exp())
}

fn damp_pose(cur: &mut Pose, target: &Pose, rate: f32, dt: f32) {
    let a = 1.0 - (-rate * dt).exp();
    cur.sit += (target.sit - cur.sit) * a;
    cur.body_y += (target.body_y - cur.body_y) * a;
    cur.crouch += (target.crouch - cur.crouch) * a;
    cur.torso_pitch += (target.torso_pitch - cur.torso_pitch) * a;
    cur.torso_yaw += (target.torso_yaw - cur.torso_yaw) * a;
    cur.torso_roll += (target.torso_roll - cur.torso_roll) * a;
    cur.head_pitch += (target.head_pitch - cur.head_pitch) * a;
    cur.head_yaw += (target.head_yaw - cur.head_yaw) * a;
    cur.head_roll += (target.head_roll - cur.head_roll) * a;
    cur.arm_raise_l += (target.arm_raise_l - cur.arm_raise_l) * a;
    cur.arm_raise_r += (target.arm_raise_r - cur.arm_raise_r) * a;
    cur.arm_swing_l += (target.arm_swing_l - cur.arm_swing_l) * a;
    cur.arm_swing_r += (target.arm_swing_r - cur.arm_swing_r) * a;
    cur.elbow_l += (target.elbow_l - cur.elbow_l) * a;
    cur.elbow_r += (target.elbow_r - cur.elbow_r) * a;
    cur.wrist_l += (target.wrist_l - cur.wrist_l) * a;
    cur.wrist_r += (target.wrist_r - cur.wrist_r) * a;
    cur.leg_swing_l += (target.leg_swing_l - cur.leg_swing_l) * a;
    cur.leg_swing_r += (target.leg_swing_r - cur.leg_swing_r) * a;
}

fn add_pose(a: &Pose, b: &Pose) -> Pose {
    Pose {
        sit: a.sit + b.sit,
        body_y: a.body_y + b.body_y,
        crouch: a.crouch + b.crouch,
        torso_pitch: a.torso_pitch + b.torso_pitch,
        torso_yaw: a.torso_yaw + b.torso_yaw,
        torso_roll: a.torso_roll + b.torso_roll,
        head_pitch: a.head_pitch + b.head_pitch,
        head_yaw: a.head_yaw + b.head_yaw,
        head_roll: a.head_roll + b.head_roll,
        arm_raise_l: a.arm_raise_l + b.arm_raise_l,
        arm_raise_r: a.arm_raise_r + b.arm_raise_r,
        arm_swing_l: a.arm_swing_l + b.arm_swing_l,
        arm_swing_r: a.arm_swing_r + b.arm_swing_r,
        elbow_l: a.elbow_l + b.elbow_l,
        elbow_r: a.elbow_r + b.elbow_r,
        wrist_l: a.wrist_l + b.wrist_l,
        wrist_r: a.wrist_r + b.wrist_r,
        leg_swing_l: a.leg_swing_l + b.leg_swing_l,
        leg_swing_r: a.leg_swing_r + b.leg_swing_r,
    }
}

pub struct Character {
    pub mob: Box<dyn Mob>,
    pub x: f32,
    pub target_x: f32,
    pub lift: f32,
    pub rest_lift: f32,
    pub social_mode: bool,
    pub attention: Option<(f32, f32)>,
    pub scale: f32,
    pub min_x: f32,
    pub max_x: f32,
    pub max_lift: f32,

    target: Pose,
    current: Pose,
    overlay: Pose,
    pose_rate: f32,
    look_hint: Option<[f32; 2]>,
    look_x: f32,
    look_y: f32,
    look_target_x: f32,
    look_target_y: f32,
    next_saccade: f32,
    expression: Expression,
    breath_phase: f32,
    climb: f32,
    carrying: bool,
    carry_vx: f32,
    elapsed: f32,
    pet_times: Vec<f32>,
    allow_auto_wake: bool,

    loco: Locomotion,
    brain: Personality,
    emotes: EmoteSystem,
    fsm: StateMachine,
    rng: Rng,
}

impl Character {
    pub fn new(mob: Box<dyn Mob>, scale: f32, min_x: f32, max_x: f32, max_lift: f32) -> Self {
        let mut loco = Locomotion::new();
        loco.set_bounds(min_x, max_x);
        loco.scale = scale.max(1e-4);

        let mut character = Self {
            mob,
            x: 0.0,
            target_x: 0.0,
            lift: 0.0,
            rest_lift: 0.0,
            social_mode: false,
            attention: None,
            scale: scale.max(1e-4),
            min_x: loco.min_x,
            max_x: loco.max_x,
            max_lift: max_lift.max(0.0),

            target: Pose::default(),
            current: Pose::default(),
            overlay: Pose::default(),
            pose_rate: 8.0,
            look_hint: None,
            look_x: 0.0,
            look_y: 0.0,
            look_target_x: 0.0,
            look_target_y: 0.0,
            next_saccade: 1.8,
            expression: Expression::Neutral,
            breath_phase: 0.0,
            climb: 0.0,
            carrying: false,
            carry_vx: 0.0,
            elapsed: 0.0,
            pet_times: Vec::new(),
            allow_auto_wake: true,

            loco,
            brain: Personality::new(),
            emotes: EmoteSystem::new(),
            fsm: StateMachine::new(StateId::Boot),
            rng: Rng::new(0x02_5EED_CAFE_BABE),
        };
        character.go_state(StateId::Boot, StateParams::default());
        character
    }

    /// Swap the active mob body while preserving position, mood, and FSM state.
    pub fn set_mob(&mut self, mut mob: Box<dyn Mob>) {
        self.expression = Expression::Neutral;
        mob.set_expression(self.expression);
        self.mob = mob;
    }

    pub fn set_bounds(&mut self, scale: f32, min_x: f32, max_x: f32, max_lift: f32) {
        self.scale = scale.max(1e-4);
        self.loco.set_bounds(min_x, max_x);
        self.min_x = self.loco.min_x;
        self.max_x = self.loco.max_x;
        self.target_x = self.loco.target_x;
        self.max_lift = max_lift.max(0.0);
    }

    pub fn state_name(&self) -> &'static str {
        self.fsm.current.as_str()
    }

    pub fn facing(&self) -> f32 {
        self.loco.facing
    }

    pub fn climb(&self) -> f32 {
        self.climb
    }

    pub fn expression(&self) -> Expression {
        self.expression
    }

    pub fn target_fps(&self) -> u32 {
        let state = self.fsm.current;
        let moving = self.loco.speed.abs() > 0.01 || self.climb.abs() > 0.01;
        let active =
            self.carrying || moving || (state != StateId::Idle && state != StateId::Sleep);
        if active {
            60
        } else if state == StateId::Sleep {
            15
        } else {
            30
        }
    }

    pub fn active_emotes(&self) -> Vec<Emote> {
        self.emotes.active_emotes()
    }

    pub fn trigger(&mut self, name: &'static str, force: bool) -> bool {
        let Some(next) = StateId::from_name(name) else {
            return false;
        };
        self.trigger_with_params(next, StateParams::default(), force)
    }

    fn trigger_with_params(&mut self, next: StateId, params: StateParams, force: bool) -> bool {
        if !force && self.fsm.current.priority() > next.priority() {
            return false;
        }
        self.go_state(next, params);
        true
    }

    fn go_state(&mut self, requested: StateId, params: StateParams) {
        let aliased = self.mob.alias_state(requested.as_str());
        let next = StateId::from_name(aliased).unwrap_or(requested);

        self.sync_fields_into_loco();
        states::exit_state(self.fsm.current, &mut self.loco);
        self.fsm.transition_to(next, params);
        let emote_lift = self.mob.emote_lift();
        states::enter_state(
            self.fsm.current,
            &self.fsm.params,
            &mut self.fsm.data,
            &mut self.expression,
            &mut self.loco,
            &self.brain,
            &mut self.emotes,
            &mut self.rng,
            emote_lift,
            self.scale,
            self.lift,
            &mut self.rest_lift,
            self.social_mode,
            self.attention,
        );
        self.mob.set_expression(self.expression);
        self.sync_loco_into_fields();
    }

    /// Record a pet tap; wakes sleeping pets via `surprised -> wake`, dances on 6+ pets within 3s.
    pub fn pet(&mut self) {
        let now = self.elapsed;
        self.pet_times.retain(|&t| now - t < PET_WINDOW);
        self.pet_times.push(now);
        let count = self.pet_times.len() as u32;

        if matches!(self.fsm.current, StateId::Sleep | StateId::Sleepy) {
            self.trigger_with_params(
                StateId::Surprised,
                StateParams {
                    then: Some(StateId::Wake),
                    ..StateParams::default()
                },
                true,
            );
        } else if count >= 6 && self.fsm.current != StateId::Dance {
            self.trigger_with_params(
                StateId::Dance,
                StateParams {
                    then: Some(StateId::Idle),
                    ..StateParams::default()
                },
                true,
            );
        } else {
            self.trigger_with_params(
                StateId::Pet,
                StateParams {
                    count: Some(count),
                    then: Some(StateId::Idle),
                    ..StateParams::default()
                },
                true,
            );
        }
    }

    pub fn start_carry(&mut self) {
        self.carrying = true;
        self.carry_vx = 0.0;
        self.loco.speed = 0.0;
        self.trigger_with_params(StateId::Carried, StateParams::default(), true);
    }

    pub fn drag_to(&mut self, x: f32, lift: f32, vx: f32) {
        let clamped_x = x.clamp(self.min_x, self.max_x);
        self.x = clamped_x;
        self.target_x = clamped_x;
        self.loco.x = clamped_x;
        self.loco.target_x = clamped_x;
        self.loco.speed = 0.0;
        self.lift = lift.max(0.0);
        self.carry_vx = vx;
        self.attention = None;
    }

    pub fn release_drag(&mut self, vx: f32, vy: f32) {
        self.carrying = false;
        self.carry_vx = 0.0;
        let speed = vx.hypot(vy);
        if speed < THROW_SPEED * self.scale {
            self.trigger_with_params(
                StateId::Settle,
                StateParams {
                    then: Some(StateId::Idle),
                    ..StateParams::default()
                },
                true,
            );
        } else {
            self.trigger_with_params(
                StateId::Drop,
                StateParams {
                    vx: Some(vx),
                    vy: Some(vy),
                    then: Some(StateId::Idle),
                    ..StateParams::default()
                },
                true,
            );
        }
    }

    pub fn update(&mut self, dt: f32, settings: &Settings) {
        let dt = dt.max(0.0);
        self.elapsed += dt;
        self.sync_fields_into_loco();

        self.target = Pose::default();
        self.overlay = Pose::default();
        self.pose_rate = 8.0;
        self.look_hint = None;

        let t = self.fsm.advance(dt);
        let current_state = self.fsm.current;
        let emote_lift = self.mob.emote_lift();
        let next = {
            let mut ctx = states::StateCtx {
                target: &mut self.target,
                overlay: &mut self.overlay,
                pose_rate: &mut self.pose_rate,
                look_hint: &mut self.look_hint,
                expression: &mut self.expression,
                loco: &mut self.loco,
                brain: &self.brain,
                emotes: &mut self.emotes,
                rng: &mut self.rng,
                settings,
                emote_lift,
                scale: self.scale,
                lift: &mut self.lift,
                rest_lift: &mut self.rest_lift,
                max_lift: self.max_lift,
                social_mode: self.social_mode,
                allow_auto_wake: self.allow_auto_wake,
                attention: self.attention,
                carry_vx: self.carry_vx,
            };
            states::update_state(
                current_state,
                &mut ctx,
                dt,
                t,
                &mut self.fsm.data,
                &self.fsm.params,
            )
        };
        self.sync_loco_into_fields();
        if let Some(tr) = next {
            self.go_state(tr.state, tr.params);
        }

        let state = self.fsm.current;
        self.brain.update(dt, state);

        self.loco.max_speed = 0.9 * (settings.walk_speed as f32).max(0.0);
        self.loco.update(dt, self.scale);

        if !state.free_lift() {
            self.rest_lift = self.rest_lift.clamp(0.0, self.max_lift);
            let max_v = 1.4 * (settings.walk_speed as f32).max(0.0) * self.scale;
            let step = ((self.rest_lift - self.lift) * 3.0).clamp(-max_v, max_v) * dt;
            self.lift += step;
            let vel = step / dt.max(1e-3) / self.scale;
            self.climb = damp(self.climb, vel, 6.0, dt);
        } else {
            self.climb *= (-6.0 * dt).exp();
        }

        damp_pose(&mut self.current, &self.target, self.pose_rate, dt);
        let mut final_pose = add_pose(&self.current, &self.overlay);
        self.apply_walk(&mut final_pose);
        self.apply_gaze(&mut final_pose, state, dt);

        let sleeping = state == StateId::Sleep;
        self.breath_phase += dt * if sleeping { 1.1 } else { 1.7 };
        let breath = self.breath_phase.sin() * if sleeping { 1.8 } else { 1.0 };

        self.mob.set_expression(self.expression);
        let lean = self.loco.walk_amount * 0.28;
        self.mob.apply_pose(
            &final_pose,
            breath,
            self.loco.walk_amount,
            self.loco.phase,
            lean,
            self.climb,
        );
        self.mob.animate(dt);
        self.emotes.update(dt);
        self.sync_loco_into_fields();
    }

    fn apply_walk(&self, f: &mut Pose) {
        let w = self.loco.walk_amount;
        if w < 0.001 {
            return;
        }
        let s = self.loco.phase.sin();
        let c = self.loco.phase.cos();
        f.body_y += s.abs() * 0.02 * w;
        f.torso_roll += s * 0.02 * w;
        f.head_roll -= s * 0.03 * w;
        f.head_pitch += c * 0.02 * w;
        f.torso_pitch += 0.05 * w;
        f.arm_swing_l += 0.1 * w;
        f.arm_swing_r += 0.1 * w;
    }

    fn apply_gaze(&mut self, f: &mut Pose, state: StateId, dt: f32) {
        let look = if let (Some((ax, ay)), true) = (self.attention, state.attentive()) {
            let head_y = self.lift + self.mob.height() * self.scale * 0.75;
            let dx = ax - self.loco.x;
            let dy = ay - head_y;
            let dz = GAZE_DEPTH;
            let yaw = dx.atan2(dz);
            let pitch = dy.atan2(dx.hypot(dz));
            self.loco.idle_facing = (yaw * 0.45).clamp(-0.6, 0.6);
            Some([
                ((yaw - self.loco.facing) / 0.9).clamp(-1.0, 1.0),
                (pitch / 0.5).clamp(-1.0, 1.0),
            ])
        } else {
            self.loco.idle_facing = 0.0;
            self.look_hint
        };

        let auto_look = look.is_none() && state.auto_look();
        if let Some([lx, ly]) = look {
            self.look_target_x = lx.clamp(-1.0, 1.0);
            self.look_target_y = ly.clamp(-1.0, 1.0);
        } else if !state.auto_look() {
            self.look_target_x = 0.0;
            self.look_target_y = 0.0;
        } else if auto_look {
            self.next_saccade -= dt;
            if self.next_saccade <= 0.0 {
                self.next_saccade = self.rng.range(0.8, 3.2);
                if self.rng.next_f32() < 0.3 {
                    self.look_target_x = 0.0;
                    self.look_target_y = 0.0;
                } else {
                    self.look_target_x = self.rng.range(-0.75, 0.75);
                    self.look_target_y = self.rng.range(-0.4, 0.35);
                }
            }
        }

        self.look_x = damp(self.look_x, self.look_target_x, 16.0, dt);
        self.look_y = damp(self.look_y, self.look_target_y, 16.0, dt);
        f.head_yaw += self.look_x * 0.45;
        f.head_pitch -= self.look_y * 0.3;
    }

    fn sync_fields_into_loco(&mut self) {
        self.loco.x = self.x;
        self.loco.target_x = self.target_x.clamp(self.min_x, self.max_x);
        self.loco.set_bounds(self.min_x, self.max_x);
    }

    fn sync_loco_into_fields(&mut self) {
        self.x = self.loco.x;
        self.target_x = self.loco.target_x;
        self.min_x = self.loco.min_x;
        self.max_x = self.loco.max_x;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mobs::create_mob;
    use crate::settings::{MobKind, Settings};

    fn make_character(kind: MobKind) -> Character {
        Character::new(create_mob(kind), 1.0, -3.0, 3.0, 4.0)
    }

    fn step(c: &mut Character, settings: &Settings, dt: f32, total: f32) {
        let mut elapsed = 0.0_f32;
        while elapsed + 1e-6 < total {
            let h = dt.min(total - elapsed);
            c.update(h, settings);
            elapsed += h;
        }
    }

    #[test]
    fn boot_transitions_to_idle_via_wave() {
        let settings = Settings::default();
        let mut c = make_character(MobKind::Bee);
        assert_eq!(c.state_name(), "boot");

        // Still booting before 2.4s
        step(&mut c, &settings, 0.05, 2.0);
        assert_eq!(c.state_name(), "boot");

        // After > 2.4s transitions to wave
        step(&mut c, &settings, 0.05, 0.5);
        assert_eq!(c.state_name(), "wave");

        // After > 2.8s in wave transitions to idle
        step(&mut c, &settings, 0.05, 2.9);
        assert_eq!(c.state_name(), "idle");
    }

    #[test]
    fn six_pets_trigger_dance() {
        let settings = Settings::default();
        let mut c = make_character(MobKind::Bee);
        assert!(c.trigger("idle", true));

        for i in 0..5 {
            c.pet();
            assert_eq!(c.state_name(), "pet", "pet #{} should stay in pet", i + 1);
            c.update(0.1, &settings);
        }

        // 6th pet within 3s window triggers dance
        c.pet();
        assert_eq!(c.state_name(), "dance");
    }

    #[test]
    fn release_drag_threshold() {
        let scale = 0.8;
        let mut c = Character::new(create_mob(MobKind::Bee), scale, -4.0, 4.0, 4.0);

        // Below threshold: speed < 3.5 * scale -> settle
        c.start_carry();
        assert_eq!(c.state_name(), "carried");
        c.drag_to(0.5, 1.0, 1.0);
        c.release_drag(3.5 * scale * 0.9, 0.0);
        assert_eq!(c.state_name(), "settle");

        // At/above threshold: speed >= 3.5 * scale -> drop
        c.start_carry();
        assert_eq!(c.state_name(), "carried");
        c.drag_to(0.5, 1.0, 3.0);
        c.release_drag(3.5 * scale, 0.0);
        assert_eq!(c.state_name(), "drop");
    }

    #[test]
    fn target_fps_adapts_by_state() {
        let settings = Settings::default();
        let mut c = make_character(MobKind::Bee);

        assert!(c.trigger("sleep", true));
        assert_eq!(c.target_fps(), 15);

        assert!(c.trigger("idle", true));
        c.update(0.016, &settings);
        assert_eq!(c.target_fps(), 30);

        assert!(c.trigger("walk", true));
        assert_eq!(c.target_fps(), 60);

        assert!(c.trigger("carried", true));
        assert_eq!(c.target_fps(), 60);

        assert!(c.trigger("wave", true));
        assert_eq!(c.target_fps(), 60);
    }

    #[test]
    fn emote_spawns_and_expires() {
        let settings = Settings::default();
        let mut c = make_character(MobKind::Bee);
        assert!(c.trigger("pet", true));

        let emotes = c.active_emotes();
        assert!(!emotes.is_empty(), "expected heart emote on pet");
        assert_eq!(emotes[0].glyph, '♥');

        // Still alive just before 1.8s
        step(&mut c, &settings, 0.05, 1.7);
        assert!(
            c.active_emotes().iter().any(|e| e.glyph == '♥'),
            "heart emote should still be alive at 1.7s"
        );

        // Expires after 1.8s total
        step(&mut c, &settings, 0.05, 0.15);
        assert!(
            c.active_emotes().iter().all(|e| e.glyph != '♥'),
            "heart emote should expire after 1.8s"
        );
    }

    #[test]
    fn pet_wakes_sleeping_character_via_surprised_then_wake() {
        let settings = Settings::default();
        let mut c = make_character(MobKind::Bee);
        assert!(c.trigger("sleep", true));
        c.pet();
        assert_eq!(c.state_name(), "surprised");
        step(&mut c, &settings, 0.05, 1.7);
        assert_eq!(c.state_name(), "wake");
        step(&mut c, &settings, 0.05, 3.1);
        assert_eq!(c.state_name(), "idle");
    }

    #[test]
    fn priority_blocks_lower_priority_unless_forced() {
        let mut c = make_character(MobKind::Bee);
        assert_eq!(c.state_name(), "boot"); // priority 9
        assert!(!c.trigger("idle", false)); // priority 0
        assert_eq!(c.state_name(), "boot");
        assert!(c.trigger("idle", true));
        assert_eq!(c.state_name(), "idle");
    }

    #[test]
    fn drop_lands_at_floor_without_bounce() {
        let settings = Settings::default();
        let mut c = make_character(MobKind::Bee);
        c.start_carry();
        c.drag_to(0.0, 0.3, 0.0);
        c.release_drag(3.0, -4.0);
        assert_eq!(c.state_name(), "drop");
        for _ in 0..30 {
            c.update(0.05, &settings);
            assert!(c.lift >= 0.0);
            if c.state_name() == "idle" {
                break;
            }
        }
        assert_eq!(c.lift, 0.0);
        assert_eq!(c.rest_lift, 0.0);
        assert!(c.x > 0.0, "expected horizontal throw displacement to persist on landing");
        assert_eq!(c.state_name(), "idle");
    }

    #[test]
    fn axolotl_boot_remaps_wave_to_happy() {
        let settings = Settings::default();
        let mut c = make_character(MobKind::Axolotl);
        step(&mut c, &settings, 0.05, 2.5);
        assert_eq!(c.state_name(), "happy");
        step(&mut c, &settings, 0.05, 3.1);
        assert_eq!(c.state_name(), "idle");
    }
}
