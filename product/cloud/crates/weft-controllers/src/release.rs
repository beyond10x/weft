//! The ReleaseController's steps (`story:release-controller-loop`).
//!
//! R1 level (`ess/components.yaml`, "Level and time steps"):
//! `weft.deployments.RunningRolloutSteps` -> `weft.deployments.CompleteRolloutStep` as
//! ReleaseController, with `ready_replicas` the row count of
//! `weft.workloads.ReadyInstances(workload_id)` (running and health `Ready`).
//!
//! Then the next step (`story:release-later-steps`, `ess/components.yaml`, "Level and time
//! steps"): for each `Applying` release, its lowest step that has not succeeded, where that step is
//! a `Pending` rollout step whose row names its workload (`AddReleaseStep` records it) ->
//! `weft.deployments.StartReleaseStep` with that workload as ReleaseController. Every step before
//! it has succeeded, so `previous-step-incomplete` does not follow; the command's own guards
//! decide the rest (the workload lies in the release's environment). The apply route starts
//! position 1 itself; a first step it did not start is started here too.
//!
//! Then, after the last step (`ess/6-delivery/deployments.yaml`, `MarkReleaseLive`: "a release
//! goes live when every step succeeded"): each `Applying` release that is no rollback, has a step
//! and whose every step is `Succeeded` -> `weft.deployments.MarkReleaseLive` as
//! ReleaseController. The environment's previous live release becomes `Superseded` in that
//! command. No view lists such releases, so the step reads the release and step rows through the
//! storage port, as [`crate::per_node`] reads the workloads.
//!
//! - A step is completed only once the count reaches its `replicas`: below that the guard would
//!   answer `not-ready`, so the step sends nothing and reads again next tick, and the log gets no
//!   line per tick for a step that waits for its instances. A row without a workload or a count
//!   (neither happens for a step `StartReleaseStep` started) is left alone.
//! - A command that is refused (a step or a release whose state moved under it) waits before its
//!   next attempt ([`crate::waits`]), from one tick doubling up to 32.
//! - A rollback release goes live through `MarkRollbackLive`, which this step does not send.
//! - A hook step, and a rollout step whose row names no workload, is not started here: it stays
//!   `Pending`, and so does every step after it.

use serde_json::json;
use weft_impl::System;
use weft_types::actor::Actor;
use weft_types::behaviour::{ReleaseStepStorage, ReleaseStorage};
use weft_types::deployments::{ReleaseState, ReleaseStepState, StepKind};

use crate::waits::Waits;
use crate::{outcome, send, Context, Sent};

/// The command the step sends for a running rollout step whose instances are ready.
pub const COMPLETE_ROLLOUT_STEP: &str = "weft.deployments.CompleteRolloutStep";

/// The command the step sends for the next pending rollout step of an applying release.
pub const START_RELEASE_STEP: &str = "weft.deployments.StartReleaseStep";

/// The command the step sends for a release whose every step succeeded.
pub const MARK_RELEASE_LIVE: &str = "weft.deployments.MarkReleaseLive";

/// The name in the table of waits of the attempts of `CompleteRolloutStep`.
pub const STEPS: &str = "release-steps";

/// The name in the table of waits of the attempts of `StartReleaseStep`.
pub const NEXT: &str = "release-next-step";

/// The name in the table of waits of the attempts of `MarkReleaseLive`.
pub const LIVE: &str = "release-live";

/// One `CompleteRolloutStep` per running rollout step whose ready instances reach its count, then
/// one `StartReleaseStep` per `Applying` release whose next step is a pending rollout step with
/// its workload recorded, then one `MarkReleaseLive` per `Applying` release whose every step
/// succeeded: the commands sent. A view the system cannot read sends nothing of that part.
pub fn tick(system: &mut System, context: &Context<'_>) -> Vec<Sent> {
    let mut sent = complete_steps(system, context);
    sent.extend(start_next_steps(system, context));
    sent.extend(mark_live(system, context));
    sent
}

/// The `StartReleaseStep` part of [`tick`], in the order of the steps' identities.
fn start_next_steps(system: &mut System, context: &Context<'_>) -> Vec<Sent> {
    let steps = ReleaseStepStorage::list(context.ports);
    let mut next: Vec<(String, String)> = ReleaseStorage::list(context.ports)
        .into_iter()
        .filter(|release| release.state == ReleaseState::Applying)
        .filter_map(|release| {
            let step = steps
                .iter()
                .filter(|step| {
                    step.data.release_id == release.data.release_id
                        && step.state != ReleaseStepState::Succeeded
                })
                .min_by_key(|step| step.data.position)?;
            if step.state != ReleaseStepState::Pending || step.data.kind != StepKind::Rollout {
                return None;
            }
            let workload_id = step.data.workload_id.as_ref()?;
            Some((step.data.step_id.0 .0.clone(), workload_id.0 .0.clone()))
        })
        .collect();
    next.sort();
    let subjects: Vec<String> = next.iter().map(|(step_id, _)| step_id.clone()).collect();
    let mut waits = Waits::load(context.ports.store(), NEXT, &subjects);
    let mut sent = Vec::new();
    for (step_id, workload_id) in &next {
        if !waits.due(step_id) {
            continue;
        }
        let input = json!({"step_id": step_id, "job_id": null, "workload_id": workload_id});
        let answer = send(system, START_RELEASE_STEP, Actor::ReleaseController, &input);
        if outcome(&answer).as_deref() == Some("started") {
            waits.succeeded(step_id);
        } else {
            waits.failed(step_id);
        }
        sent.push(answer);
    }
    sent
}

/// The `CompleteRolloutStep` half of [`tick`].
fn complete_steps(system: &mut System, context: &Context<'_>) -> Vec<Sent> {
    let Ok(rows) = system.weft_control.running_rollout_steps() else {
        return Vec::new();
    };
    let mut ready = Vec::new();
    for row in rows {
        let (Some(workload_id), Some(replicas)) = (row.workload_id, row.replicas) else {
            continue;
        };
        let Ok(instances) = system.weft_control.ready_instances(workload_id.clone()) else {
            continue;
        };
        let count = i64::try_from(instances.len()).unwrap_or(i64::MAX);
        if count >= replicas {
            ready.push((row.step_id, workload_id, count));
        }
    }
    let subjects: Vec<String> = ready
        .iter()
        .map(|(step_id, _, _)| step_id.0 .0.clone())
        .collect();
    let mut waits = Waits::load(context.ports.store(), STEPS, &subjects);
    let mut sent = Vec::new();
    for ((step_id, workload_id, count), subject) in ready.into_iter().zip(&subjects) {
        if !waits.due(subject) {
            continue;
        }
        let input = json!({
            "step_id": step_id.0 .0,
            "workload_id": workload_id.0 .0,
            "ready_replicas": count,
        });
        let answer = send(
            system,
            COMPLETE_ROLLOUT_STEP,
            Actor::ReleaseController,
            &input,
        );
        if outcome(&answer).as_deref() == Some("succeeded") {
            waits.succeeded(subject);
        } else {
            waits.failed(subject);
        }
        sent.push(answer);
    }
    sent
}

/// The `MarkReleaseLive` half of [`tick`], in the order of the releases' identities.
fn mark_live(system: &mut System, context: &Context<'_>) -> Vec<Sent> {
    let steps = ReleaseStepStorage::list(context.ports);
    let mut releases: Vec<_> = ReleaseStorage::list(context.ports)
        .into_iter()
        .filter(|release| {
            release.state == ReleaseState::Applying && release.data.rollback_of.is_none()
        })
        .filter(|release| {
            let mut of = steps
                .iter()
                .filter(|step| step.data.release_id == release.data.release_id)
                .peekable();
            of.peek().is_some() && of.all(|step| step.state == ReleaseStepState::Succeeded)
        })
        .map(|release| release.data.release_id)
        .collect();
    releases.sort_by(|a, b| a.0 .0.cmp(&b.0 .0));
    let subjects: Vec<String> = releases.iter().map(|id| id.0 .0.clone()).collect();
    let mut waits = Waits::load(context.ports.store(), LIVE, &subjects);
    let mut sent = Vec::new();
    for subject in &subjects {
        if !waits.due(subject) {
            continue;
        }
        let input = json!({"release_id": subject});
        let answer = send(system, MARK_RELEASE_LIVE, Actor::ReleaseController, &input);
        if outcome(&answer).as_deref() == Some("live") {
            waits.succeeded(subject);
        } else {
            waits.failed(subject);
        }
        sent.push(answer);
    }
    sent
}
