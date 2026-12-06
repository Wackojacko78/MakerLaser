//! Authenticated local HTTP API for Send to Laser.
//!
//! The desktop remains the only FluidNC client. This module exposes a small JSON API over the
//! home LAN, backed by the same prepared job and safe machine helpers the desktop uses.

mod auth;
mod protocol;
mod router;
mod server;

pub(crate) use server::{start, ApiServer};
