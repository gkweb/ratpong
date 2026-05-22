//! Top-level app state machine and event loop.

use std::time::Duration;

use crossterm::event::{Event, EventStream, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use futures::StreamExt;
use ratatui::DefaultTerminal;
use ratpong_core::{arena, tick, GameState, PaddleInput, Phase, Side};
use tokio::time::{interval, MissedTickBehavior};

use crate::ai::Bot;
use crate::net::{HostHandle, JoinHandle};
use crate::render;

#[allow(dead_code)] // Lobby/host/join wiring lands in task #4
pub enum Screen {
    Menu(MenuState),
    Lobby(LobbyState),
    Game(Box<GameSession>),
    GameOver { winner: Side, mode: GameMode },
}

#[derive(Default)]
pub struct MenuState {
    pub selected: usize,
}

pub struct LobbyState {
    pub headline: String,
    pub status: String,
    pub deep_link: Option<String>,
    pub share_url: Option<String>,
    pub raw_token: Option<String>,
    pub mode: LobbyMode,
}

#[allow(dead_code)]
pub enum LobbyMode {
    Hosting { host: Box<HostHandle> },
    Joining { join: Box<JoinHandle> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameMode {
    Practice,
    Host,
    Join,
}

pub struct GameSession {
    pub state: GameState,
    pub mode: GameMode,
    pub local_side: Side,
    pub local_input: PaddleInput,
    pub bot: Option<Bot>,
    pub remote_input: PaddleInput,
    pub host: Option<HostHandle>,
    pub join: Option<JoinHandle>,
}

pub struct App {
    pub screen: Screen,
    pub starfield_seed: u64,
    pub should_quit: bool,
    pub status_msg: Option<String>,
}

impl App {
    pub fn new() -> Self {
        Self {
            screen: Screen::Menu(MenuState::default()),
            starfield_seed: 0xDEAD_BEEF_CAFE_F00D,
            should_quit: false,
            status_msg: None,
        }
    }

    pub fn game_state(&self) -> &GameState {
        match &self.screen {
            Screen::Game(g) => &g.state,
            _ => &SENTINEL_STATE,
        }
    }

    pub fn local_side(&self) -> Side {
        match &self.screen {
            Screen::Game(g) => g.local_side,
            _ => Side::Right,
        }
    }
}

static SENTINEL_STATE: GameState = GameState {
    ball: ratpong_core::Vec2 { x: 0.0, y: 0.0 },
    ball_vel: ratpong_core::Vec2 { x: 0.0, y: 0.0 },
    paddle_l: 0.0,
    paddle_r: 0.0,
    score: (0, 0),
    tick: 0,
    serving: Side::Right,
    phase: Phase::Playing,
};

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}

pub async fn run_practice(terminal: &mut DefaultTerminal) -> color_eyre::Result<()> {
    let mut app = App::new();
    app.screen = Screen::Game(Box::new(GameSession {
        state: GameState::new(),
        mode: GameMode::Practice,
        local_side: Side::Right,
        local_input: PaddleInput::None,
        bot: Some(Bot::easy(Side::Left)),
        remote_input: PaddleInput::None,
        host: None,
        join: None,
    }));
    main_loop(terminal, &mut app).await
}

pub async fn run_menu(terminal: &mut DefaultTerminal) -> color_eyre::Result<()> {
    let mut app = App::new();
    main_loop(terminal, &mut app).await
}

#[allow(dead_code)]
pub async fn run_host(
    terminal: &mut DefaultTerminal,
    host: HostHandle,
    share_url: Option<String>,
    deep_link: String,
    raw_token: String,
) -> color_eyre::Result<()> {
    let mut app = App::new();
    app.screen = Screen::Lobby(LobbyState {
        headline: "you are hosting".into(),
        status: "waiting for a peer to connect…".into(),
        deep_link: Some(deep_link),
        share_url,
        raw_token: Some(raw_token),
        mode: LobbyMode::Hosting { host: Box::new(host) },
    });
    main_loop(terminal, &mut app).await
}

#[allow(dead_code)]
pub async fn run_join(terminal: &mut DefaultTerminal, join: JoinHandle) -> color_eyre::Result<()> {
    let mut app = App::new();
    app.screen = Screen::Lobby(LobbyState {
        headline: "joining a game".into(),
        status: "dialing host…".into(),
        deep_link: None,
        share_url: None,
        raw_token: None,
        mode: LobbyMode::Joining { join: Box::new(join) },
    });
    main_loop(terminal, &mut app).await
}

async fn main_loop(terminal: &mut DefaultTerminal, app: &mut App) -> color_eyre::Result<()> {
    let mut ticker = interval(Duration::from_millis(1000 / arena::TICK_HZ as u64));
    ticker.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let mut events = EventStream::new();

    terminal.draw(|f| render::draw(f, app))?;

    while !app.should_quit {
        tokio::select! {
            _ = ticker.tick() => {
                tick_app(app).await;
                terminal.draw(|f| render::draw(f, app))?;
            }
            maybe_ev = events.next() => {
                match maybe_ev {
                    Some(Ok(ev)) => {
                        handle_event(app, ev);
                        terminal.draw(|f| render::draw(f, app))?;
                    }
                    Some(Err(_)) | None => break,
                }
            }
        }
    }
    Ok(())
}

async fn tick_app(app: &mut App) {
    app.starfield_seed = app
        .starfield_seed
        .wrapping_mul(1664525)
        .wrapping_add(1013904223);

    let next = match &mut app.screen {
        Screen::Game(g) => tick_game(g).await,
        Screen::Lobby(l) => tick_lobby(l).await,
        _ => None,
    };
    if let Some(s) = next {
        app.screen = s;
    }
}

async fn tick_game(g: &mut GameSession) -> Option<Screen> {
    let (input_l, input_r) = match g.mode {
        GameMode::Practice => {
            let bot_input = g
                .bot
                .as_ref()
                .map(|b| b.decide(&g.state))
                .unwrap_or(PaddleInput::None);
            match g.local_side {
                Side::Right => (bot_input, g.local_input),
                Side::Left => (g.local_input, bot_input),
            }
        }
        GameMode::Host => {
            if let Some(h) = g.host.as_mut() {
                if let Some(remote) = h.poll_input() {
                    g.remote_input = remote;
                }
                if h.disconnected() && g.bot.is_none() {
                    g.bot = Some(Bot::new(g.local_side.other()));
                }
            }
            if let Some(b) = &g.bot {
                if g
                    .host
                    .as_ref()
                    .map(|h| h.disconnected())
                    .unwrap_or(false)
                {
                    g.remote_input = b.decide(&g.state);
                }
            }
            match g.local_side {
                Side::Left => (g.local_input, g.remote_input),
                Side::Right => (g.remote_input, g.local_input),
            }
        }
        GameMode::Join => (PaddleInput::None, PaddleInput::None),
    };

    if g.mode == GameMode::Join {
        if let Some(j) = g.join.as_mut() {
            if let Some(s) = j.latest_state() {
                g.state = s;
            }
            let _ = j.send_input(g.state.tick, g.local_input);
        }
    } else {
        g.state = tick(&g.state, input_l, input_r);
        if g.mode == GameMode::Host {
            if let Some(h) = g.host.as_ref() {
                let _ = h.send_state(&g.state);
            }
        }
    }

    // One-shot inputs: each keypress is consumed by exactly one tick.
    // Terminals don't deliver key-release events, so without this the paddle
    // would keep moving forever after a single press.
    g.local_input = PaddleInput::None;
    g.remote_input = PaddleInput::None;

    if let Phase::GameOver { winner } = g.state.phase {
        Some(Screen::GameOver { winner, mode: g.mode })
    } else {
        None
    }
}

async fn tick_lobby(l: &mut LobbyState) -> Option<Screen> {
    match &mut l.mode {
        LobbyMode::Hosting { host } => {
            if host.poll_connected().await {
                let session = GameSession {
                    state: GameState::new(),
                    mode: GameMode::Host,
                    local_side: Side::Left,
                    local_input: PaddleInput::None,
                    bot: None,
                    remote_input: PaddleInput::None,
                    host: Some(*std::mem::replace(host, Box::new(HostHandle::placeholder()))),
                    join: None,
                };
                Some(Screen::Game(Box::new(session)))
            } else {
                if let Some(err) = host.last_error() {
                    l.status = format!("error: {err}");
                }
                None
            }
        }
        LobbyMode::Joining { join } => {
            if join.poll_connected().await {
                let session = GameSession {
                    state: GameState::new(),
                    mode: GameMode::Join,
                    local_side: Side::Right,
                    local_input: PaddleInput::None,
                    bot: None,
                    remote_input: PaddleInput::None,
                    host: None,
                    join: Some(*std::mem::replace(join, Box::new(JoinHandle::placeholder()))),
                };
                Some(Screen::Game(Box::new(session)))
            } else {
                if let Some(err) = join.last_error() {
                    l.status = format!("error: {err}");
                }
                None
            }
        }
    }
}

fn handle_event(app: &mut App, ev: Event) {
    let Event::Key(key) = ev else { return };
    // Step on Press AND Repeat — terminals using the kitty keyboard protocol
    // emit Repeat for auto-repeat, while most others send Press repeatedly.
    if !matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat) {
        return;
    }
    if matches!(
        (key.code, key.modifiers),
        (KeyCode::Char('c'), KeyModifiers::CONTROL)
    ) {
        app.should_quit = true;
        return;
    }

    let mut menu_action = None;
    match &mut app.screen {
        Screen::Menu(menu) => {
            menu_action = menu_keypress(menu, key);
        }
        Screen::Lobby(_) => {
            if matches!(key.code, KeyCode::Esc | KeyCode::Char('q')) {
                app.screen = Screen::Menu(MenuState::default());
            }
        }
        Screen::Game(g) => handle_game_key(g, key),
        Screen::GameOver { .. } => match key.code {
            KeyCode::Enter | KeyCode::Char(' ') => {
                app.screen = Screen::Menu(MenuState::default());
            }
            KeyCode::Char('q') => app.should_quit = true,
            _ => {}
        },
    }

    if let Some(action) = menu_action {
        apply_menu_action(app, action);
    }
}

enum MenuAction {
    Practice,
    HostHint,
    JoinHint,
    Quit,
}

fn menu_keypress(menu: &mut MenuState, key: KeyEvent) -> Option<MenuAction> {
    match key.code {
        KeyCode::Up | KeyCode::Char('k') => {
            menu.selected = menu.selected.saturating_sub(1);
            None
        }
        KeyCode::Down | KeyCode::Char('j') => {
            menu.selected = (menu.selected + 1).min(3);
            None
        }
        KeyCode::Char('q') | KeyCode::Esc => Some(MenuAction::Quit),
        KeyCode::Enter | KeyCode::Char(' ') => match menu.selected {
            0 => Some(MenuAction::Practice),
            1 => Some(MenuAction::HostHint),
            2 => Some(MenuAction::JoinHint),
            3 => Some(MenuAction::Quit),
            _ => None,
        },
        _ => None,
    }
}

fn apply_menu_action(app: &mut App, action: MenuAction) {
    match action {
        MenuAction::Practice => {
            app.status_msg = None;
            app.screen = Screen::Game(Box::new(GameSession {
                state: GameState::new(),
                mode: GameMode::Practice,
                local_side: Side::Right,
                local_input: PaddleInput::None,
                bot: Some(Bot::easy(Side::Left)),
                remote_input: PaddleInput::None,
                host: None,
                join: None,
            }));
        }
        MenuAction::HostHint => {
            app.status_msg =
                Some("run `ratpong host` from a shell to host a peer-to-peer game".to_string());
        }
        MenuAction::JoinHint => {
            app.status_msg =
                Some("run `ratpong join <ratpong://…>` to join a game".to_string());
        }
        MenuAction::Quit => app.should_quit = true,
    }
}

fn handle_game_key(session: &mut GameSession, key: KeyEvent) {
    match key.code {
        KeyCode::Up | KeyCode::Char('k') | KeyCode::Char('w') | KeyCode::Char('W') => {
            session.local_input = PaddleInput::Up;
        }
        KeyCode::Down | KeyCode::Char('j') | KeyCode::Char('s') | KeyCode::Char('S') => {
            session.local_input = PaddleInput::Down;
        }
        KeyCode::Char(' ') => {
            session.local_input = PaddleInput::None;
        }
        KeyCode::Char('q') | KeyCode::Esc => {
            session.state.phase = Phase::GameOver {
                winner: session.local_side.other(),
            };
        }
        _ => {}
    }
}
