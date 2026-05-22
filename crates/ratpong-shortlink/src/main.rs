//! ratpong-shortlink: tiny HTTP service that maps short codes <-> iroh endpoint tickets.
//!
//! POST /tickets       { "ticket": "<long>" }  -> 200 { "code": "<short>" }
//! GET  /tickets/{code}                         -> 200 { "ticket": "<long>" }
//! GET  /t/{code}                               -> 302 ratpong://join/<long>
//! GET  /healthz                                -> 200 ok

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::{Path, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use clap::Parser;
use color_eyre::eyre::Result;
use dashmap::DashMap;
use rand::distributions::{Alphanumeric, DistString};
use serde::{Deserialize, Serialize};
use tokio::net::TcpListener;

#[derive(Parser)]
#[command(name = "ratpong-shortlink", version, about = "Short URL service for ratpong join tickets")]
struct Cli {
    /// Bind address.
    #[arg(long, default_value = "0.0.0.0", env = "RATPONG_SHORTLINK_BIND")]
    bind: String,
    /// Bind port.
    #[arg(long, default_value_t = 8080, env = "RATPONG_SHORTLINK_PORT")]
    port: u16,
    /// Ticket TTL in seconds.
    #[arg(long, default_value_t = 1800, env = "RATPONG_SHORTLINK_TTL")]
    ttl_secs: u64,
    /// Length of generated short codes.
    #[arg(long, default_value_t = 7)]
    code_len: usize,
}

#[derive(Clone)]
struct AppState {
    tickets: Arc<DashMap<String, Entry>>,
    ttl: Duration,
    code_len: usize,
}

struct Entry {
    ticket: String,
    expires: Instant,
}

#[derive(Deserialize)]
struct PostTicket {
    ticket: String,
}

#[derive(Serialize)]
struct CodeResp {
    code: String,
    expires_in_secs: u64,
}

#[derive(Serialize)]
struct TicketResp {
    ticket: String,
}

#[tokio::main]
async fn main() -> Result<()> {
    color_eyre::install()?;
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("ratpong_shortlink=info")),
        )
        .init();

    let cli = Cli::parse();
    let state = AppState {
        tickets: Arc::new(DashMap::new()),
        ttl: Duration::from_secs(cli.ttl_secs),
        code_len: cli.code_len,
    };

    {
        let tickets = state.tickets.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_secs(60));
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tick.tick().await;
                let now = Instant::now();
                tickets.retain(|_, v| v.expires > now);
            }
        });
    }

    let app = Router::new()
        .route("/healthz", get(healthz))
        .route("/tickets", post(create_ticket))
        .route("/tickets/{code}", get(get_ticket))
        .route("/t/{code}", get(redirect_ticket))
        .with_state(state);

    let addr: SocketAddr = format!("{}:{}", cli.bind, cli.port).parse()?;
    tracing::info!(%addr, "ratpong-shortlink listening");
    let listener = TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}

async fn healthz() -> &'static str {
    "ok"
}

async fn create_ticket(
    State(state): State<AppState>,
    Json(body): Json<PostTicket>,
) -> Result<Json<CodeResp>, AppError> {
    if body.ticket.is_empty() {
        return Err(AppError::bad("ticket may not be empty"));
    }
    if body.ticket.len() > 4096 {
        return Err(AppError::bad("ticket too large"));
    }
    let code = unique_code(&state);
    let entry = Entry {
        ticket: body.ticket,
        expires: Instant::now() + state.ttl,
    };
    state.tickets.insert(code.clone(), entry);
    Ok(Json(CodeResp {
        code,
        expires_in_secs: state.ttl.as_secs(),
    }))
}

async fn get_ticket(
    State(state): State<AppState>,
    Path(code): Path<String>,
) -> Result<Json<TicketResp>, AppError> {
    let entry = state.tickets.get(&code).ok_or_else(AppError::not_found)?;
    if entry.expires <= Instant::now() {
        drop(entry);
        state.tickets.remove(&code);
        return Err(AppError::not_found());
    }
    Ok(Json(TicketResp {
        ticket: entry.ticket.clone(),
    }))
}

async fn redirect_ticket(
    State(state): State<AppState>,
    Path(code): Path<String>,
) -> Result<Response, AppError> {
    let entry = state.tickets.get(&code).ok_or_else(AppError::not_found)?;
    if entry.expires <= Instant::now() {
        drop(entry);
        state.tickets.remove(&code);
        return Err(AppError::not_found());
    }
    let location = format!("ratpong://join/{}", entry.ticket);
    Ok((
        StatusCode::FOUND,
        [(header::LOCATION, location)],
        "redirecting to ratpong://",
    )
        .into_response())
}

fn unique_code(state: &AppState) -> String {
    let mut rng = rand::thread_rng();
    loop {
        let candidate = Alphanumeric.sample_string(&mut rng, state.code_len);
        if !state.tickets.contains_key(&candidate) {
            return candidate;
        }
    }
}

#[derive(Debug)]
struct AppError {
    status: StatusCode,
    msg: &'static str,
}

impl AppError {
    fn bad(msg: &'static str) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            msg,
        }
    }
    fn not_found() -> Self {
        Self {
            status: StatusCode::NOT_FOUND,
            msg: "not found",
        }
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        (self.status, Json(serde_json::json!({ "error": self.msg }))).into_response()
    }
}
