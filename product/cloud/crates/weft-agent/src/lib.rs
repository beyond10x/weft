//! weft-agent: the node agent of weft (`docs/implementation.md` A3, A5, A6). It reaches the node it
//! runs on only through the ports of `weft-platform`.

pub mod agent;
pub mod follow;
#[path = "follow/ports.rs"]
pub(crate) mod ports;
pub mod records;
pub mod report;
