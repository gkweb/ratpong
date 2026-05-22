//! Host (authoritative) iroh endpoint.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use anyhow::{Context, Result};
use iroh::endpoint::presets;
use iroh::{Endpoint, EndpointId};
use ratpong_core::{ClientMsg, GameState, PaddleInput, ServerMsg, Side};
use tokio::sync::mpsc;

use super::wire;

pub const ALPN: &[u8] = b"ratpong/1";

/// Spawned host: owns the iroh endpoint, owns the bg accept+IO task.
pub struct HostHandle {
    endpoint: Option<Endpoint>,
    endpoint_id: EndpointId,
    /// Set by the bg task once a peer has connected.
    connected: Arc<AtomicBool>,
    /// Set by the bg task on stream close.
    disconnected: Arc<AtomicBool>,
    /// State frames flowing host → joiner.
    state_tx: mpsc::Sender<GameState>,
    /// Input frames flowing joiner → host.
    input_rx: mpsc::Receiver<PaddleInput>,
    last_error: Arc<parking_lot::Mutex<Option<String>>>,
}

impl HostHandle {
    /// Bind a new iroh endpoint and start awaiting one peer.
    pub async fn bind(host_name: String) -> Result<Self> {
        let endpoint = Endpoint::builder(presets::N0)
            .alpns(vec![ALPN.to_vec()])
            .bind()
            .await
            .map_err(|e| anyhow::anyhow!("iroh bind: {e:?}"))?;
        endpoint.online().await;
        let endpoint_id = endpoint.id();

        let (state_tx, state_rx) = mpsc::channel::<GameState>(32);
        let (input_tx, input_rx) = mpsc::channel::<PaddleInput>(32);

        let connected = Arc::new(AtomicBool::new(false));
        let disconnected = Arc::new(AtomicBool::new(false));
        let last_error = Arc::new(parking_lot::Mutex::new(None::<String>));

        {
            let connected = connected.clone();
            let disconnected = disconnected.clone();
            let last_error = last_error.clone();
            let endpoint = endpoint.clone();
            tokio::spawn(async move {
                if let Err(e) = host_loop(
                    endpoint,
                    host_name,
                    state_rx,
                    input_tx,
                    connected.clone(),
                    disconnected.clone(),
                )
                .await
                {
                    *last_error.lock() = Some(format!("{e:#}"));
                    tracing::warn!(error = ?e, "host loop ended");
                }
                disconnected.store(true, Ordering::Release);
            });
        }

        Ok(Self {
            endpoint: Some(endpoint),
            endpoint_id,
            connected,
            disconnected,
            state_tx,
            input_rx,
            last_error,
        })
    }

    /// Placeholder used while the lobby state-swap is in flight.
    pub fn placeholder() -> Self {
        let (state_tx, _) = mpsc::channel(1);
        let (_, input_rx) = mpsc::channel(1);
        let zeros = [0u8; 32];
        let endpoint_id =
            EndpointId::from_bytes(&zeros).expect("zero key is a valid 32-byte public key");
        Self {
            endpoint: None,
            endpoint_id,
            connected: Arc::new(AtomicBool::new(false)),
            disconnected: Arc::new(AtomicBool::new(true)),
            state_tx,
            input_rx,
            last_error: Arc::new(parking_lot::Mutex::new(None)),
        }
    }

    #[allow(dead_code)]
    pub fn endpoint_id(&self) -> EndpointId {
        self.endpoint_id
    }

    pub fn endpoint_id_string(&self) -> String {
        self.endpoint_id.to_string()
    }

    pub fn poll_input(&mut self) -> Option<PaddleInput> {
        self.input_rx.try_recv().ok()
    }

    pub fn disconnected(&self) -> bool {
        self.disconnected.load(Ordering::Acquire)
    }

    pub fn send_state(&self, state: &GameState) -> Result<(), ()> {
        self.state_tx.try_send(*state).map_err(|_| ())
    }

    pub fn last_error(&self) -> Option<String> {
        self.last_error.lock().clone()
    }

    pub async fn poll_connected(&mut self) -> bool {
        self.connected.load(Ordering::Acquire)
    }

    #[allow(dead_code)]
    /// What side the joiner is assigned. The host always plays as `Left`.
    pub fn host_side(&self) -> Side {
        Side::Left
    }
}

impl Drop for HostHandle {
    fn drop(&mut self) {
        if let Some(ep) = self.endpoint.take() {
            tokio::spawn(async move {
                ep.close().await;
            });
        }
    }
}

async fn host_loop(
    endpoint: Endpoint,
    host_name: String,
    mut state_rx: mpsc::Receiver<GameState>,
    input_tx: mpsc::Sender<PaddleInput>,
    connected: Arc<AtomicBool>,
    disconnected: Arc<AtomicBool>,
) -> Result<()> {
    let incoming = endpoint.accept().await.context("accept: endpoint closed")?;
    let conn = incoming
        .await
        .map_err(|e| anyhow::anyhow!("accept connection: {e:?}"))?;
    connected.store(true, Ordering::Release);
    tracing::info!("host: peer connected");

    let (mut send, mut recv) = conn
        .accept_bi()
        .await
        .map_err(|e| anyhow::anyhow!("accept bi: {e:?}"))?;

    // Read the joiner's Hello and reply with Welcome.
    let hello: ClientMsg = wire::read_frame(&mut recv).await?;
    tracing::info!(?hello, "host: received hello");
    wire::write_frame(
        &mut send,
        &ServerMsg::Welcome {
            you: Side::Right,
            host_name: host_name.clone(),
        },
    )
    .await?;

    // Split into two halves: write states from state_rx; read inputs into input_tx.
    let writer = tokio::spawn(async move {
        while let Some(state) = state_rx.recv().await {
            if let Err(e) = wire::write_frame(&mut send, &ServerMsg::State(state)).await {
                tracing::warn!(error = ?e, "host: write failed");
                break;
            }
        }
    });

    let reader = tokio::spawn(async move {
        loop {
            match wire::read_frame::<ClientMsg>(&mut recv).await {
                Ok(ClientMsg::Input { input, .. }) => {
                    if input_tx.send(input).await.is_err() {
                        break;
                    }
                }
                Ok(ClientMsg::Quit) | Ok(ClientMsg::Hello { .. }) => continue,
                Err(e) => {
                    tracing::warn!(error = ?e, "host: read ended");
                    break;
                }
            }
        }
    });

    let _ = tokio::join!(writer, reader);
    disconnected.store(true, Ordering::Release);
    Ok(())
}
