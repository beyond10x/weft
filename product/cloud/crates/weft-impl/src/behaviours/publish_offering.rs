//! `weft.services.PublishOffering` (`ess/cloud/8-services/services.yaml`, cloudspec 9b2cd64,
//! `story:managed-catalog-ai`), in the selection precedence of its contract:
//!
//! 1. `name-taken`: an offering of any state holds the name;
//! 2. `published-<category>` otherwise: a `Published` offering of the input's name, kind, summary
//!    and engine, with the category its kind names (the attribute `category` of
//!    `weft.services.OfferingKind`), and `OfferingPublished` with the same category. The outcome is
//!    the one of that category: `published-ai` for `vector`, `model-endpoint` and `knowledge`,
//!    `published-development` for the six registry kinds of cloudspec 8d47f02. Their attributes
//!    `contract` and `format` are the kind's alone: neither the input, the offering nor the event
//!    carries them, so nothing here stores them.
//!
//! The contract is an obligation only for its row-set guard (`name-taken`); the map from kind to
//! category is cloudspec's and is [`category_of`] here, a match over every kind, so a kind a later
//! pin adds does not compile until it has its category.

use crate::behaviour::OfferingStorage;
use weft_types::obligation::UnmetObligation;
use weft_types::primitives::Uuid;
use weft_types::services::obligations::PublishOfferingBehavior;
use weft_types::services::{
    OfferingCategory, OfferingData, OfferingKind, OfferingNameTaken, OfferingPublished,
    OfferingSnapshot, OfferingState, PublishOffering, PublishOfferingOutcome,
};
use weft_types::shared::OfferingId;

use crate::context::mint;
use crate::Ports;

impl PublishOfferingBehavior for Ports {
    fn publish_offering(
        &mut self,
        input: PublishOffering,
    ) -> Result<PublishOfferingOutcome, UnmetObligation> {
        if OfferingStorage::list(self)
            .iter()
            .any(|row| row.data.name == input.name)
        {
            return Ok(PublishOfferingOutcome::NameTaken {
                error: OfferingNameTaken,
            });
        }
        let offering_id = OfferingId(Uuid(mint()));
        let category = category_of(input.kind);
        OfferingStorage::put(
            self,
            OfferingSnapshot {
                state: OfferingState::Published,
                data: OfferingData {
                    offering_id: offering_id.clone(),
                    name: input.name.clone(),
                    kind: input.kind,
                    summary: input.summary,
                    engine_id: input.engine_id,
                    category: Some(category),
                },
            },
        );
        let offering_published = OfferingPublished {
            offering_id,
            name: input.name,
            kind: input.kind,
            category,
        };
        Ok(match category {
            OfferingCategory::Ai => PublishOfferingOutcome::PublishedAi { offering_published },
            OfferingCategory::Data => PublishOfferingOutcome::PublishedData { offering_published },
            OfferingCategory::Messaging => {
                PublishOfferingOutcome::PublishedMessaging { offering_published }
            }
            OfferingCategory::Identity => {
                PublishOfferingOutcome::PublishedIdentity { offering_published }
            }
            OfferingCategory::Operations => {
                PublishOfferingOutcome::PublishedOperations { offering_published }
            }
            OfferingCategory::Development => {
                PublishOfferingOutcome::PublishedDevelopment { offering_published }
            }
        })
    }
}

/// The category a kind names (`weft.services.OfferingKind`, attribute `category`, cloudspec
/// 9b2cd64; the registry kinds of `development` since 8d47f02).
fn category_of(kind: OfferingKind) -> OfferingCategory {
    match kind {
        OfferingKind::Vector | OfferingKind::ModelEndpoint | OfferingKind::Knowledge => {
            OfferingCategory::Ai
        }
        OfferingKind::Cache
        | OfferingKind::Kv
        | OfferingKind::Sql
        | OfferingKind::ObjectStore
        | OfferingKind::Search => OfferingCategory::Data,
        OfferingKind::Queue | OfferingKind::Stream => OfferingCategory::Messaging,
        OfferingKind::Sso => OfferingCategory::Identity,
        OfferingKind::Scheduler => OfferingCategory::Operations,
        OfferingKind::GoProxy
        | OfferingKind::MavenRepository
        | OfferingKind::NpmRegistry
        | OfferingKind::HelmRepository
        | OfferingKind::CrateRegistry
        | OfferingKind::ContainerRegistry => OfferingCategory::Development,
    }
}
