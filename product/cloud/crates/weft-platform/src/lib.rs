//! weft-platform: the ports through which weft reaches the place it runs, and their adapters
//! (cloudspec's [`docs/platform-ports.md`](https://github.com/beyond10x/cloudspec/blob/2ed72c2866bbd165da2de75250b2bfcb340a96ae/docs/platform-ports.md)). [`node`] holds the node-layer ports, [`local`] the adapters of
//! the placement `local`, the only code that names substrate's SDK. [`providers`] holds the provider
//! registry and its adapters (Runpod), the outside services that contribute machines and offerings.

use std::fmt;

mod chunked;
pub mod cloud;
pub mod local;
pub mod node;
pub mod ports;
pub mod providers;

/// The refusals every port shares (cloudspec's [`docs/platform-ports.md`](https://github.com/beyond10x/cloudspec/blob/2ed72c2866bbd165da2de75250b2bfcb340a96ae/docs/platform-ports.md) § 3.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// The place did not answer; transient, the step tries again on its next tick.
    Unavailable { detail: String },
    /// This placement's adapter does not serve the operation.
    NotServed { operation: String },
    /// The input breaks a bound the place states.
    Invalid { field: String, reason: String },
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable { detail } => write!(f, "unavailable: {detail}"),
            Self::NotServed { operation } => write!(f, "{operation} is not served here"),
            Self::Invalid { field, reason } => write!(f, "invalid {field}: {reason}"),
        }
    }
}

impl std::error::Error for Refusal {}
