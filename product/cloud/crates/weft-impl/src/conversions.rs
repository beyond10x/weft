//! The conversions of `ess/components.yaml` (`conversions:`) the path needs, written by hand: the
//! generated code declares each as an obligation (`weft_types::obligation`) and leaves its
//! computation to the implementation.
//!
//! - `weft.shared.StampedAt -> Timestamp`: an instant weft-control stamped is an instant; the
//!   rows that keep it compare it with `now` like any other (`weft.nodes.Assign` stores its
//!   `assigned_at` in `weft.nodes.Assignment`). The newtype only marks the command input, so the
//!   instant passes as it is.
//! - `weft.shared.AccountId -> String` and `weft.shared.ClusterNodePoolId -> String`: the
//!   identity's text form, the UUID it wraps (the name of the scope an account opens, and of the
//!   infrastructure pool made for a cluster pool; [`crate::transformations`]).
//! - `weft.shared.ZoneName -> List<weft.shared.ZoneName>`, `String -> List<String>` and
//!   `String -> List<weft.infrastructure.Taint>` (binding `cluster-create-node-pool`, cloudspec
//!   00cddb2): the zone of a cluster pool as the one zone of its infrastructure pool, and the empty
//!   lists of instance families and taints of a fixed pool ([`crate::transformations`]).

use weft_types::infrastructure::Taint;
use weft_types::obligation::{
    StringToListStringConversion, StringToListWeftInfrastructureTaintConversion, UnmetObligation,
    WeftSharedAccountIdToStringConversion, WeftSharedClusterNodePoolIdToStringConversion,
    WeftSharedStampedAtToTimestampConversion, WeftSharedZoneNameToListWeftSharedZoneNameConversion,
};
use weft_types::primitives::Timestamp;
use weft_types::shared::{AccountId, ClusterNodePoolId, StampedAt, ZoneName};

/// The conversions weft implements.
#[derive(Debug, Clone, Copy, Default)]
pub struct Conversions;

impl WeftSharedStampedAtToTimestampConversion for Conversions {
    fn convert(&self, value: StampedAt) -> Result<Timestamp, UnmetObligation> {
        Ok(value.0)
    }
}

impl WeftSharedAccountIdToStringConversion for Conversions {
    fn convert(&self, value: AccountId) -> Result<String, UnmetObligation> {
        Ok(value.0 .0)
    }
}

impl WeftSharedClusterNodePoolIdToStringConversion for Conversions {
    fn convert(&self, value: ClusterNodePoolId) -> Result<String, UnmetObligation> {
        Ok(value.0 .0)
    }
}

impl WeftSharedZoneNameToListWeftSharedZoneNameConversion for Conversions {
    fn convert(&self, value: ZoneName) -> Result<Vec<ZoneName>, UnmetObligation> {
        Ok(vec![value])
    }
}

impl StringToListStringConversion for Conversions {
    fn convert(&self, _machine_type: String) -> Result<Vec<String>, UnmetObligation> {
        Ok(Vec::new())
    }
}

impl StringToListWeftInfrastructureTaintConversion for Conversions {
    fn convert(&self, _name: String) -> Result<Vec<Taint>, UnmetObligation> {
        Ok(Vec::new())
    }
}

/// `value` as the instant a row keeps: [`Conversions`] on `weft.shared.StampedAt -> Timestamp`.
pub fn stamped(value: StampedAt) -> Result<Timestamp, UnmetObligation> {
    WeftSharedStampedAtToTimestampConversion::convert(&Conversions, value)
}
