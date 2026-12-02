//! Credentials and scoped trust for Orange Streaming.
#[cfg(windows)]
mod dpapi;
#[cfg(windows)]
pub use dpapi::transform;
pub mod rtmps;
