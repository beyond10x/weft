//! What the control host does not run of the blocks weft vendors (cloudspec 7cc0c24,
//! `story:cloudspec-pin-7cc0c24` outcome 6), written once at start on standard error, one JSON
//! line each, before the control host listens ([`records`]).
//!
//! - Each level step of a component weft does not run is one line of cloudspec's
//!   `cloudspec-step-refusal/1` (`docs/layers/runtime-ports.md` § Level steps): [`REFUSED_STEPS`],
//!   the three level steps of `build-pool` (`blocks/components.yaml`), reason `component_not_run`.
//! - What that format cannot name is one line of weft's own `weft-not-run/1`, with the keys
//!   `format`, `block`, `name` and `reason` in that order and no other ([`NOT_RUN`]): the
//!   component `build-pool` itself, its time step `MarkDue` (cloudspec has no record for a time
//!   step yet), the trace streams of the observability block, the telemetry declarations of an
//!   architecture, and the member deliveries of the credentials block
//!   (`weft.credentials.MemberDelivery`): the control host runs the two grant steps of component
//!   `credential-pool` over the members of its providers file instead
//!   ([`crate::member_grants`], `story:claude-member-secrets`). cloudspec has no record of a
//!   block a runtime does not run; `weft-not-run/1` is weft's until it has one.
//!
//! No component of `ess/components.yaml` owns `weft.builds` or accepts `OpenTraceStream` and
//! `RetireTraceStream`, so the control host has no route for them (`404`); the apply route reads
//! no telemetry declaration of a submission.

use serde_json::Value;

/// A level step of a cloudspec component that weft does not run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RefusedStep {
    /// The component that declares it.
    pub component: &'static str,
    /// The view whose rows it acts on.
    pub view: &'static str,
    /// The command it runs once per row.
    pub command: &'static str,
    /// The actor it runs the command as.
    pub actor: &'static str,
    /// The polling period the blocks name.
    pub every: &'static str,
    /// Why weft does not run it, a snake_case name.
    pub reason: &'static str,
}

impl RefusedStep {
    /// The `cloudspec-step-refusal/1` line: the keys `format`, `component`, `view`, `command`,
    /// `actor`, `every` and `reason`, in that order, and no other.
    pub fn record(&self) -> String {
        format!(
            "{{\"format\":\"cloudspec-step-refusal/1\",\"component\":{},\"view\":{},\"command\":{},\"actor\":{},\"every\":{},\"reason\":{}}}",
            text(self.component),
            text(self.view),
            text(self.command),
            text(self.actor),
            text(self.every),
            text(self.reason)
        )
    }
}

/// A member of a vendored block that weft does not run and that no step record names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotRun {
    /// The cloudspec block, by its domain (`cloud.builds`).
    pub block: &'static str,
    /// What is not run: a component, a qualified command or entity, or `telemetry`.
    pub name: &'static str,
    /// Why, a snake_case name.
    pub reason: &'static str,
}

impl NotRun {
    /// The `weft-not-run/1` line: the keys `format`, `block`, `name` and `reason`, in that order,
    /// and no other.
    pub fn record(&self) -> String {
        format!(
            "{{\"format\":\"weft-not-run/1\",\"block\":{},\"name\":{},\"reason\":{}}}",
            text(self.block),
            text(self.name),
            text(self.reason)
        )
    }
}

const BUILD_POOL: &str = "build-pool";
const INSTANCE: &str = "weft.actors.Instance";
const COMPONENT_NOT_RUN: &str = "component_not_run";

/// The level steps of `build-pool` (cloudspec 7cc0c24, `story:build-pool-block`): weft runs no
/// build pool.
pub const REFUSED_STEPS: &[RefusedStep] = &[
    RefusedStep {
        component: BUILD_POOL,
        view: "weft.builds.QueuedJobs",
        command: "weft.builds.AdmitJob",
        actor: INSTANCE,
        every: "PT1S",
        reason: COMPONENT_NOT_RUN,
    },
    RefusedStep {
        component: BUILD_POOL,
        view: "weft.builds.RecheckJobs",
        command: "weft.builds.RequeueJob",
        actor: INSTANCE,
        every: "PT1S",
        reason: COMPONENT_NOT_RUN,
    },
    RefusedStep {
        component: BUILD_POOL,
        view: "weft.builds.DueJobs",
        command: "weft.builds.KillJob",
        actor: INSTANCE,
        every: "PT1S",
        reason: COMPONENT_NOT_RUN,
    },
];

/// The block members weft does not run that [`REFUSED_STEPS`] cannot name.
pub const NOT_RUN: &[NotRun] = &[
    NotRun {
        block: "cloud.builds",
        name: BUILD_POOL,
        reason: COMPONENT_NOT_RUN,
    },
    NotRun {
        block: "cloud.builds",
        name: "weft.builds.MarkDue",
        reason: "time_step_not_run",
    },
    NotRun {
        block: "cloud.observability",
        name: "weft.observability.TraceStream",
        reason: "trace_streams_not_run",
    },
    NotRun {
        block: "cloud.observability",
        name: "telemetry",
        reason: "telemetry_declarations_not_run",
    },
    NotRun {
        block: "cloud.credentials",
        name: "weft.credentials.MemberDelivery",
        reason: "member_deliveries_from_providers_file",
    },
];

/// Every line, the step records first.
pub fn records() -> Vec<String> {
    REFUSED_STEPS
        .iter()
        .map(RefusedStep::record)
        .chain(NOT_RUN.iter().map(NotRun::record))
        .collect()
}

fn text(value: &str) -> String {
    Value::String(value.to_owned()).to_string()
}
