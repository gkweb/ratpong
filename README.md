# ratpong

Peer-to-peer Pong, in a terminal, with rats. In space.

Built in Rust with [ratatui](https://ratatui.rs) for the TUI and [iroh](https://iroh.computer) for direct QUIC connections between players (with relay fallback when both peers are behind NAT).

```
  ____       _   ____
 |  _ \ __ _| |_|  _ \ ___  _ __   __ _
 | |_) / _` | __| |_) / _ \| '_ \ / _` |
 |  _ < (_| | |_|  __/ (_) | | | | (_| |
 |_| \_\__,_|\__|_|   \___/|_| |_|\__, |
```

## What it does

- **Practice mode** — solo Pong against a bot (no network).
- **Host a game** — bind a local iroh endpoint and print a `ratpong://join/<token>` link.
- **Join a game** — paste a link (or open it from your browser via the registered URL handler) to dial the host directly.
- Throughout: rat-ship paddles, a cheese-asteroid ball, twinkling starfield.

Netcode is host-authoritative — the inviter simulates the game and broadcasts state at 60 Hz; the joiner streams inputs back. If the joiner drops, an AI takes over so the host can keep playing.

## Install

```sh
cargo install --path crates/ratpong-tui
```

(A prebuilt binary is on the roadmap; for now, `cargo install` is the path.)

## Quick start

```sh
# offline practice
ratpong practice

# host a game — shares a long deep link
ratpong host

# join — paste the link your friend sent you
ratpong join ratpong://join/<token>
```

For a friendlier URL you can run the optional shortlink server:

```sh
cargo run -p ratpong-shortlink -- --port 8080
# then in another terminal:
RATPONG_SHORTLINK_URL=https://your-host:8080 ratpong host
# now the printed share URL is https://your-host:8080/t/<short>
```

The shortlink server holds tickets for 30 minutes by default (`--ttl-secs`). Nothing is persisted to disk.

## Make `ratpong://` links clickable

```sh
ratpong install-handler
```

- **Linux** writes `~/.local/share/applications/ratpong.desktop` and runs `update-desktop-database`. Works with any compliant browser/launcher.
- **macOS** writes a `.app` bundle to `~/Applications/ratpong.app`. The bundle's launcher script captures the URL via Apple Events (the only way to get URL-scheme arguments on macOS) and runs `ratpong join <url>` in Terminal. You may need to log out + back in once for LaunchServices to pick it up.
- **Windows** prints a `reg add` snippet; automated install is not yet implemented.

## Controls

| key | action |
|---|---|
| `↑` / `k` / `w` | paddle up |
| `↓` / `j` / `s` | paddle down |
| `space` | stop |
| `q` / `Esc` | quit current screen |
| `Ctrl-C` | exit immediately |

## Repository layout

```
crates/
  ratpong-core/        pure game state, deterministic tick, wire protocol
  ratpong-tui/         ratatui client + iroh networking (binary: `ratpong`)
  ratpong-shortlink/   optional axum HTTP service for friendlier URLs
```

See [CLAUDE.md](CLAUDE.md) for development notes and the architectural contract between the host and joiner.

## Status

v0.1 — playable. Single host/joiner only, no spectators or persistence.

## License

MIT or Apache-2.0, at your option.
