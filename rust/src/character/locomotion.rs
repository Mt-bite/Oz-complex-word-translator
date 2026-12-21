//! Horizontal locomotion and facing controller ported from `src/character/Locomotion.js`.

const WALK_FACING: f32 = 1.0;
const CYCLE_LENGTH: f32 = 0.8;

#[derive(Debug, Clone)]
pub struct Locomotion {
    pub x: f32,
    pub target_x: f32,
    pub speed: f32,
    pub max_speed: f32,
    pub phase: f32,
    pub walk_amount: f32,
    pub facing: f32,
    pub idle_facing: f32,
    pub min_x: f32,
    pub max_x: f32,
    pub scale: f32,
}

impl Default for Locomotion {
    fn default() -> Self {
        Self::new()
    }
}

impl Locomotion {
    pub fn new() -> Self {
        Self {
            x: 0.0,
            target_x: 0.0,
            speed: 0.0,
            max_speed: 0.9,
            phase: 0.0,
            walk_amount: 0.0,
            facing: 0.0,
            idle_facing: 0.0,
            min_x: -3.0,
            max_x: 3.0,
            scale: 1.0,
        }
    }

    pub fn set_bounds(&mut self, min_x: f32, max_x: f32) {
        let (lo, hi) = if min_x <= max_x {
            (min_x, max_x)
        } else {
            (max_x, min_x)
        };
        self.min_x = lo;
        self.max_x = hi;
        self.target_x = self.target_x.clamp(lo, hi);
    }

    pub fn walk_to(&mut self, x: f32) {
        self.target_x = x.clamp(self.min_x, self.max_x);
    }

    pub fn stop(&mut self) {
        self.target_x = self.x;
    }

    pub fn arrived(&self) -> bool {
        (self.target_x - self.x).abs() < 0.04 * self.scale
            && self.speed.abs() < 0.08 * self.scale
    }

    pub fn update(&mut self, dt: f32, scale: f32) {
        let scale = scale.max(1e-4);
        self.scale = scale;
        let vmax = self.max_speed * scale;
        let dx = self.target_x - self.x;
        let desired = if dx.abs() > 0.01 * scale {
            dx.signum() * vmax.min(dx.abs() * 2.5)
        } else {
            0.0
        };
        self.speed += (desired - self.speed) * (1.0 - (-5.0 * dt).exp());
        self.x += self.speed * dt;

        self.walk_amount = if vmax > 1e-6 {
            (self.speed.abs() / (0.35 * vmax)).min(1.0)
        } else {
            0.0
        };
        self.phase += (self.speed.abs() / (CYCLE_LENGTH * scale)) * std::f32::consts::TAU * dt;

        let facing_target = if self.speed.abs() > 0.12 * vmax {
            self.speed.signum() * WALK_FACING
        } else {
            self.idle_facing
        };
        self.facing += (facing_target - self.facing) * (1.0 - (-6.0 * dt).exp());
    }
}
