//! Autonomous energy and action selection ported from `src/character/Personality.js`.

use crate::mobs::Expression;
use crate::settings::Settings;

use super::fsm::{Rng, StateId, StateParams, Transition};

#[derive(Debug, Clone)]
pub struct Personality {
    pub energy: f32,
}

impl Default for Personality {
    fn default() -> Self {
        Self::new()
    }
}

impl Personality {
    pub fn new() -> Self {
        Self { energy: 1.0 }
    }

    pub fn update(&mut self, dt: f32, state: StateId) {
        if state == StateId::Sleep {
            self.energy = (self.energy + dt / 35.0).min(1.0);
        } else {
            self.energy = (self.energy - dt / 420.0).max(0.0);
        }
    }

    pub fn idle_expression(&self) -> Expression {
        if self.energy < 0.3 {
            Expression::Deadpan
        } else {
            Expression::Neutral
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn next_action(
        &self,
        rng: &mut Rng,
        settings: &Settings,
        social_mode: bool,
        x: f32,
        min_x: f32,
        max_x: f32,
        rest_lift: f32,
        max_lift: f32,
        scale: f32,
    ) -> Transition {
        if self.energy < 0.18 {
            return Transition::to(StateId::Sleepy);
        }

        let social_options: &[(StateId, f32)] = &[
            (StateId::Idle, 3.0),
            (StateId::Curious, 1.2),
            (StateId::Happy, 0.8),
            (StateId::Wave, 0.5),
            (StateId::Dance, 0.6),
            (StateId::Excited, 0.4),
        ];
        let roaming_options: [(StateId, f32); 8] = [
            (StateId::Walk, if settings.auto_walk { 4.0 } else { 0.0 }),
            (StateId::Idle, 2.0),
            (StateId::Curious, 1.0),
            (StateId::Happy, 0.5),
            (StateId::Dance, 0.4),
            (StateId::Excited, 0.3),
            (StateId::Sad, 0.2),
            (StateId::Wave, 0.25),
        ];
        let options = if social_mode {
            social_options
        } else {
            &roaming_options
        };

        let name = weighted_pick(rng, options);
        if name != StateId::Walk {
            return Transition::to(name);
        }

        let range = (max_x - min_x).max(0.0);
        let mut target = x;
        for _ in 0..6 {
            if (target - x).abs() >= range * 0.25 {
                break;
            }
            target = rng.range(min_x, max_x);
        }

        let lift = if max_lift > 0.0 {
            let r = rng.next_f32();
            if r < 0.25 {
                Some(0.0)
            } else if r < 0.6 {
                Some(rng.range(0.0, max_lift))
            } else {
                Some((rest_lift + rng.range(-1.5, 1.5) * scale).clamp(0.0, max_lift))
            }
        } else {
            None
        };

        Transition::with_params(
            StateId::Walk,
            StateParams {
                x: Some(target),
                lift,
                ..StateParams::default()
            },
        )
    }
}

fn weighted_pick(rng: &mut Rng, options: &[(StateId, f32)]) -> StateId {
    let total: f32 = options.iter().map(|(_, w)| (*w).max(0.0)).sum();
    if total <= 0.0 {
        return StateId::Idle;
    }
    let mut r = rng.next_f32() * total;
    let mut fallback = StateId::Idle;
    for &(name, w) in options {
        if w <= 0.0 {
            continue;
        }
        fallback = name;
        r -= w;
        if r <= 0.0 {
            return name;
        }
    }
    fallback
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weighted_pick_skips_zero_weight_walk_even_at_zero_roll() {
        let mut rng = Rng::new(1);
        let options = [
            (StateId::Walk, 0.0),
            (StateId::Idle, 2.0),
            (StateId::Curious, 1.0),
        ];
        // Directly verify the exact edge case where a zero-weight first item is skipped.
        assert_ne!(weighted_pick_with_roll(0.0, &options), StateId::Walk);
        assert_eq!(weighted_pick_with_roll(0.0, &options), StateId::Idle);
        for _ in 0..100 {
            assert_ne!(weighted_pick(&mut rng, &options), StateId::Walk);
        }
    }

    fn weighted_pick_with_roll(roll: f32, options: &[(StateId, f32)]) -> StateId {
        let total: f32 = options.iter().map(|(_, w)| (*w).max(0.0)).sum();
        if total <= 0.0 {
            return StateId::Idle;
        }
        let mut r = roll * total;
        let mut fallback = StateId::Idle;
        for &(name, w) in options {
            if w <= 0.0 {
                continue;
            }
            fallback = name;
            r -= w;
            if r <= 0.0 {
                return name;
            }
        }
        fallback
    }
}
