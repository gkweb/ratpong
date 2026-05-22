# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## What this repo is

ratpong is a peer-to-peer Pong game played in the terminal, themed "rats in space". Built in Rust as a Cargo workspace.

## Workspace layout

```
crates/
  ratpong-core/        lib   pure game state, deterministic tick, wire protocol
  ratpong-tui/         bin   ratatui client + iroh networking; produces `ratpong`
  ratpong-shortlink/   bin   axum HTTP service mapping short codes <-> iroh tickets
```

Crates depend in one direction only: `ratpong-tui` and `ratpong-shortlink` both target `ratpong-core` for types (no cycle). The shortlink server is optional at runtime — the TUI works fully without it, just with longer share URLs.

## Architecture you must know before changing things

- **Netcode is host-authoritative.** The host runs `ratpong_core::tick` 60 times a second and broadcasts `ServerMsg::State` to the joiner. The joiner sends only `ClientMsg::Input` and renders whatever state the host hands it. Do not move the simulation off the host without rewriting the protocol — the joiner does not call `tick` at all (see `tick_game` in `crates/ratpong-tui/src/app.rs`).
- **Wire format:** length-prefixed (u32 LE) postcard-encoded `ClientMsg` / `ServerMsg`. See `crates/ratpong-tui/src/net/wire.rs`. ALPN is `b"ratpong/1"`; bump the suffix and a new constant if the protocol changes shape — old peers should fail to connect rather than misinterpret frames.
- **Transport:** iroh 1.0-rc with the N0 preset. Default discovery means a peer can be reached given only its `EndpointId` (52-char base32). That's what the URL token actually carries. The shortlink service is purely an aesthetic shortener over that string.
- **URL format:** `ratpong://join/<token>` where `<token>` is either the raw `EndpointId` (works offline) or a shortlink code (resolved via HTTP). The TUI's `Cmd::Join` decides which based on length (<40 chars → shortlink, >= 40 → raw).
- **Game loop pattern:** `tokio::select!` between a 60Hz tick and a `crossterm::EventStream`. The renderer is called on both branches so input feels responsive. See `main_loop` in `app.rs`.

## Common commands

```
cargo run -p ratpong-tui -- practice            # offline vs AI, no network
cargo run -p ratpong-tui -- host                # bind iroh, print share URL
cargo run -p ratpong-tui -- join ratpong://join/<token>
cargo run -p ratpong-shortlink -- --port 8080   # optional URL shortener

cargo test  -p ratpong-core                     # physics + protocol tests
cargo build --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

Tests live mostly in `ratpong-core` since it's pure logic; the TUI's verification is interactive (run it). Logs go to `~/Library/Caches/ratpong/ratpong.log` (macOS) / `~/.cache/ratpong/` (Linux) — control verbosity with `RUST_LOG=ratpong=debug,iroh=info`.

## Verifying network changes

Two terminals on the same machine:
```
cargo run -p ratpong-tui -- host
# copy the printed token, then in another shell:
cargo run -p ratpong-tui -- join <token>
```
Both should render the same scores within ~1 tick of each other. If you change `wire.rs` framing or the postcard messages, both peers must be on the same `ALPN` version or the connect will reject.

## Theming

All visual styling lives in `crates/ratpong-tui/src/theme.rs` and `render.rs`. Game logic in `ratpong-core` is intentionally theme-agnostic so changing the look (different ship glyphs, different palette, different background) only touches the TUI crate.
