//! The member secrets of the control host's providers (`story:claude-member-secrets`): weft-control
//! runs the two member-grant steps of cloudspec's component `credential-pool`
//! (`blocks/components.yaml`; `ess/components.yaml`, "Level and time steps"), and makes the secret
//! of a claude member named by account.
//!
//! The rows of the steps are the members of the providers file ([`crate::providers`]), not
//! `weft.credentials.MemberDelivery` records: no component of weft holds that entity (the control
//! host writes a `weft-not-run/1` line for it, [`crate::not_run`]). Each member secret of a
//! provider that is not Retired is delivered to every part [`GATEWAY`] of the platform: a `Defined`
//! workload of the open scope marked as the platform's whose identity ends in `/gateway`, the
//! part of cloudspec's `model-gateway-host` that calls the provider with a member's credential. Its
//! target is the variable the gateway reads the secret from ([`variable_of`]: `claude-token-a` as
//! `CLAUDE_TOKEN_A`), as a file of the gateway's start would carry it.
//!
//! [`run`] runs on every tick of the control host ([`crate::Host::tick`]), in the tick's unit, in
//! this order:
//!
//! 1. Managed secrets: each member named by account (`{account: "<label>", ...}`, its secret
//!    `claude-<label>`) whose secret the platform's scope does not hold gets it:
//!    `weft.secrets.CreateSecret` of a `Platform` secret with no value, backend
//!    [`crate::secrets::BACKEND`], `managed_by` the provider's name, as `weft.actors.ControlPlane`
//!    acting in that scope. The operator enters the value with `weft secret set`, as for any
//!    secret. A secret of that name that exists already, made by hand or by an earlier load, is
//!    used as it is: one made by hand stays without `managed_by`.
//! 2. Revoke (cloudspec's `RetiredGrants` -> `weft.secrets.RevokePlatformGrant`): each grant this
//!    step wrote ([`weft_impl::member_grants`]) whose secret no member of the file names any more
//!    is revoked while it is `Active`; its row is dropped once the grant is not `Active`.
//! 3. Grant (cloudspec's `UngrantedDeliveries` -> `weft.secrets.GrantPlatformSecret`): each member
//!    secret the platform's scope holds is granted to each gateway part, as `EnvVar` at its
//!    variable, unless an `Active` grant of the same secret, part and target exists (an apply's or
//!    one from an earlier build, which this step never revokes) or this step wrote one before (a
//!    grant revoked by hand stays revoked while the member stays in the file). The grant's
//!    identity is minted here and kept with the row.
//!
//! A command that is refused is attempted again after a wait that doubles
//! ([`weft_controllers::waits`]). A member's provider need not be Ready: the grant names the
//! secret, and a start delivers it once it has a value.
//!
//! `managed_by`: the field of `weft.secrets.Secret` (cloudspec 5535eb3,
//! `story:cloudspec-pin-5535eb3`) that names the provider that made a secret; only
//! `CreateSecret` sets it, and the providers file is not read for it. `GET
//! /weft/managed-secrets` ([`answer`]) lists `{"rows": [{"name", "managed_by"}]}`, the rows of
//! the view `weft.secrets.Secrets` of the platform's scope that are not `Deleted` and name a
//! provider, for the cluster operator and for a caller acting in the platform's scope (`403` for
//! any other). Names only, never a value.

use std::sync::Mutex;

use serde_json::{json, Value};
use weft_impl::behaviour::{
    SecretBackendStorage, SecretGrantStorage, SecretStorage, WorkloadStorage,
};
use weft_impl::context::{mint, CallerAttributes};
use weft_impl::member_grants::{self, MemberGrant};
use weft_impl::Ports;
use weft_platform::providers::{claude, Contribution, ProviderStatus, State};
use weft_server::http::{self, Request, Response};
use weft_server::weft_control;
use weft_types::actor::{Actor, Caller};
use weft_types::secrets::{SecretGrantState, SecretScope, SecretState};
use weft_types::shared::ScopeId;
use weft_types::workloads::WorkloadState;

use weft_controllers::waits::Waits;

use crate::Unit;

/// The path of the route of the managed secrets.
pub const PATH: &str = "/weft/managed-secrets";

/// The part of the platform a member secret is granted to: the last segment of its workload
/// identity.
pub const GATEWAY: &str = "gateway";

/// The step's names in the table of waits.
const CREATE_STEP: &str = "managed-secret";
const GRANT_STEP: &str = "member-grant";
const REVOKE_STEP: &str = "member-revoke";

/// One secret a member of the providers file names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberSecret {
    /// The secret's name.
    pub secret: String,
    /// The provider whose member names it.
    pub provider: String,
    /// Whether the member names it by account, so the control host makes it, managed by the
    /// provider, when the platform's scope has none of that name.
    pub managed: bool,
}

/// The member secrets of `statuses`: each secret a member of a claude provider of `credentials`
/// that is not Retired names, once, in the file's order.
pub fn member_secrets(statuses: &[ProviderStatus]) -> Vec<MemberSecret> {
    let mut found: Vec<MemberSecret> = Vec::new();
    for status in statuses {
        if status.state == State::Retired
            || status.adapter != claude::ADAPTER
            || !status.contributes.contains(&Contribution::Credentials)
        {
            continue;
        }
        for member in &status.members {
            if found.iter().any(|held| held.secret == member.member.secret) {
                continue;
            }
            found.push(MemberSecret {
                secret: member.member.secret.clone(),
                provider: status.name.clone(),
                managed: member.member.account.is_some(),
            });
        }
    }
    found
}

/// The variable the gateway reads the secret `secret` from: its name in capitals, `-` as `_`.
pub fn variable_of(secret: &str) -> String {
    secret
        .chars()
        .map(|c| {
            if c == '-' {
                '_'
            } else {
                c.to_ascii_uppercase()
            }
        })
        .collect()
}

/// What the control host holds of the providers' members: `None` until the providers set it, so
/// a start revokes nothing before it read its file.
#[derive(Debug, Default)]
pub struct Members(Mutex<Option<Vec<MemberSecret>>>);

impl Members {
    /// Holds `members`, the members of the providers file as last read.
    pub fn set(&self, members: Vec<MemberSecret>) {
        *self.lock() = Some(members);
    }

    /// What it holds.
    pub fn get(&self) -> Option<Vec<MemberSecret>> {
        self.lock().clone()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<Vec<MemberSecret>>> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// Sends `command` with `input` to weft-control in `unit` as the control plane, acting in `scope`
/// when one is given: the outcome it answered, `None` for a refusal without one. A refusal does
/// not abort the unit.
fn send(
    unit: &mut Unit<'_>,
    ports: &Ports,
    command: &'static str,
    scope: Option<&ScopeId>,
    input: &Value,
) -> Option<String> {
    let short = command.rsplit('.').next().unwrap_or(command);
    let request = Request {
        method: "POST".to_owned(),
        path: format!("/weft/commands/{short}"),
        body: input.to_string().into_bytes(),
        ..Request::default()
    };
    let caller = Caller {
        actor: Actor::ControlPlane,
    };
    let answer = unit.run(Some(command), Some(Actor::ControlPlane.name()), |system| {
        ports.set_caller(CallerAttributes {
            scope_id: scope.map(|scope| scope.0 .0.clone()),
            ..CallerAttributes::default()
        });
        let answer = weft_control::dispatch_with_events(system, Some(&caller), &request);
        ports.set_caller(CallerAttributes::default());
        answer
    });
    serde_json::from_str::<Value>(&answer.body)
        .ok()?
        .get("outcome")?
        .as_str()
        .map(str::to_owned)
}

/// One pass of the steps over `members` in `unit` (see the module's header). Nothing happens
/// while no open scope is marked as the platform's.
pub fn run(unit: &mut Unit<'_>, ports: &Ports, members: &[MemberSecret]) {
    let Some(platform) = crate::secrets::platform_scope(ports) else {
        return;
    };
    let secret_id = |name: &str| {
        SecretStorage::list(ports)
            .into_iter()
            .find(|row| {
                row.state == SecretState::Active
                    && row.data.scope == SecretScope::Platform
                    && row.data.scope_id == platform
                    && row.data.name.0 == name
            })
            .map(|row| row.data.secret_id)
    };

    // 1. The managed secrets.
    let missing: Vec<&MemberSecret> = members
        .iter()
        .filter(|member| member.managed && secret_id(&member.secret).is_none())
        .collect();
    let subjects: Vec<String> = missing.iter().map(|member| member.secret.clone()).collect();
    let mut waits = Waits::load(ports.store(), CREATE_STEP, &subjects);
    let backend = SecretBackendStorage::list(ports)
        .into_iter()
        .find(|row| row.data.name == crate::secrets::BACKEND)
        .map(|row| row.data.backend_id.0 .0);
    if let Some(backend_id) = backend {
        for member in missing {
            if !waits.due(&member.secret) {
                continue;
            }
            let input = json!({
                "scope_id": platform.0 .0, "scope": "Platform", "path": null,
                "name": member.secret, "backend_id": backend_id, "managed_by": member.provider,
            });
            let outcome = send(
                unit,
                ports,
                "weft.secrets.CreateSecret",
                Some(&platform),
                &input,
            );
            if outcome.as_deref() == Some("created") {
                waits.succeeded(&member.secret);
            } else {
                waits.failed(&member.secret);
            }
        }
    }

    // 2. Revoke the grants of secrets no member names any more.
    let named = |secret: &str| members.iter().any(|member| member.secret == secret);
    let kept = member_grants::list(ports);
    let retired: Vec<&MemberGrant> = kept.iter().filter(|row| !named(&row.secret)).collect();
    let subjects: Vec<String> = retired.iter().map(|row| row.grant_id.clone()).collect();
    let mut waits = Waits::load(ports.store(), REVOKE_STEP, &subjects);
    for row in retired {
        let grant_id =
            weft_types::shared::SecretGrantId(weft_types::primitives::Uuid(row.grant_id.clone()));
        let active = SecretGrantStorage::get(ports, &grant_id)
            .is_some_and(|grant| grant.state == SecretGrantState::Active);
        if !active {
            member_grants::delete(ports, &row.grant_id);
            continue;
        }
        if !waits.due(&row.grant_id) {
            continue;
        }
        let input = json!({"grant_id": row.grant_id});
        let outcome = send(
            unit,
            ports,
            "weft.secrets.RevokePlatformGrant",
            None,
            &input,
        );
        if outcome.as_deref() == Some("revoked") {
            member_grants::delete(ports, &row.grant_id);
            waits.succeeded(&row.grant_id);
        } else {
            waits.failed(&row.grant_id);
        }
    }

    // 3. Grant each member secret to each gateway part.
    let gateways: Vec<String> = WorkloadStorage::list(ports)
        .into_iter()
        .filter(|row| {
            row.state == WorkloadState::Defined
                && row.data.scope_id == platform
                && row.data.identity.0.rsplit('/').next() == Some(GATEWAY)
                && row.data.identity.0.contains('/')
        })
        .map(|row| row.data.identity.0)
        .collect();
    let kept = member_grants::list(ports);
    let grants = SecretGrantStorage::list(ports);
    let mut due = Vec::new();
    for member in members {
        let Some(id) = secret_id(&member.secret) else {
            continue;
        };
        let target = variable_of(&member.secret);
        for gateway in &gateways {
            let held = grants.iter().any(|grant| {
                grant.state == SecretGrantState::Active
                    && grant.data.secret_id == id
                    && grant.data.identity.0 == *gateway
                    && grant.data.target.0 == target
            });
            let written = kept
                .iter()
                .any(|row| row.secret == member.secret && row.grantee == *gateway);
            if !held && !written {
                due.push((member, gateway.clone(), target.clone()));
            }
        }
    }
    let subjects: Vec<String> = due
        .iter()
        .map(|(member, gateway, _)| format!("{} {gateway}", member.secret))
        .collect();
    let mut waits = Waits::load(ports.store(), GRANT_STEP, &subjects);
    for ((member, gateway, target), subject) in due.into_iter().zip(&subjects) {
        if !waits.due(subject) {
            continue;
        }
        let grant_id = mint();
        let input = json!({
            "grant_id": grant_id, "secret": member.secret, "grantee": gateway,
            "delivery": "EnvVar", "target": target,
        });
        let outcome = send(
            unit,
            ports,
            "weft.secrets.GrantPlatformSecret",
            None,
            &input,
        );
        if outcome.as_deref() == Some("granted") {
            member_grants::put(
                ports,
                &MemberGrant {
                    grant_id,
                    secret: member.secret.clone(),
                    grantee: gateway,
                    target,
                    provider: member.provider.clone(),
                },
            );
            waits.succeeded(subject);
        } else {
            waits.failed(subject);
        }
    }
}

/// The secrets of the platform's scope of `ports` a provider manages, `(name, provider)` by name:
/// the rows of `weft.secrets.Secrets` for that scope that are not `Deleted` and whose
/// `managed_by` names a provider.
pub fn managed(ports: &Ports) -> Vec<(String, String)> {
    let Some(platform) = crate::secrets::platform_scope(ports) else {
        return Vec::new();
    };
    let mut rows: Vec<(String, String)> = SecretStorage::list(ports)
        .into_iter()
        .filter(|row| row.data.scope_id == platform && row.state != SecretState::Deleted)
        .filter_map(|row| {
            let provider = row
                .data
                .managed_by
                .filter(|provider| !provider.is_empty())?;
            Some((row.data.name.0, provider))
        })
        .collect();
    rows.sort();
    rows
}

/// The answer to a request on [`PATH`], as the caller [`crate::authenticate`] finds with
/// `trust_callers`, over the secrets of the platform's scope of `ports` ([`managed`]).
pub fn answer(ports: &Ports, request: &Request, trust_callers: bool) -> Response {
    if request.method != "GET" {
        return http::method_not_allowed("GET");
    }
    let (caller, attributes) = crate::authenticate(request, trust_callers);
    let platform = crate::secrets::platform_scope(ports).map(|scope| scope.0 .0);
    let operator = caller.as_ref().map(|caller| caller.actor) == Some(Actor::ClusterOperator);
    let in_platform = caller.is_some() && platform.is_some() && attributes.scope_id == platform;
    if !operator && !in_platform {
        return Response::refusal(
            403,
            &format!("not granted: only weft.actors.ClusterOperator or a caller acting in the platform's scope reads {PATH}"),
        );
    }
    let rows: Vec<Value> = managed(ports)
        .into_iter()
        .map(|(name, provider)| json!({"name": name, "managed_by": provider}))
        .collect();
    Response::new(200, http::JSON, json!({ "rows": rows }).to_string())
}
