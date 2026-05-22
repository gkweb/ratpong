//! Shared game state, deterministic physics tick, and wire protocol.
//!
//! No I/O, no async. Both the host's authoritative loop and the AI driver
//! call [`tick`] directly. The TUI renders [`GameState`] verbatim.

use serde::{Deserialize, Serialize};

pub mod arena {
    pub const WIDTH: f32 = 160.0;
    pub const HEIGHT: f32 = 90.0;

    pub const PADDLE_HEIGHT: f32 = 14.0;
    pub const PADDLE_X_OFFSET: f32 = 4.0;
    /// Units the paddle snaps per `PaddleInput::Up`/`Down`.
    /// Terminals don't emit key-release events, so input is consumed per tick
    /// (the TUI resets `local_input` to `None` after each `tick`). This is the
    /// step size of one keypress; held keys repeat via the OS at ~25–30 Hz.
    pub const PADDLE_STEP: f32 = 4.0;

    pub const BALL_RADIUS: f32 = 1.5;
    pub const BALL_START_SPEED: f32 = 60.0;
    pub const BALL_MAX_SPEED: f32 = 160.0;
    pub const BALL_ACCEL_ON_HIT: f32 = 1.06;

    pub const WIN_SCORE: u8 = 11;
    pub const TICK_HZ: u32 = 60;
    pub const TICK_DT: f32 = 1.0 / TICK_HZ as f32;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Side {
    Left,
    Right,
}

impl Side {
    pub fn other(self) -> Side {
        match self {
            Side::Left => Side::Right,
            Side::Right => Side::Left,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PaddleInput {
    Up,
    Down,
    #[default]
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

impl Vec2 {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GameState {
    pub ball: Vec2,
    pub ball_vel: Vec2,
    pub paddle_l: f32,
    pub paddle_r: f32,
    pub score: (u8, u8),
    pub tick: u64,
    pub serving: Side,
    pub phase: Phase,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Phase {
    Serving { countdown_ticks: u32 },
    Playing,
    GameOver { winner: Side },
}

impl GameState {
    pub fn new() -> Self {
        Self::serve(Side::Right, (0, 0))
    }

    fn serve(serving: Side, score: (u8, u8)) -> Self {
        let dir_x = match serving {
            Side::Left => 1.0,
            Side::Right => -1.0,
        };
        Self {
            ball: Vec2::new(arena::WIDTH / 2.0, arena::HEIGHT / 2.0),
            ball_vel: Vec2::new(dir_x * arena::BALL_START_SPEED, 0.0),
            paddle_l: arena::HEIGHT / 2.0,
            paddle_r: arena::HEIGHT / 2.0,
            score,
            tick: 0,
            serving,
            phase: Phase::Serving {
                countdown_ticks: arena::TICK_HZ * 2,
            },
        }
    }
}

impl Default for GameState {
    fn default() -> Self {
        Self::new()
    }
}

/// Advance the game state by one tick.
///
/// Deterministic given identical inputs — required for any future rollback
/// or replay work.
pub fn tick(state: &GameState, input_l: PaddleInput, input_r: PaddleInput) -> GameState {
    let mut s = *state;
    s.tick = s.tick.wrapping_add(1);

    s.paddle_l = move_paddle(s.paddle_l, input_l);
    s.paddle_r = move_paddle(s.paddle_r, input_r);

    match s.phase {
        Phase::GameOver { .. } => return s,
        Phase::Serving { countdown_ticks } => {
            if countdown_ticks > 0 {
                s.phase = Phase::Serving {
                    countdown_ticks: countdown_ticks - 1,
                };
                return s;
            }
            s.phase = Phase::Playing;
        }
        Phase::Playing => {}
    }

    s.ball.x += s.ball_vel.x * arena::TICK_DT;
    s.ball.y += s.ball_vel.y * arena::TICK_DT;

    if s.ball.y - arena::BALL_RADIUS <= 0.0 && s.ball_vel.y < 0.0 {
        s.ball.y = arena::BALL_RADIUS;
        s.ball_vel.y = -s.ball_vel.y;
    } else if s.ball.y + arena::BALL_RADIUS >= arena::HEIGHT && s.ball_vel.y > 0.0 {
        s.ball.y = arena::HEIGHT - arena::BALL_RADIUS;
        s.ball_vel.y = -s.ball_vel.y;
    }

    let paddle_l_x = arena::PADDLE_X_OFFSET;
    let paddle_r_x = arena::WIDTH - arena::PADDLE_X_OFFSET;

    if s.ball_vel.x < 0.0
        && s.ball.x - arena::BALL_RADIUS <= paddle_l_x
        && hits_paddle(s.ball.y, s.paddle_l)
    {
        s.ball.x = paddle_l_x + arena::BALL_RADIUS;
        bounce_paddle(&mut s.ball_vel, s.ball.y, s.paddle_l);
    } else if s.ball_vel.x > 0.0
        && s.ball.x + arena::BALL_RADIUS >= paddle_r_x
        && hits_paddle(s.ball.y, s.paddle_r)
    {
        s.ball.x = paddle_r_x - arena::BALL_RADIUS;
        bounce_paddle(&mut s.ball_vel, s.ball.y, s.paddle_r);
        s.ball_vel.x = -s.ball_vel.x.abs();
    }

    if s.ball.x < 0.0 {
        s.score.1 = s.score.1.saturating_add(1);
        s = after_point(s, Side::Left);
    } else if s.ball.x > arena::WIDTH {
        s.score.0 = s.score.0.saturating_add(1);
        s = after_point(s, Side::Right);
    }

    s
}

fn move_paddle(y: f32, input: PaddleInput) -> f32 {
    let dy = match input {
        PaddleInput::Up => -arena::PADDLE_STEP,
        PaddleInput::Down => arena::PADDLE_STEP,
        PaddleInput::None => 0.0,
    };
    let half = arena::PADDLE_HEIGHT / 2.0;
    (y + dy).clamp(half, arena::HEIGHT - half)
}

fn hits_paddle(ball_y: f32, paddle_y: f32) -> bool {
    let half = arena::PADDLE_HEIGHT / 2.0;
    ball_y >= paddle_y - half - arena::BALL_RADIUS
        && ball_y <= paddle_y + half + arena::BALL_RADIUS
}

fn bounce_paddle(vel: &mut Vec2, ball_y: f32, paddle_y: f32) {
    let offset = (ball_y - paddle_y) / (arena::PADDLE_HEIGHT / 2.0);
    let speed = (vel.x.hypot(vel.y) * arena::BALL_ACCEL_ON_HIT).min(arena::BALL_MAX_SPEED);
    let angle = offset.clamp(-1.0, 1.0) * std::f32::consts::FRAC_PI_3;
    vel.x = -vel.x.signum() * speed * angle.cos();
    vel.y = speed * angle.sin();
}

fn after_point(s: GameState, conceded_by: Side) -> GameState {
    let winner = if s.score.0 >= arena::WIN_SCORE {
        Some(Side::Left)
    } else if s.score.1 >= arena::WIN_SCORE {
        Some(Side::Right)
    } else {
        None
    };
    if let Some(w) = winner {
        let mut over = GameState::serve(conceded_by, s.score);
        over.phase = Phase::GameOver { winner: w };
        return over;
    }
    GameState::serve(conceded_by, s.score)
}

// ---------- wire protocol ----------

/// Sent from joiner to host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClientMsg {
    Hello { name: String },
    Input { tick: u64, input: PaddleInput },
    Quit,
}

/// Sent from host to joiner.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ServerMsg {
    Welcome { you: Side, host_name: String },
    State(GameState),
    GameOver { winner: Side },
}

pub fn encode<T: Serialize>(msg: &T) -> Result<Vec<u8>, postcard::Error> {
    postcard::to_allocvec(msg)
}

pub fn decode<'a, T: Deserialize<'a>>(buf: &'a [u8]) -> Result<T, postcard::Error> {
    postcard::from_bytes(buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_until_playing(mut s: GameState) -> GameState {
        while !matches!(s.phase, Phase::Playing) {
            s = tick(&s, PaddleInput::None, PaddleInput::None);
        }
        s
    }

    #[test]
    fn ball_starts_centered_and_moves() {
        let s = GameState::new();
        assert_eq!(s.ball.x, arena::WIDTH / 2.0);
        let s = run_until_playing(s);
        let after = tick(&s, PaddleInput::None, PaddleInput::None);
        assert_ne!(after.ball.x, s.ball.x);
    }

    #[test]
    fn paddle_clamped_to_arena() {
        let mut s = GameState::new();
        for _ in 0..10_000 {
            s = tick(&s, PaddleInput::Up, PaddleInput::None);
        }
        assert!(s.paddle_l >= arena::PADDLE_HEIGHT / 2.0 - 0.01);
        assert!(s.paddle_l <= arena::PADDLE_HEIGHT / 2.0 + 0.01);
    }

    #[test]
    fn point_scored_when_ball_passes_paddle() {
        let mut s = GameState::new();
        s = run_until_playing(s);
        s.paddle_l = 1.0;
        for _ in 0..1_000 {
            s = tick(&s, PaddleInput::None, PaddleInput::None);
            if s.score.1 > 0 {
                break;
            }
        }
        assert_eq!(s.score.1, 1);
    }

    #[test]
    fn tick_is_deterministic() {
        let s = GameState::new();
        let a = (0..600).fold(s, |acc, i| {
            let inp = if i % 3 == 0 { PaddleInput::Up } else { PaddleInput::Down };
            tick(&acc, inp, PaddleInput::None)
        });
        let b = (0..600).fold(s, |acc, i| {
            let inp = if i % 3 == 0 { PaddleInput::Up } else { PaddleInput::Down };
            tick(&acc, inp, PaddleInput::None)
        });
        assert_eq!(a, b);
    }

    #[test]
    fn client_msg_roundtrips() {
        let msg = ClientMsg::Input {
            tick: 42,
            input: PaddleInput::Up,
        };
        let bytes = encode(&msg).unwrap();
        let back: ClientMsg = decode(&bytes).unwrap();
        assert_eq!(msg, back);
    }

    #[test]
    fn server_msg_roundtrips() {
        let state = GameState::new();
        let msg = ServerMsg::State(state);
        let bytes = encode(&msg).unwrap();
        let back: ServerMsg = decode(&bytes).unwrap();
        assert_eq!(msg, back);
    }
}
