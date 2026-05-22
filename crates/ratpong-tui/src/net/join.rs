//! Join (client) iroh endpoint.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use anyhow::{Context, Result};
use iroh::endpoint::presets;
use iroh::{Endpoint, EndpointId};
use ratpong_core::{ClientMsg, GameState, PaddleInput, ServerMsg, Side};
use tokio::sync::mpsc;

use super::host::ALPN;
use super::wire;

pub struct JoinHandle {
    endpoint: Option<Endpoint>,
    connected: Arc<AtomicBool>,
    disconnected: Arc<AtomicBool>,
    state_rx: mpsc::Receiver<GameState>,
    input_tx: mpsc::Sender<(u64, PaddleInput)>,
    last_state: Option<GameState>,
    last_error: Arc<parking_lot::Mutex<Option<String>>>,
    #[allow(dead_code)]
    assigned_side: Arc<parking_lot::Mutex<Option<Side>>>,
}

impl JoinHandle {
    pub async fn dial(target: EndpointId, our_name: String) -> Result<Self> {
        let endpoint = Endpoint::bind(presets::N0)
            .await
            .map_err(|e| anyhow::anyhow!("iroh bind: {e:?}"))?;
        endpoint.online().await;

        let (state_tx, state_rx) = mpsc::channel::<GameState>(32);
        let (input_tx, input_rx) = mpsc::channel::<(u64, PaddleInput)>(32);
        let connected = Arc::new(AtomicBool::new(false));
        let disconnected = Arc::new(AtomicBool::new(false));
        let last_error = Arc::new(parking_lot::Mutex::new(None::<String>));
        let assigned_side = Arc::new(parking_lot::Mutex::new(None::<Side>));

        {
            let connected = connected.clone();
            let disconnected = disconnected.clone();
            let last_error = last_error.clone();
            let assigned_side = assigned_side.clone();
            let endpoint = endpoint.clone();
            tokio::spawn(async move {
                if let Err(e) = join_loop(
                    endpoint,
                    target,
                    our_name,
                    state_tx,
                    input_rx,
                    connected.clone(),
                    disconnected.clone(),
                    assigned_side,
                )
                .await
                {
                    *last_error.lock() = Some(format!("{e:#}"));
                    tracing::warn!(error = ?e, "join loop ended");
                }
                disconnected.store(true, Ordering::Release);
            });
        }

        Ok(Self {
            endpoint: Some(endpoint),
            connected,
            disconnected,
            state_rx,
            input_tx,
            last_state: None,
            last_error,
            assigned_side,
        })
    }

    pub fn placeholder() -> Self {
        let (state_tx, state_rx) = mpsc::channel(1);
        drop(state_tx);
        let (input_tx, _) = mpsc::channel(1);
        Self {
            endpoint: None,
            connected: Arc::new(AtomicBool::new(false)),
            disconnected: Arc::new(AtomicBool::new(true)),
            state_rx,
            input_tx,
            last_state: None,
            last_error: Arc::new(parking_lot::Mutex::new(None)),
            assigned_side: Arc::new(parking_lot::Mutex::new(None)),
        }
    }

    pub fn latest_state(&mut self) -> Option<GameState> {
        while let Ok(state) = self.state_rx.try_recv() {
            self.last_state = Some(state);
        }
        self.last_state
    }

    pub fn send_input(&mut self, tick: u64, input: PaddleInput) -> Result<(), ()> {
        self.input_tx.try_send((tick, input)).map_err(|_| ())
    }

    pub fn last_error(&self) -> Option<String> {
        self.last_error.lock().clone()
    }

    pub async fn poll_connected(&mut self) -> bool {
        self.connected.load(Ordering::Acquire)
    }

    #[allow(dead_code)]
    pub fn disconnected(&self) -> bool {
        self.disconnected.load(Ordering::Acquire)
    }
}

impl Drop for JoinHandle {
    fn drop(&mut self) {
        if let Some(ep) = self.endpoint.take() {
            tokio::spawn(async move {
                ep.close().await;
            });
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn join_loop(
    endpoint: Endpoint,
    target: EndpointId,
    our_name: String,
    state_tx: mpsc::Sender<GameState>,
    mut input_rx: mpsc::Receiver<(u64, PaddleInput)>,
    connected: Arc<AtomicBool>,
    disconnected: Arc<AtomicBool>,
    assigned_side: Arc<parking_lot::Mutex<Option<Side>>>,
) -> Result<()> {
    let conn = endpoint
        .connect(target, ALPN)
        .await
        .map_err(|e| anyhow::anyhow!("connect: {e:?}"))?;
    let (mut send, mut recv) = conn
        .open_bi()
        .await
        .map_err(|e| anyhow::anyhow!("open bi: {e:?}"))?;

    wire::write_frame(&mut send, &ClientMsg::Hello { name: our_name }).await?;
    let welcome: ServerMsg = wire::read_frame(&mut recv)
        .await
        .context("expected Welcome")?;
    match welcome {
        ServerMsg::Welcome { you, host_name } => {
            *assigned_side.lock() = Some(you);
            tracing::info!(side = ?you, %host_name, "joined");
            connected.store(true, Ordering::Release);
        }
        other => anyhow::bail!("expected Welcome, got {other:?}"),
    }

    let writer = tokio::spawn(async move {
        while let Some((tick, input)) = input_rx.recv().await {
            if let Err(e) = wire::write_frame(&mut send, &ClientMsg::Input { tick, input }).await {
                tracing::warn!(error = ?e, "join: write failed");
                break;
            }
        }
    });

    let reader = tokio::spawn(async move {
        loop {
            match wire::read_frame::<ServerMsg>(&mut recv).await {
                Ok(ServerMsg::State(s)) => {
                    if state_tx.send(s).await.is_err() {
                        break;
                    }
                }
                Ok(ServerMsg::Welcome { .. }) => continue,
                Ok(ServerMsg::GameOver { .. }) => break,
                Err(e) => {
                    tracing::warn!(error = ?e, "join: read ended");
                    break;
                }
            }
        }
    });

    let _ = tokio::join!(writer, reader);
    disconnected.store(true, Ordering::Release);
    Ok(())
}
