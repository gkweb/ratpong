//! Drawing for menu, lobby, in-game, and game-over screens.

use ratatui::{
    layout::{Alignment, Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    symbols::Marker,
    text::{Line, Span},
    widgets::{
        canvas::{Canvas, Context, Rectangle},
        Block, BorderType, Paragraph, Wrap,
    },
    Frame,
};
use ratpong_core::{arena, GameState, Phase, Side};

use crate::app::{App, Screen};
use crate::theme;

pub fn draw(frame: &mut Frame, app: &App) {
    let area = frame.area();
    frame.render_widget(
        Block::default().style(Style::default().bg(theme::BG_DEEP_SPACE)),
        area,
    );
    match &app.screen {
        Screen::Menu(menu) => draw_menu(frame, area, menu, app),
        Screen::Lobby(lobby) => draw_lobby(frame, area, lobby),
        Screen::Game(_) => draw_game(frame, area, app),
        Screen::GameOver { winner, mode } => draw_game_over(frame, area, *winner, mode, app),
    }
}

fn draw_menu(frame: &mut Frame, area: Rect, menu: &crate::app::MenuState, app: &App) {
    let [_top, banner_area, body, footer] = Layout::vertical([
        Constraint::Fill(1),
        Constraint::Length(theme::RAT_BANNER.len() as u16 + 2),
        Constraint::Length(10),
        Constraint::Length(2),
    ])
    .areas(area);

    let banner_lines: Vec<Line> = theme::RAT_BANNER
        .iter()
        .map(|s| Line::from(Span::styled(*s, Style::default().fg(theme::ACCENT))).centered())
        .collect();
    let banner = Paragraph::new(banner_lines).alignment(Alignment::Center);
    frame.render_widget(banner, banner_area);

    let items = ["Practice (vs AI)", "Host a game", "Join a game", "Quit"];
    let lines: Vec<Line> = items
        .iter()
        .enumerate()
        .map(|(i, label)| {
            let style = if i == menu.selected {
                Style::default()
                    .fg(theme::ACCENT)
                    .add_modifier(Modifier::BOLD | Modifier::REVERSED)
            } else {
                Style::default().fg(theme::HUD)
            };
            let marker = if i == menu.selected { "» " } else { "  " };
            Line::from(format!("{marker}{label}")).style(style).centered()
        })
        .collect();
    let menu_widget = Paragraph::new(lines).alignment(Alignment::Center);
    frame.render_widget(menu_widget, body);

    let hint = Line::from(vec![
        Span::styled("↑/↓ ", Style::default().fg(theme::ACCENT)),
        Span::styled("select  ", Style::default().fg(theme::HUD)),
        Span::styled("Enter ", Style::default().fg(theme::ACCENT)),
        Span::styled("confirm  ", Style::default().fg(theme::HUD)),
        Span::styled("q ", Style::default().fg(theme::ACCENT)),
        Span::styled("quit", Style::default().fg(theme::HUD)),
    ])
    .centered();
    let version = Line::from(format!("ratpong v{}  {}", env!("CARGO_PKG_VERSION"), theme::TINY_RAT))
        .style(Style::default().fg(theme::STAR_DIM))
        .centered();
    let footer_widget =
        Paragraph::new(vec![hint, version]).alignment(Alignment::Center);
    frame.render_widget(footer_widget, footer);

    // status line for transient errors
    if let Some(msg) = &app.status_msg {
        let banner_msg = Paragraph::new(Line::from(Span::styled(
            msg.as_str(),
            Style::default().fg(Color::LightRed),
        )))
        .alignment(Alignment::Center);
        let row = Rect {
            x: area.x,
            y: area.y + area.height.saturating_sub(3),
            width: area.width,
            height: 1,
        };
        frame.render_widget(banner_msg, row);
    }
}

fn draw_lobby(frame: &mut Frame, area: Rect, lobby: &crate::app::LobbyState) {
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(theme::ACCENT))
        .title(Line::from(" :: ratpong :: lobby :: ").centered())
        .style(Style::default().bg(theme::BG_DEEP_SPACE).fg(theme::HUD));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let [info, link, hint] = Layout::vertical([
        Constraint::Length(5),
        Constraint::Length(8),
        Constraint::Min(1),
    ])
    .areas(inner);

    let info_text = vec![
        Line::from(Span::styled(
            lobby.headline.clone(),
            Style::default().fg(theme::ACCENT).add_modifier(Modifier::BOLD),
        ))
        .centered(),
        Line::from("").centered(),
        Line::from(Span::styled(
            lobby.status.clone(),
            Style::default().fg(theme::HUD),
        ))
        .centered(),
    ];
    frame.render_widget(Paragraph::new(info_text), info);

    let mut link_lines = Vec::new();
    if let Some(short) = &lobby.share_url {
        link_lines.push(
            Line::from(vec![
                Span::styled("share: ", Style::default().fg(theme::STAR_DIM)),
                Span::styled(short.clone(), Style::default().fg(theme::CHEESE).bold()),
            ])
            .centered(),
        );
    }
    if let Some(deep) = &lobby.deep_link {
        link_lines.push(
            Line::from(vec![
                Span::styled("deep:  ", Style::default().fg(theme::STAR_DIM)),
                Span::styled(deep.clone(), Style::default().fg(theme::RAT_RIGHT)),
            ])
            .centered(),
        );
    }
    if let Some(raw) = &lobby.raw_token {
        link_lines.push(Line::from("").centered());
        link_lines.push(
            Line::from(Span::styled(
                "raw endpoint id (fallback):",
                Style::default().fg(theme::STAR_DIM),
            ))
            .centered(),
        );
        link_lines.push(
            Line::from(Span::styled(
                raw.clone(),
                Style::default().fg(theme::RAT_LEFT),
            ))
            .centered(),
        );
    }
    frame.render_widget(
        Paragraph::new(link_lines).wrap(Wrap { trim: true }),
        link,
    );

    let hint_widget = Paragraph::new(Line::from(vec![
        Span::styled("Esc ", Style::default().fg(theme::ACCENT)),
        Span::styled("cancel", Style::default().fg(theme::HUD)),
    ]))
    .alignment(Alignment::Center);
    frame.render_widget(hint_widget, hint);
}

fn draw_game(frame: &mut Frame, area: Rect, app: &App) {
    let state = app.game_state();
    let local_side = app.local_side();

    let [score_area, play_area, footer] = Layout::vertical([
        Constraint::Length(3),
        Constraint::Min(5),
        Constraint::Length(1),
    ])
    .areas(area);

    draw_score(frame, score_area, state, local_side);
    draw_playfield(frame, play_area, state, app);

    let footer_line = match state.phase {
        Phase::Serving { countdown_ticks } => {
            let secs =
                (countdown_ticks as f32 / arena::TICK_HZ as f32).ceil() as u32;
            format!("serving in {secs}…  W/S or ↑/↓ to move  q to quit")
        }
        Phase::Playing => "W/S or ↑/↓ to move  q to quit".to_string(),
        Phase::GameOver { .. } => String::new(),
    };
    let footer_widget = Paragraph::new(Line::from(Span::styled(
        footer_line,
        Style::default().fg(theme::STAR_DIM),
    )))
    .alignment(Alignment::Center);
    frame.render_widget(footer_widget, footer);
}

fn draw_score(frame: &mut Frame, area: Rect, state: &GameState, local_side: Side) {
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(theme::NEBULA))
        .style(Style::default().bg(theme::BG_DEEP_SPACE));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let left_label = if local_side == Side::Left { "you" } else { "opp" };
    let right_label = if local_side == Side::Right { "you" } else { "opp" };
    let line = Line::from(vec![
        Span::styled(
            format!(" {} ", left_label),
            Style::default().fg(theme::RAT_LEFT),
        ),
        Span::styled(
            format!(" {} ", state.score.0),
            Style::default().fg(theme::CHEESE).bold(),
        ),
        Span::styled("  ✦  ", Style::default().fg(theme::ACCENT)),
        Span::styled(
            format!(" {} ", state.score.1),
            Style::default().fg(theme::CHEESE).bold(),
        ),
        Span::styled(
            format!(" {} ", right_label),
            Style::default().fg(theme::RAT_RIGHT),
        ),
    ])
    .alignment(Alignment::Center);
    frame.render_widget(Paragraph::new(line), inner);
}

fn draw_playfield(frame: &mut Frame, area: Rect, state: &GameState, app: &App) {
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(theme::NEBULA));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let starfield_seed = app.starfield_seed;
    let snapshot = *state;
    let canvas = Canvas::default()
        .marker(Marker::HalfBlock)
        .x_bounds([0.0, arena::WIDTH as f64])
        .y_bounds([0.0, arena::HEIGHT as f64])
        .paint(move |ctx| paint_arena(ctx, &snapshot, starfield_seed));
    frame.render_widget(canvas, inner);
}

fn paint_arena(ctx: &mut Context, state: &GameState, starfield_seed: u64) {
    // starfield — sparse, deterministic per seed, gently twinkles via app.starfield_seed
    let stars = 70;
    for i in 0..stars {
        let h = theme::splitmix(starfield_seed ^ (i as u64) ^ 0xA1B2C3);
        let x = (h % 1024) as f64 / 1024.0 * arena::WIDTH as f64;
        let y = ((h >> 10) % 1024) as f64 / 1024.0 * arena::HEIGHT as f64;
        let (ch, color) = theme::starfield_char(h);
        ctx.print(x, arena::HEIGHT as f64 - y, Span::styled(String::from(ch), Style::default().fg(color)));
    }

    // center dashed line
    let mut y = 4.0;
    while y < arena::HEIGHT as f64 - 2.0 {
        ctx.draw(&Rectangle {
            x: arena::WIDTH as f64 / 2.0 - 0.3,
            y,
            width: 0.6,
            height: 2.0,
            color: theme::NEBULA,
        });
        y += 5.0;
    }

    // paddles — rat-ships drawn as bordered rectangles
    let paddle_w = 2.0;
    let half = arena::PADDLE_HEIGHT as f64 / 2.0;

    ctx.draw(&Rectangle {
        x: arena::PADDLE_X_OFFSET as f64 - paddle_w / 2.0,
        y: arena::HEIGHT as f64 - (state.paddle_l as f64 + half),
        width: paddle_w,
        height: arena::PADDLE_HEIGHT as f64,
        color: theme::RAT_LEFT,
    });
    ctx.print(
        arena::PADDLE_X_OFFSET as f64,
        arena::HEIGHT as f64 - state.paddle_l as f64,
        Span::styled("◆", Style::default().fg(theme::CHEESE)),
    );

    ctx.draw(&Rectangle {
        x: arena::WIDTH as f64 - arena::PADDLE_X_OFFSET as f64 - paddle_w / 2.0,
        y: arena::HEIGHT as f64 - (state.paddle_r as f64 + half),
        width: paddle_w,
        height: arena::PADDLE_HEIGHT as f64,
        color: theme::RAT_RIGHT,
    });
    ctx.print(
        arena::WIDTH as f64 - arena::PADDLE_X_OFFSET as f64,
        arena::HEIGHT as f64 - state.paddle_r as f64,
        Span::styled("◆", Style::default().fg(theme::CHEESE)),
    );

    // cheese-asteroid ball
    let trail_steps = 4;
    for i in 1..=trail_steps {
        let t = i as f32 * 0.04;
        let tx = (state.ball.x - state.ball_vel.x * t) as f64;
        let ty = arena::HEIGHT as f64 - (state.ball.y - state.ball_vel.y * t) as f64;
        if tx > 0.0 && tx < arena::WIDTH as f64 {
            let alpha = 1.0 - (i as f32 / (trail_steps + 1) as f32);
            let col = blend(theme::CHEESE_TRAIL, theme::BG_DEEP_SPACE, alpha);
            ctx.draw(&Rectangle {
                x: tx - 0.4,
                y: ty - 0.4,
                width: 0.8,
                height: 0.8,
                color: col,
            });
        }
    }
    ctx.print(
        state.ball.x as f64,
        arena::HEIGHT as f64 - state.ball.y as f64,
        Span::styled("◇", Style::default().fg(theme::CHEESE).bold()),
    );
}

fn blend(a: Color, b: Color, t: f32) -> Color {
    let (ar, ag, ab) = unpack(a);
    let (br, bg, bb) = unpack(b);
    let r = lerp(ar, br, t);
    let g = lerp(ag, bg, t);
    let b = lerp(ab, bb, t);
    Color::Rgb(r, g, b)
}

fn unpack(c: Color) -> (u8, u8, u8) {
    match c {
        Color::Rgb(r, g, b) => (r, g, b),
        _ => (255, 255, 255),
    }
}

fn lerp(a: u8, b: u8, t: f32) -> u8 {
    let af = a as f32;
    let bf = b as f32;
    (af + (bf - af) * t.clamp(0.0, 1.0)) as u8
}

fn draw_game_over(
    frame: &mut Frame,
    area: Rect,
    winner: Side,
    mode: &crate::app::GameMode,
    app: &App,
) {
    let block = Block::bordered()
        .border_type(BorderType::Double)
        .border_style(Style::default().fg(theme::ACCENT))
        .title(Line::from(" :: game over :: ").centered())
        .style(Style::default().bg(theme::BG_DEEP_SPACE).fg(theme::HUD));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let local = app.local_side();
    let won = winner == local && !matches!(mode, crate::app::GameMode::Practice);
    let line_main = if matches!(mode, crate::app::GameMode::Practice) {
        match winner {
            Side::Left => "the bot ate your cheese  🐭🧀",
            Side::Right => "you out-pongéd the bot  ✨",
        }
    } else if won {
        "you won the cheese war"
    } else {
        "you ceded the asteroid belt"
    };

    let state = app.game_state();
    let lines = vec![
        Line::from(""),
        Line::from(Span::styled(
            line_main,
            Style::default().fg(theme::ACCENT).bold(),
        ))
        .centered(),
        Line::from("").centered(),
        Line::from(Span::styled(
            format!("final: {} – {}", state.score.0, state.score.1),
            Style::default().fg(theme::CHEESE),
        ))
        .centered(),
        Line::from("").centered(),
        Line::from(Span::styled(
            "Enter — back to menu    q — quit",
            Style::default().fg(theme::HUD),
        ))
        .centered(),
    ];
    frame.render_widget(Paragraph::new(lines), inner);
}
