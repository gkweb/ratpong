//! P2P networking via iroh. Two roles: host (authoritative) and join (client).
//!
//! Wire frames on a single bi-stream:
//!   - host → joiner: postcard-encoded `ServerMsg`, length-prefixed (u32 LE)
//!   - joiner → host: postcard-encoded `ClientMsg`, length-prefixed (u32 LE)

pub mod host;
pub mod join;
pub mod shortlink;
pub mod wire;

pub use host::HostHandle;
pub use join::JoinHandle;
