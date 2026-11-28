//! `weft.workloads.RecordCheckResult` (`ess/4-applications/workloads.yaml`), sent by the node
//! agent with the result of one run of a check of an instance's process and the count of equal
//! results in a row (`story:slot-node-single-rules`: the node runs a `Command` check through its
//! `exec` port), in the selection precedence of its contract:
//!
//! 1. the input guard `invalid-count` (`consecutive < 1`);
//! 2. the row the input names: `no-such-instance`;
//! 3. the present-related refusals in order: `wrong-node` (on no node, or on another),
//!    `check-not-declared` (no process of that name declares a check of that role),
//!    `startup-pending` (a result other than a startup check's while the instance is `Starting`);
//! 4. the moves, each reading the threshold from the instance's own copy of the process's check
//!    of that role: `ready-reached` (a passing `Ready` check at its success threshold, the
//!    instance `Running` with health `Starting` or `NotReady`: health `Ready`, `ready`),
//!    `ready-lost` (a failing `Ready` check at its failure threshold, the instance `Running` with
//!    health `Starting` or `Ready`: health `NotReady`, not `ready`), `alive-failed-no-restart`
//!    and `alive-failed` (a failing `Alive` check at its failure threshold on a `Running`
//!    instance; no restart under restart mode `Never`), `startup-failed` (a failing `Startup`
//!    check at its threshold on a `Starting` instance); each also publishes `CheckObserved`;
//! 5. `observed`: any other result of a `Starting` or `Running` instance, which changes nothing;
//! 6. `other-state` otherwise.

use weft_types::behaviour::InstanceStorage;
use weft_types::obligation::UnmetObligation;
use weft_types::workloads::obligations::RecordCheckResultBehavior;
use weft_types::workloads::{
    AliveCheckFailed, Check, CheckNotDeclared, CheckObserved, CheckRole, InstanceHealth,
    InstanceNotReady, InstanceReady, InstanceState, InvalidCount, NotFound, RecordCheckResult,
    RecordCheckResultOutcome, RestartMode, StartupCheckFailed, StartupPending, StateConflict,
    WrongNode,
};

use crate::Ports;

impl RecordCheckResultBehavior for Ports {
    fn record_check_result(
        &mut self,
        input: RecordCheckResult,
    ) -> Result<RecordCheckResultOutcome, UnmetObligation> {
        if input.consecutive < 1 {
            return Ok(RecordCheckResultOutcome::InvalidCount {
                error: InvalidCount,
            });
        }
        let Some(mut instance) = InstanceStorage::get(self, &input.instance_id) else {
            return Ok(RecordCheckResultOutcome::NoSuchInstance { error: NotFound });
        };
        if instance.data.node_id.as_ref() != Some(&input.node_id) {
            return Ok(RecordCheckResultOutcome::WrongNode { error: WrongNode });
        }
        let checks: Vec<Check> = instance
            .data
            .processes
            .iter()
            .filter(|process| process.name == input.process)
            .flat_map(|process| process.checks.iter())
            .filter(|check| check.role == input.role)
            .cloned()
            .collect();
        if checks.is_empty() {
            return Ok(RecordCheckResultOutcome::CheckNotDeclared {
                error: CheckNotDeclared,
            });
        }
        let state = instance.state;
        if state == InstanceState::Starting && input.role != CheckRole::Startup {
            return Ok(RecordCheckResultOutcome::StartupPending {
                error: StartupPending,
            });
        }
        let at = |threshold: fn(&Check) -> i64| {
            checks
                .iter()
                .any(|check| input.consecutive >= threshold(check))
        };
        let successes = at(|check| check.success_threshold);
        let failures = at(|check| check.failure_threshold);
        let health = instance.data.health;
        let workload_id = instance.data.workload_id.clone();
        let check_observed = CheckObserved {
            instance_id: input.instance_id.clone(),
            process: input.process.clone(),
            role: input.role,
            passed: input.passed,
        };
        let running = state == InstanceState::Running;
        let outcome = match (input.role, input.passed) {
            (CheckRole::Ready, true)
                if running
                    && matches!(health, InstanceHealth::Starting | InstanceHealth::NotReady)
                    && successes =>
            {
                instance.data.health = InstanceHealth::Ready;
                instance.data.ready = true;
                RecordCheckResultOutcome::ReadyReached {
                    check_observed,
                    instance_ready: InstanceReady {
                        instance_id: input.instance_id,
                        workload_id,
                    },
                }
            }
            (CheckRole::Ready, false)
                if running
                    && matches!(health, InstanceHealth::Starting | InstanceHealth::Ready)
                    && failures =>
            {
                instance.data.health = InstanceHealth::NotReady;
                instance.data.ready = false;
                RecordCheckResultOutcome::ReadyLost {
                    check_observed,
                    instance_not_ready: InstanceNotReady {
                        instance_id: input.instance_id,
                        workload_id,
                    },
                }
            }
            (CheckRole::Alive, false) if running && failures => {
                let restart = instance.data.restart_policy.mode != RestartMode::Never;
                let alive_check_failed = AliveCheckFailed {
                    instance_id: input.instance_id,
                    process: input.process,
                    consecutive_failures: input.consecutive,
                    node_id: input.node_id,
                    workload_id,
                    restart,
                };
                if restart {
                    RecordCheckResultOutcome::AliveFailed {
                        check_observed,
                        alive_check_failed,
                    }
                } else {
                    RecordCheckResultOutcome::AliveFailedNoRestart {
                        check_observed,
                        alive_check_failed,
                    }
                }
            }
            (CheckRole::Startup, false) if state == InstanceState::Starting && failures => {
                RecordCheckResultOutcome::StartupFailed {
                    check_observed,
                    startup_check_failed: StartupCheckFailed {
                        instance_id: input.instance_id,
                        process: input.process,
                        consecutive_failures: input.consecutive,
                    },
                }
            }
            _ if matches!(state, InstanceState::Starting | InstanceState::Running) => {
                RecordCheckResultOutcome::Observed { check_observed }
            }
            _ => {
                return Ok(RecordCheckResultOutcome::OtherState {
                    error: StateConflict,
                })
            }
        };
        InstanceStorage::put(self, instance);
        Ok(outcome)
    }
}
