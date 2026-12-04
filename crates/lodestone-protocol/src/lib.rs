//! The contract between the Lodestone panel and its node agents.
//!
//! A node agent runs on every machine that hosts services and performs the
//! container and file work there with `lodestone-runtime`. The panel talks to
//! it over HTTP(S) and WebSocket using the routes in [`routes`], the JSON
//! bodies in [`types`], the stream framing in [`frames`] and the request
//! signature in [`auth`]. `CONTRACT.md` in this crate is the normative
//! description; this crate is its executable form.
//!
//! The crate contains no HTTP server or client, so both sides can pick their
//! own stack.

pub mod auth;
pub mod frames;
pub mod routes;
pub mod types;

#[cfg(any(feature = "runtime", test))]
mod convert;

pub use types::*;

/// Version of this contract. Sent by the agent in [`types::HealthResponse`];
/// the panel refuses agents with a different major version.
pub const PROTOCOL_VERSION: u32 = 1;
