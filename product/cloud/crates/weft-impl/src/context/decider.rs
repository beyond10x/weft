//! The decider of `external:` branches, a table in code. A branch the table does not list is not
//! taken: its command answers its default branch.
//!
//! | command                           | branch                 | taken when                                          |
//! |-----------------------------------|------------------------|-----------------------------------------------------|
//! | `weft.infrastructure.JoinNode`    | `token-invalid`        | the token is not the one weft issued for the node   |
//! | `weft.infrastructure.CreateCloud` | `placement-not-served` | the control host serves another placement than the cloud's (`--placement`, the setting `placement` of component `weft-control`) |

use sha2::{Digest, Sha256};
use weft_types::behaviour::ExternalCommand;
use weft_types::infrastructure::Placement;

use crate::storage::Store;

/// Whether the external branch `outcome` of `command` is taken, for a control host that serves
/// `placement` (`None`: ports no control host set, which decide nothing on it).
pub fn decide(
    store: &Store,
    placement: Option<Placement>,
    command: ExternalCommand<'_>,
    outcome: &str,
) -> bool {
    match (command, outcome) {
        (ExternalCommand::WeftInfrastructureJoinNode(input), "token-invalid") => {
            store.join_token_digest(&input.node_id).as_deref()
                != Some(join_token_digest(&input.join_token).as_str())
        }
        (ExternalCommand::WeftInfrastructureCreateCloud(input), "placement-not-served") => {
            placement.is_some_and(|served| served != input.placement)
        }
        _ => false,
    }
}

/// The SHA-256 of a join token, in lower-case hex: all the state file keeps of it.
pub fn join_token_digest(token: &str) -> String {
    Sha256::digest(token.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
