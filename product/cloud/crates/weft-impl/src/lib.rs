//! What synthesis leaves to weft, written by hand: the ports of the generated behaviours and the
//! obligations on the skeleton's path (`docs/implementation.md`, decisions A2-A4).
//!
//! - [`Ports`]: the storage port on SQLite ([`storage`], one table per entity, one database file)
//!   and the context port ([`context`]: the clock, identities minted as UUIDv4, the `external:`
//!   decider, the caller's attributes). One `Ports` is shared by the three components of the
//!   [`System`]; clones share one store and one context. The control host hands it the
//!   cloud-layer ports it serves: `secret-store` ([`Ports::set_secret_store`]) and `objects`
//!   ([`Ports::set_objects`]).
//! - The obligations of `src/behaviours/`, one file each; every other obligation answers the
//!   generated stub, `UnmetObligation` (`build.rs`).
//! - [`links`]: the links of the formations (`weft.architecture.Link`), a table kept by hand: no
//!   generated storage port keeps them (`story:slot-node-host-paths`).
//! - [`log`]: the control host log, one JSON line per answered request, published event and
//!   binding answer.
//! - [`member_grants`]: the grants the control host wrote for its providers' member secrets, a
//!   table kept by hand (`story:claude-member-secrets`).
//! - [`bindings`]: the bindings of the path delivered by hand, with their per-refusal policies.
//! - [`quota`]: the `over-quota` decision of the outcome group `quota`.
//! - [`conversions`]: the conversions of `ess/components.yaml` the path needs.
//! - [`transformations`]: the binding transformations the generated system owes.

use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

pub mod bindings;
pub mod context;
pub mod conversions;
pub mod documents;
pub mod links;
pub mod log;
pub mod member_grants;
pub mod placement;
pub mod quota;
pub mod storage;
pub mod transformations;

/// What `build.rs` writes from the generated code: the storage port, the `Row` enum, the codecs
/// and the stub of every obligation without a file of `src/behaviours/`. Its text follows from
/// the specification, so clippy does not lint it (`tools/check.d/20-rust-lint.sh`); the
/// hand-written behaviours are included outside this module and stay linted.
#[allow(clippy::all)]
mod generated {
    use crate::Ports;

    include!(concat!(env!("OUT_DIR"), "/weft_impl_generated.rs"));
}

pub use generated::{Row, ENTITIES};

/// `weft_types::behaviour`, with each storage trait also under the name of its entity where no
/// other entity has that name (`InstanceStorage` for `WeftWorkloadsInstanceStorage`): ESS 0.99.2
/// qualifies every storage trait's name once two entities share a name (cloudspec 2dd4ca8:
/// `weft.credentials.Session` beside `weft.workloads.Session`). weft's code names the traits
/// through this module (`build.rs`, `write_names`).
pub mod behaviour {
    include!(concat!(env!("OUT_DIR"), "/weft_impl_names.rs"));
}

include!(concat!(env!("OUT_DIR"), "/weft_impl_behaviours.rs"));

/// The generated behaviours over weft's ports: the behaviour bundle of every component.
pub type Behaviours = crate::behaviour::Generated<Ports>;

/// The `weft` system with weft's ports behind every component.
pub type System =
    weft_system::System<Behaviours, Behaviours, Behaviours, transformations::Transformations>;

/// The storage and context ports. Clones share the same store and context.
#[derive(Clone)]
pub struct Ports {
    shared: Arc<Shared>,
}

struct Shared {
    store: storage::Store,
    context: Mutex<context::State>,
    /// The backend of `ClusterStore` (the port `secret-store`); `None` until the control host
    /// sets one.
    secrets: Mutex<Option<Arc<dyn weft_platform::cloud::SecretStore>>>,
    /// The port `objects` (the buckets and the artifact store); `None` until the control host
    /// sets one.
    objects: Mutex<Option<Arc<dyn weft_platform::cloud::Objects>>>,
}

impl Ports {
    /// Ports over the state file at `state` (created when absent), with the system clock.
    ///
    /// # Errors
    ///
    /// What SQLite refuses while opening the file or creating its tables.
    pub fn open(state: &Path) -> Result<Self, storage::Error> {
        Self::open_with_clock(state, context::Clock::system())
    }

    /// Ports over the state file at `state` with the clock `clock`.
    ///
    /// # Errors
    ///
    /// As [`Ports::open`].
    pub fn open_with_clock(state: &Path, clock: context::Clock) -> Result<Self, storage::Error> {
        Ok(Self {
            shared: Arc::new(Shared {
                store: storage::Store::open(state)?,
                context: Mutex::new(context::State::new(clock)),
                secrets: Mutex::new(None),
                objects: Mutex::new(None),
            }),
        })
    }

    /// The store behind the storage port.
    pub fn store(&self) -> &storage::Store {
        &self.shared.store
    }

    /// Sets the attributes of the caller of the command about to run; the next call replaces
    /// them.
    pub fn set_caller(&self, caller: context::CallerAttributes) {
        self.context().caller = caller;
    }

    /// Sets the placement the control host serves, the setting `placement` of component
    /// `weft-control` (cloudspec 00cddb2): `weft.infrastructure.CreateCloud` answers
    /// `placement-not-served` for a cloud of another ([`context::decider`]). Ports whose
    /// placement is not set decide nothing on it: only a control host serves commands, and it
    /// always sets it.
    pub fn set_placement(&self, placement: weft_types::infrastructure::Placement) {
        self.context().placement = Some(placement);
    }

    /// Sets the backend of `ClusterStore`, the port `secret-store`
    /// (`story:ports-cloud-secret-store-local`): `weft.secrets.AddSecretVersion` writes a value
    /// to it and `weft.secrets.DeliverSecret` reads one back. Ports without one answer
    /// `BackendUnavailable` for every value.
    pub fn set_secret_store(&self, store: Arc<dyn weft_platform::cloud::SecretStore>) {
        *self
            .shared
            .secrets
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(store);
    }

    /// The backend of `ClusterStore`, when the control host set one.
    pub fn secret_store(&self) -> Option<Arc<dyn weft_platform::cloud::SecretStore>> {
        self.shared
            .secrets
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// Sets the port `objects` (`story:ports-cloud-objects-local`): the provisioner of the
    /// control host's tick makes and removes the buckets of `weft.resources.Bucket` in it and
    /// counts their objects. Ports without one provision no bucket.
    pub fn set_objects(&self, objects: Arc<dyn weft_platform::cloud::Objects>) {
        *self
            .shared
            .objects
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(objects);
    }

    /// The port `objects`, when the control host set one.
    pub fn objects(&self) -> Option<Arc<dyn weft_platform::cloud::Objects>> {
        self.shared
            .objects
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    fn context(&self) -> MutexGuard<'_, context::State> {
        self.shared
            .context
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// The system over `ports`: every component's behaviours are the generated ones over a clone of
/// `ports`, and the binding transformations the system owes are [`transformations::Transformations`].
pub fn system(ports: &Ports) -> System {
    let behaviours = || crate::behaviour::Generated::new(ports.clone());
    weft_system::System::new(
        weft_api::WeftApi::new(behaviours()),
        weft_control::WeftControl::new(behaviours()),
        weft_edge::WeftEdge::new(behaviours()),
        transformations::Transformations,
    )
}
