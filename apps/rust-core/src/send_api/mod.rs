//! Authenticated local HTTP API for Send to Laser.
//!
//! The desktop remains the only FluidNC client. This module exposes a small JSON API over the
//! home LAN, backed by the same prepared job and safe machine helpers the desktop uses. The
//! same server also serves the embedded phone page, on the same origin, for the Phase 3 remote.

mod auth;
pub(crate) mod pairing;
mod protocol;
mod remote;
mod router;
mod server;

pub(crate) use server::{start, ApiServer};
