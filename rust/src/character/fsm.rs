//! Finite state machine and deterministic PRNG ported from `src/animation/StateMachine.js`.

use crate::mobs::Expression;

/// Small deterministic xorshift64* PRNG so character behavior needs no external crates.
#[derive(Debug, Clone)]
pub(crate) struct Rng(u64);

impl Rng {
    pub(crate) fn new(seed: u64) -> Self {
        Self(if seed == 0 {
            0x9E37_79B9_7F4A_7C15
        } else {
            seed
        })
    }

    #[inline]
    pub(crate) fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// Returns a float uniformly distributed in `[0.0, 1.0)`.
    #[inline]
    pub(crate) fn next_f32(&mut self) -> f32 {
        ((self.next_u64() >> 40) as f32) / ((1u32 << 24) as f32)
    }

    #[inline]
    pub(crate) fn range(&mut self, a: f32, b: f32) -> f32 {
        a + self.next_f32() * (b - a)
    }

    #[inline]
    pub(crate) fn bool(&mut self) -> bool {
        (self.next_u64() & 1) != 0
    }

    #[inline]
    pub(crate) fn pick<'a, T: Copy>(&mut self, items: &'a [T]) -> T {
        let idx = (self.next_u64() as usize) % items.len();
        items[idx]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    L,
    R,
}

impl Side {
    pub fn sign(self) -> f32 {
        match self {
            Side::L => 1.0,
            Side::R => -1.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FidgetKind {
    Tilt,
    LookBack,
    Shrug,
    Hands,
    Sway,
    Face,
}

#[derive(Debug, Clone, Copy)]
pub struct Fidget {
    pub kind: FidgetKind,
    pub t0: f32,
    pub dur: f32,
    pub side: f32,
}

/// All 14 required character states plus `happy`, `sad`, and `excited` (supporting `Axolotl` wave -> happy alias).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateId {
    Boot,
    Idle,
    Walk,
    Happy,
    Sad,
    Curious,
    Pet,
    Dance,
    Excited,
    Wave,
    Sleepy,
    Sleep,
    Wake,
    Surprised,
    Carried,
    Drop,
    Settle,
}

impl StateId {
    pub fn as_str(self) -> &'static str {
        match self {
            StateId::Boot => "boot",
            StateId::Idle => "idle",
            StateId::Walk => "walk",
            StateId::Happy => "happy",
            StateId::Sad => "sad",
            StateId::Curious => "curious",
            StateId::Pet => "pet",
            StateId::Dance => "dance",
            StateId::Excited => "excited",
            StateId::Wave => "wave",
            StateId::Sleepy => "sleepy",
            StateId::Sleep => "sleep",
            StateId::Wake => "wake",
            StateId::Surprised => "surprised",
            StateId::Carried => "carried",
            StateId::Drop => "drop",
            StateId::Settle => "settle",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "boot" => Some(StateId::Boot),
            "idle" => Some(StateId::Idle),
            "walk" => Some(StateId::Walk),
            "happy" => Some(StateId::Happy),
            "sad" => Some(StateId::Sad),
            "curious" => Some(StateId::Curious),
            "pet" => Some(StateId::Pet),
            "dance" => Some(StateId::Dance),
            "excited" => Some(StateId::Excited),
            "wave" => Some(StateId::Wave),
            "sleepy" => Some(StateId::Sleepy),
            "sleep" => Some(StateId::Sleep),
            "wake" => Some(StateId::Wake),
            "surprised" => Some(StateId::Surprised),
            "carried" => Some(StateId::Carried),
            "drop" => Some(StateId::Drop),
            "settle" => Some(StateId::Settle),
            _ => None,
        }
    }

    pub fn priority(self) -> i32 {
        match self {
            StateId::Boot => 9,
            StateId::Carried | StateId::Settle | StateId::Drop => 8,
            StateId::Surprised => 4,
            StateId::Sleep | StateId::Wake => 3,
            StateId::Happy
            | StateId::Sad
            | StateId::Sleepy
            | StateId::Excited
            | StateId::Wave
            | StateId::Pet => 2,
            StateId::Walk | StateId::Curious | StateId::Dance => 1,
            StateId::Idle => 0,
        }
    }

    pub fn auto_look(self) -> bool {
        !matches!(
            self,
            StateId::Boot
                | StateId::Sleepy
                | StateId::Sleep
                | StateId::Wake
                | StateId::Carried
                | StateId::Drop
        )
    }

    pub fn attentive(self) -> bool {
        self != StateId::Sleep
    }

    pub fn free_lift(self) -> bool {
        matches!(self, StateId::Carried | StateId::Drop)
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct StateParams {
    pub then: Option<StateId>,
    pub duration: Option<f32>,
    pub x: Option<f32>,
    pub lift: Option<f32>,
    pub mood: Option<Expression>,
    pub side: Option<Side>,
    pub count: Option<u32>,
    pub vx: Option<f32>,
    pub vy: Option<f32>,
}

#[derive(Debug, Clone, Copy)]
pub struct Transition {
    pub state: StateId,
    pub params: StateParams,
}

impl Transition {
    pub fn to(state: StateId) -> Self {
        Self {
            state,
            params: StateParams::default(),
        }
    }

    pub fn with_params(state: StateId, params: StateParams) -> Self {
        Self { state, params }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct StateData {
    pub base_expr: Expression,
    pub duration: f32,
    pub fidget: Option<Fidget>,
    pub next_fidget: f32,
    pub second: bool,
    pub next_z: f32,
    pub side: f32,
    pub wave_side: Side,
    pub spot: [f32; 2],
    pub count: u32,
    pub vx: f32,
    pub vy: f32,
    pub daze: f32,
    pub spin_dir: f32,
    pub recovered: bool,
    pub next_note: f32,
    pub note_side: f32,
}

impl Default for StateData {
    fn default() -> Self {
        Self {
            base_expr: Expression::Neutral,
            duration: 5.0,
            fidget: None,
            next_fidget: 2.0,
            second: false,
            next_z: 1.2,
            side: 1.0,
            wave_side: Side::R,
            spot: [0.0, 0.0],
            count: 1,
            vx: 0.0,
            vy: 0.0,
            daze: 0.2,
            spin_dir: 1.0,
            recovered: false,
            next_note: 0.2,
            note_side: 1.0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct StateMachine {
    pub current: StateId,
    pub params: StateParams,
    pub data: StateData,
    pub time: f32,
}

impl StateMachine {
    pub fn new(initial: StateId) -> Self {
        Self {
            current: initial,
            params: StateParams::default(),
            data: StateData::default(),
            time: 0.0,
        }
    }

    pub fn transition_to(&mut self, next: StateId, params: StateParams) {
        self.current = next;
        self.params = params;
        self.data = StateData::default();
        self.time = 0.0;
    }

    pub fn advance(&mut self, dt: f32) -> f32 {
        self.time += dt;
        self.time
    }
}
