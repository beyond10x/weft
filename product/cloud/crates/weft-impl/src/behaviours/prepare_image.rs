//! `weft.node.PrepareImage` (`ess/5-runtime/node.yaml`), sent by the node agent before its
//! `images` port prepares the artifact of an instance of package kind `Image`
//! (`story:node-image-records`), in the selection precedence of its contract (ess/37, the one
//! rule):
//!
//! 1. `not-own-node`, decided externally before any row: "the client certificate of the
//!    connection names another node than node_id". The node agent's identity is its mutual-TLS
//!    certificate, a later story (decision A5); until then a request carries no certificate to
//!    compare, so this outcome is never taken here (as at `weft.nodes.InstanceObserved`);
//! 2. `already-present`: a `weft.node.NodeImage` of the node and the digest that reads `Present`;
//!    nothing changes;
//! 3. `prepared` otherwise: a new `NodeImage` of the node and the digest in `Preparing`, no reason,
//!    and `ImagePreparing`.

use crate::behaviour::NodeImageStorage;
use weft_types::node::obligations::PrepareImageBehavior;
use weft_types::node::{
    ImageAlreadyPresent, ImagePreparing, NodeImageData, NodeImageSnapshot, NodeImageState,
    PrepareImage, PrepareImageOutcome,
};
use weft_types::obligation::UnmetObligation;
use weft_types::primitives::Uuid;
use weft_types::shared::NodeImageId;

use crate::context::mint;
use crate::Ports;

impl PrepareImageBehavior for Ports {
    fn prepare_image(
        &mut self,
        input: PrepareImage,
    ) -> Result<PrepareImageOutcome, UnmetObligation> {
        if NodeImageStorage::list(self).iter().any(|image| {
            image.data.node_id == input.node_id
                && image.data.artifact_digest == input.artifact_digest
                && image.state == NodeImageState::Present
        }) {
            return Ok(PrepareImageOutcome::AlreadyPresent {
                error: ImageAlreadyPresent,
            });
        }
        let node_image_id = NodeImageId(Uuid(mint()));
        NodeImageStorage::put(
            self,
            NodeImageSnapshot {
                state: NodeImageState::Preparing,
                data: NodeImageData {
                    node_image_id: node_image_id.clone(),
                    node_id: input.node_id.clone(),
                    artifact_digest: input.artifact_digest.clone(),
                    reason: None,
                },
            },
        );
        Ok(PrepareImageOutcome::Prepared {
            image_preparing: ImagePreparing {
                node_image_id,
                node_id: input.node_id,
                artifact_digest: input.artifact_digest,
            },
        })
    }
}
