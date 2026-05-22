use std::str::FromStr;

use clap::{Parser, Subcommand};
use color_eyre::eyre::{eyre, Result};
use iroh::EndpointId;

mod ai;
mod app;
mod link;
mod net;
mod render;
mod theme;
mod url_handler;

#[derive(Parser)]
#[command(name = "ratpong", version, about = "Peer-to-peer Pong, in a terminal, with rats")]
struct Cli {
    #[command(subcommand)]
    cmd: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Interactive menu (default).
    Play,
    /// Offline practice vs AI — no network.
    Practice,
    /// Host a 1v1 game; prints a `ratpong://` link to share.
    Host {
        /// Display name shown to the joiner.
        #[arg(long, default_value = "host-rat")]
        name: String,
        /// Optional shortlink server to register the ticket with.
        #[arg(long, env = "RATPONG_SHORTLINK_URL")]
        shortlink_url: Option<String>,
    },
    /// Join a game using a `ratpong://join/<token>` link or raw token.
    Join {
        link: String,
        #[arg(long, default_value = "join-rat")]
        name: String,
        #[arg(long, env = "RATPONG_SHORTLINK_URL")]
        shortlink_url: Option<String>,
    },
    /// Register the `ratpong://` URL handler with the OS.
    InstallHandler,
}

fn main() -> Result<()> {
    color_eyre::install()?;
    setup_logging()?;

    let cli = Cli::parse();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;

    rt.block_on(async move {
        match cli.cmd.unwrap_or(Cmd::Play) {
            Cmd::Play => with_terminal(|t| Box::pin(app::run_menu(t))).await,
            Cmd::Practice => with_terminal(|t| Box::pin(app::run_practice(t))).await,
            Cmd::Host {
                name,
                shortlink_url,
            } => run_host(name, shortlink_url).await,
            Cmd::Join {
                link,
                name,
                shortlink_url,
            } => run_join(link, name, shortlink_url).await,
            Cmd::InstallHandler => url_handler::install().map_err(|e| eyre!(e)),
        }
    })
}

async fn run_host(name: String, shortlink_url: Option<String>) -> Result<()> {
    let host = net::HostHandle::bind(name).await.map_err(|e| eyre!(e))?;
    let raw_token = host.endpoint_id_string();
    let deep_link = link::JoinLink {
        token: raw_token.clone(),
    }
    .to_url();

    let share_url = if let Some(url) = shortlink_url {
        match net::shortlink::register(&url, &raw_token).await {
            Ok(code) => Some(format!(
                "{}/t/{}",
                url.trim_end_matches('/'),
                code
            )),
            Err(e) => {
                eprintln!("ratpong: shortlink registration failed ({e:#}); using raw deep link.");
                None
            }
        }
    } else {
        None
    };

    eprintln!();
    if let Some(u) = &share_url {
        eprintln!("  share:  {u}");
    }
    eprintln!("  deep:   {deep_link}");
    eprintln!("  raw:    {raw_token}");
    eprintln!();
    eprintln!("  send any of those to your peer; ratpong host stays open.");
    eprintln!();

    with_terminal(|t| {
        let dl = deep_link.clone();
        let rt = raw_token.clone();
        let su = share_url.clone();
        Box::pin(app::run_host(t, host, su, dl, rt))
    })
    .await
}

async fn run_join(link_str: String, name: String, shortlink_url: Option<String>) -> Result<()> {
    let parsed = link::JoinLink::parse(&link_str).map_err(|e| eyre!(e))?;
    let token = parsed.token;

    // Short tokens get resolved through the shortlink server. The raw
    // EndpointId base32 form is ~52 chars; anything noticeably shorter is a
    // shortlink code.
    let endpoint_id_str = match (&shortlink_url, token.len() < 40) {
        (Some(server), true) => net::shortlink::resolve(server, &token)
            .await
            .map_err(|e| eyre!(e))?,
        _ => token,
    };

    let endpoint_id = EndpointId::from_str(&endpoint_id_str)
        .map_err(|e| eyre!("invalid endpoint id: {e}"))?;

    let join = net::JoinHandle::dial(endpoint_id, name)
        .await
        .map_err(|e| eyre!(e))?;

    with_terminal(|t| Box::pin(app::run_join(t, join))).await
}

async fn with_terminal<F>(f: F) -> Result<()>
where
    F: for<'a> FnOnce(
        &'a mut ratatui::DefaultTerminal,
    )
        -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + 'a>>,
{
    let mut terminal = ratatui::init();
    let result = f(&mut terminal).await;
    ratatui::restore();
    result
}

fn setup_logging() -> Result<()> {
    use tracing_subscriber::EnvFilter;

    let log_dir = dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("ratpong");
    std::fs::create_dir_all(&log_dir).ok();
    let file_appender = tracing_appender::rolling::daily(&log_dir, "ratpong.log");
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("ratpong=info,iroh=warn"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(file_appender)
        .with_ansi(false)
        .try_init()
        .ok();
    Ok(())
}
