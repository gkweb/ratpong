//! Thin client for the `ratpong-shortlink` HTTP service.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

#[derive(Serialize)]
struct PostTicket<'a> {
    ticket: &'a str,
}

#[derive(Deserialize)]
struct CodeResp {
    code: String,
}

pub async fn register(server_url: &str, ticket: &str) -> Result<String> {
    let url = format!("{}/tickets", server_url.trim_end_matches('/'));
    let resp: CodeResp = reqwest::Client::new()
        .post(&url)
        .json(&PostTicket { ticket })
        .send()
        .await
        .with_context(|| format!("POST {url}"))?
        .error_for_status()?
        .json()
        .await?;
    Ok(resp.code)
}

pub async fn resolve(server_url: &str, code: &str) -> Result<String> {
    let url = format!("{}/tickets/{}", server_url.trim_end_matches('/'), code);
    #[derive(Deserialize)]
    struct TicketResp {
        ticket: String,
    }
    let resp: TicketResp = reqwest::Client::new()
        .get(&url)
        .send()
        .await
        .with_context(|| format!("GET {url}"))?
        .error_for_status()?
        .json()
        .await?;
    Ok(resp.ticket)
}
