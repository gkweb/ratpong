//! Simple proportional bot. Beatable on purpose — leaves a deadband so the
//! paddle doesn't twitch and overshoots slightly on fast balls.
//!
//! Both human and bot inputs now move the paddle by `arena::PADDLE_STEP` per
//! tick. Without throttling the bot would step every tick (60×4 = 240 units/s)
//! and be unbeatable; `move_every` gates how often it actually moves.

use ratpong_core::{arena, GameState, PaddleInput, Side};

#[derive(Debug, Clone, Copy)]
pub struct Bot {
    pub side: Side,
    /// Dead zone (in arena units). Larger = lazier bot.
    pub deadband: f32,
    /// 0..=1 — fraction of the ball's y velocity used to predict aim point.
    pub lead: f32,
    /// Ticks between moves — the bot returns `None` in between.
    pub move_every: u64,
}

impl Bot {
    pub fn new(side: Side) -> Self {
        Self {
            side,
            deadband: 3.0,
            lead: 0.4,
            move_every: 2,
        }
    }

    pub fn easy(side: Side) -> Self {
        Self {
            side,
            deadband: 8.0,
            lead: 0.15,
            move_every: 3,
        }
    }

    pub fn decide(&self, state: &GameState) -> PaddleInput {
        if !state.tick.is_multiple_of(self.move_every) {
            return PaddleInput::None;
        }
        let paddle_y = match self.side {
            Side::Left => state.paddle_l,
            Side::Right => state.paddle_r,
        };
        let dist_x = match self.side {
            Side::Left => state.ball.x,
            Side::Right => arena::WIDTH - state.ball.x,
        }
        .max(1.0);

        let time_to_arrive = dist_x / state.ball_vel.x.abs().max(1.0);
        let target = state.ball.y + state.ball_vel.y * time_to_arrive * self.lead;
        let target = target.clamp(0.0, arena::HEIGHT);

        let dy = target - paddle_y;
        if dy.abs() < self.deadband {
            PaddleInput::None
        } else if dy < 0.0 {
            PaddleInput::Up
        } else {
            PaddleInput::Down
        }
    }
}
