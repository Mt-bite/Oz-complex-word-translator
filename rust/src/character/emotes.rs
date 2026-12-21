//! Floating glyph emotes ported from `src/character/Emotes.js`.

/// Pixels per world unit on the z = 0 plane, matching `src/core/Stage.js`.
pub const PIXELS_PER_UNIT: f32 = 100.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmoteKind {
    Zzz,
    Heart,
    Exclaim,
    Question,
    Note,
    Sparkle,
}

#[derive(Debug, Clone, Copy)]
struct EmoteSpec {
    glyph: char,
    color: [u8; 3],
    size: f32,
    life: f32,
}

impl EmoteKind {
    fn spec(self) -> EmoteSpec {
        match self {
            EmoteKind::Zzz => EmoteSpec {
                glyph: 'Z',
                color: [128, 230, 255],
                size: 0.28,
                life: 2.6,
            },
            EmoteKind::Heart => EmoteSpec {
                glyph: '♥',
                color: [255, 77, 140],
                size: 0.34,
                life: 1.8,
            },
            EmoteKind::Exclaim => EmoteSpec {
                glyph: '!',
                color: [89, 242, 255],
                size: 0.42,
                life: 1.3,
            },
            EmoteKind::Question => EmoteSpec {
                glyph: '?',
                color: [89, 242, 255],
                size: 0.40,
                life: 2.2,
            },
            EmoteKind::Note => EmoteSpec {
                glyph: '♪',
                color: [115, 242, 255],
                size: 0.32,
                life: 1.8,
            },
            EmoteKind::Sparkle => EmoteSpec {
                glyph: '✦',
                color: [153, 255, 255],
                size: 0.32,
                life: 1.4,
            },
        }
    }
}

/// Snapshot of an active emote in screen pixels relative to the pet's head (`PIXELS_PER_UNIT = 100.0`).
///
/// `+screen_dx` is right, `+screen_dy` is down (so negative `screen_dy` floats above the head).
/// `scale` is the world-space sprite scale (`spec.size * character_scale * pop * grow`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Emote {
    pub glyph: char,
    pub color: [u8; 3],
    pub screen_dx: f32,
    pub screen_dy: f32,
    pub scale: f32,
    pub opacity: f32,
}

#[derive(Debug, Clone, Copy)]
struct ActiveEmote {
    kind: EmoteKind,
    spec: EmoteSpec,
    t: f32,
    side: f32,
    emote_lift: f32,
    scale: f32,
    drift: f32,
}

fn ease_out_back(x: f32) -> f32 {
    let xm1 = x - 1.0;
    1.0 + 2.70158 * xm1 * xm1 * xm1 + 1.70158 * xm1 * xm1
}

#[derive(Debug, Default)]
pub struct EmoteSystem {
    active: Vec<ActiveEmote>,
}

impl EmoteSystem {
    pub fn new() -> Self {
        Self { active: Vec::new() }
    }

    pub fn spawn(
        &mut self,
        kind: EmoteKind,
        emote_lift: f32,
        scale: f32,
        side: f32,
        random_drift: f32,
    ) {
        let spec = kind.spec();
        let drift = if side != 0.0 { side } else { random_drift };
        self.active.push(ActiveEmote {
            kind,
            spec,
            t: 0.0,
            side,
            emote_lift,
            scale,
            drift,
        });
    }

    pub fn update(&mut self, dt: f32) {
        for e in &mut self.active {
            e.t += dt;
        }
        self.active.retain(|e| (e.t / e.spec.life) < 1.0 - 1e-6);
    }

    pub fn active_emotes(&self) -> Vec<Emote> {
        self.active
            .iter()
            .map(|e| {
                let k = (e.t / e.spec.life).clamp(0.0, 1.0);
                let pop = ease_out_back((e.t / 0.25).min(1.0));
                let grow = if e.kind == EmoteKind::Zzz {
                    0.6 + k * 0.8
                } else {
                    1.0
                };
                let scale = e.spec.size * e.scale * pop * grow;
                let world_dx =
                    (e.side * 0.5 + e.drift * 0.35 * k + (e.t * 4.0).sin() * 0.03) * e.scale;
                let world_dy = (e.emote_lift + 0.55 * k) * e.scale;
                let opacity = (1.0 - ((k - 0.6) / 0.4).max(0.0)).clamp(0.0, 1.0);
                Emote {
                    glyph: e.spec.glyph,
                    color: e.spec.color,
                    screen_dx: world_dx * PIXELS_PER_UNIT,
                    screen_dy: -world_dy * PIXELS_PER_UNIT,
                    scale,
                    opacity,
                }
            })
            .collect()
    }
}
