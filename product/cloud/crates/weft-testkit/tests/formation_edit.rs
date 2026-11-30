//! The edits of a formation's topology the account console sends, and the views its formation
//! pages read (`story:formation-edit-commands`; `ess/cloud/9-composition/architecture.yaml`):
//! `RemoveComponent`, `RemoveLink` and `RemoveFromBorder` with each refusal in the declaration
//! order of the specification, and the views `FormationLinks`, `FormationBorder` and
//! `FormationWorkloads`. Since cloudspec 6f71abf (`story:cloudspec-pin-6f71abf`) every command
//! whose subject is a row of a formation answers an unknown subject with its `unknown-<x>`, and a
//! subject of another formation from its own row.
//!
//! A control host in this process; its storage port arranges what no command of weft reaches
//! (a retired formation, a config mount, a scale setting). The `routed` refusals of
//! `RemoveComponent` and `RemoveFromBorder` read a `weft.architecture.Route`, which weft does not
//! store while `AddRoute` answers 501: [`the_routed_refusals_wait_for_add_route`] holds that
//! premise, so the first story that stores a route finds these refusals to wire.

use serde_json::{json, Value};
use weft_client::{Client, Expect};
use weft_impl::behaviour::{
    ComponentStorage, ConfigMountStorage, ConfigOverrideStorage, ConfigStorage, FormationStorage,
    Generated, RouteStorage, ScaleSettingStorage, TierStorage,
};
use weft_impl::context::{mint, CallerAttributes};
use weft_impl::Ports;
use weft_testkit::steps::{self, Definitions, Path, DEPLOYER};
use weft_testkit::InProcess;
use weft_types::architecture::{
    ConfigData, ConfigMountData, ConfigMountSnapshot, ConfigMountState, ConfigName,
    ConfigOverrideData, ConfigOverrideSnapshot, ConfigOverrideState, ConfigSnapshot, ConfigState,
    FormationState, MountKind, RouteData, RouteSnapshot, RouteState, ScaleSettingData,
    ScaleSettingSnapshot, ScaleSettingState, TierData, TierName, TierSnapshot, TierState,
};
use weft_types::edge::obligations::RemoveEndpointBehavior;
use weft_types::edge::{Port, RemoveEndpoint, RemoveEndpointOutcome};
use weft_types::primitives::Uuid;
use weft_types::shared::{
    ComponentId, ConfigId, ConfigMountId, ConfigOverrideId, EndpointId, EnvironmentId, FormationId,
    RouteId, ScaleSettingId, ScopeId, TierId,
};

const ADD_COMPONENT: &str = "weft.architecture.AddComponent";
const REMOVE_COMPONENT: &str = "weft.architecture.RemoveComponent";
const ADD_LINK: &str = "weft.architecture.AddLink";
const REMOVE_LINK: &str = "weft.architecture.RemoveLink";
const ADD_TO_BORDER: &str = "weft.architecture.AddToBorder";
const REMOVE_FROM_BORDER: &str = "weft.architecture.RemoveFromBorder";
const ADD_ROUTE: &str = "weft.architecture.AddRoute";
const CREATE_FORMATION: &str = "weft.architecture.CreateFormation";
const REMOVE_ROUTE: &str = "weft.architecture.RemoveRoute";
const CHANGE_CONFIG: &str = "weft.architecture.ChangeConfig";
const UNMOUNT_CONFIG: &str = "weft.architecture.UnmountConfig";
const CHANGE_CONFIG_OVERRIDE: &str = "weft.architecture.ChangeConfigOverride";
const REMOVE_CONFIG_OVERRIDE: &str = "weft.architecture.RemoveConfigOverride";
const REMOVE_SCALE: &str = "weft.architecture.RemoveScale";
const REMOVE_TIER: &str = "weft.architecture.RemoveTier";

/// The path and the definitions of [`steps::run_definitions`] in account `acme` (formation
/// `site` with component `site`, assigned a workload), and a second tenant `globex` with its
/// account and scope.
struct World {
    host: InProcess,
    path: Path,
    ids: Definitions,
    /// A caller acting in `acme`'s account.
    caller: Value,
    /// The scope of `globex`'s account.
    other_scope: String,
    /// A caller acting in `globex`'s account.
    other: Value,
}

impl World {
    fn new() -> Self {
        let host = InProcess::start();
        let client = host.client();
        let path = steps::run_path(client);
        let ids = steps::run_definitions(client, &path);
        let caller = steps::path_caller(&path);
        let other_tenant = steps::create_tenant(client, "globex");
        let other_account = steps::create_account(client, &other_tenant);
        let other_scope = steps::record_account_scope(client, &other_account);
        let other = steps::account_caller(&other_tenant, &other_account, &other_scope);
        Self {
            host,
            path,
            ids,
            caller,
            other_scope,
            other,
        }
    }

    fn client(&self) -> &Client {
        self.host.client()
    }

    fn ports(&self) -> Ports {
        self.host.ports()
    }

    /// The scope of `acme`'s account.
    fn scope(&self) -> &str {
        &self.path.scope_id
    }

    /// `command` with `input` as a Deployer with `caller`: the status and the body.
    fn send(&self, caller: &Value, command: &str, input: &Value) -> (u16, Value) {
        let answer = self
            .client()
            .command(command, DEPLOYER, caller.clone(), input.clone())
            .expect("the control host answers");
        (answer.status, answer.body)
    }

    /// The outcome `command` answers to `input`; panics, naming the answer, when it has none.
    fn outcome(&self, caller: &Value, command: &str, input: &Value) -> String {
        let (status, body) = self.send(caller, command, input);
        body["outcome"]
            .as_str()
            .unwrap_or_else(|| panic!("{command} {input}: no outcome in {status} {body}"))
            .to_owned()
    }

    /// `input` answers the refusal `outcome`, and the components and links are as they were.
    fn refuses(&self, caller: &Value, command: &str, input: &Value, outcome: &str) {
        let before = topology(&self.ports());
        assert_eq!(
            self.outcome(caller, command, input),
            outcome,
            "{command} {input}"
        );
        assert_eq!(
            topology(&self.ports()),
            before,
            "{command} {input} changed a row"
        );
    }

    /// `input` answers the accepting `outcome` as `acme`'s Deployer: the body.
    fn accepts(&self, command: &str, input: &Value, outcome: &str) -> Value {
        let (status, body) = self.send(&self.caller, command, input);
        assert_eq!(
            body["outcome"],
            json!(outcome),
            "{command} {input}: {status} {body}"
        );
        body
    }

    /// A formation of `acme` named `name`: its identity.
    fn formation(&self, name: &str) -> String {
        let input = json!({"scope_id": self.scope(), "name": name, "zones": [], "parity": [], "journeys": []});
        let (status, body) = self
            .client()
            .command(
                CREATE_FORMATION,
                steps::ACCOUNT_ADMIN,
                self.caller.clone(),
                input,
            )
            .map(|a| (a.status, a.body))
            .expect("the control host answers");
        assert_eq!(body["outcome"], json!("created"), "{status} {body}");
        published(&body, "formation_id")
    }

    /// Component `name` of `acme`'s formation `formation`: its identity.
    fn component(&self, formation: &str, name: &str) -> String {
        let input = json!({"formation_id": formation, "scope_id": self.scope(), "name": name});
        published(
            &self.accepts(ADD_COMPONENT, &input, "added"),
            "component_id",
        )
    }

    /// A link of `formation` from `caller` to `target` on TCP port `port`: its identity.
    fn link(&self, formation: &str, caller: &str, target: &str, port: u16) -> String {
        let input = json!({
            "formation_id": formation,
            "scope_id": self.scope(),
            "caller_component_id": caller,
            "target_component_id": target,
            "protocol": "Tcp",
            "port": port,
        });
        published(&self.accepts(ADD_LINK, &input, "added"), "link_id")
    }

    /// Moves formation `id` to `Retired` through the storage port.
    fn retire(&self, id: &str) {
        let mut ports = self.ports();
        let key = FormationId(Uuid(id.to_owned()));
        let mut row = FormationStorage::get(&ports, &key).expect("the formation row");
        row.state = FormationState::Retired;
        FormationStorage::put(&mut ports, row);
    }

    /// The rows of `view` for `formation`, read with status 200.
    fn view(&self, view: &str, formation: &str) -> Vec<Value> {
        self.client()
            .view(view, &[("formation_id", formation)])
            .ok_body(200)["rows"]
            .as_array()
            .unwrap_or_else(|| panic!("no rows in {view}"))
            .clone()
    }
}

/// The components and links held, as text: what a refusal leaves as it was.
fn topology(ports: &Ports) -> String {
    format!(
        "{:?} {:?}",
        ComponentStorage::list(ports),
        weft_impl::links::list(ports)
    )
}

/// The member `field` of the first published event's payload.
fn published(body: &Value, field: &str) -> String {
    body["published"][0]["payload"][field]
        .as_str()
        .unwrap_or_else(|| panic!("no {field} in the published payload of {body}"))
        .to_owned()
}

fn component_id(id: &str) -> ComponentId {
    ComponentId(Uuid(id.to_owned()))
}

/// The request of `RemoveComponent`, `RemoveFromBorder` (and `AddToBorder`).
fn on_component(formation: &str, scope: &str, component: &str) -> Value {
    json!({"formation_id": formation, "scope_id": scope, "component_id": component})
}

/// The request of `RemoveLink`.
fn on_link(formation: &str, scope: &str, link: &str) -> Value {
    json!({"formation_id": formation, "scope_id": scope, "link_id": link})
}

/// The request of a command whose subject, a row of a formation, `field` names; the two config
/// changes carry an empty `data`.
fn on_subject(command: &str, formation: &str, scope: &str, field: &str, subject: &str) -> Value {
    let mut input = json!({"formation_id": formation, "scope_id": scope});
    input[field] = json!(subject);
    if command == CHANGE_CONFIG || command == CHANGE_CONFIG_OVERRIDE {
        input["data"] = json!({});
    }
    input
}

fn uuid(id: &str) -> Uuid {
    Uuid(id.to_owned())
}

/// Statement 1: a component and a link added, the link removed, then the component; each
/// removal publishes its event and its row is gone from the store and from the views.
#[test]
fn removing_a_link_and_then_its_component_publishes_each_removal_and_the_rows_are_gone() {
    let w = World::new();
    let site = w.ids.formation_id.clone();
    let api = w.component(&site, "api");
    let link = w.link(&site, &api, &w.ids.component_id, 8080);

    // While the link names it, at either end, a component stays.
    w.refuses(
        &w.caller,
        REMOVE_COMPONENT,
        &on_component(&site, w.scope(), &api),
        "linked",
    );
    w.refuses(
        &w.caller,
        REMOVE_COMPONENT,
        &on_component(&site, w.scope(), &w.ids.component_id),
        "linked-as-target",
    );

    let body = w.accepts(REMOVE_LINK, &on_link(&site, w.scope(), &link), "removed");
    assert_eq!(
        body["published"][0]["event"],
        json!("weft.architecture.LinkRemoved"),
        "{body}"
    );
    assert_eq!(
        body["published"][0]["payload"],
        json!({"link_id": link, "formation_id": site}),
        "{body}"
    );
    assert!(
        weft_impl::links::list(&w.ports())
            .iter()
            .all(|row| row.data.link_id.0 .0 != link),
        "the link row stays"
    );
    assert_eq!(
        w.view("weft.architecture.FormationLinks", &site),
        Vec::<Value>::new()
    );

    let body = w.accepts(
        REMOVE_COMPONENT,
        &on_component(&site, w.scope(), &api),
        "removed",
    );
    assert_eq!(
        body["published"][0]["event"],
        json!("weft.architecture.ComponentRemoved"),
        "{body}"
    );
    assert_eq!(
        body["published"][0]["payload"],
        json!({"component_id": api, "formation_id": site}),
        "{body}"
    );
    assert_eq!(ComponentStorage::get(&w.ports(), &component_id(&api)), None);
    let components = w.view("weft.architecture.FormationComponents", &site);
    assert!(
        components
            .iter()
            .all(|row| row["component_id"] != json!(api)),
        "{components:?}"
    );
    // Removed, it is unknown: a second removal is refused.
    w.refuses(
        &w.caller,
        REMOVE_COMPONENT,
        &on_component(&site, w.scope(), &api),
        "unknown-component",
    );
}

#[test]
fn remove_component_answers_each_refusal_in_declaration_order() {
    let w = World::new();
    let site = w.ids.formation_id.clone();
    let scope = w.scope().to_owned();
    let component = w.component(&site, "spare");
    let refuses = |caller: &Value, input: Value, outcome: &str| {
        w.refuses(caller, REMOVE_COMPONENT, &input, outcome);
    };

    refuses(
        &w.other,
        on_component(&site, &scope, &component),
        "not-callers-scope",
    );
    refuses(
        &w.caller,
        on_component(&mint(), &scope, &component),
        "no-such-formation",
    );
    refuses(
        &w.caller,
        on_component(&site, &scope, &mint()),
        "unknown-component",
    );
    refuses(
        &w.other,
        on_component(&site, &w.other_scope, &component),
        "formation-of-other-scope",
    );
    let retired = w.formation("retired");
    let of_retired = w.component(&retired, "old");
    w.retire(&retired);
    refuses(
        &w.caller,
        on_component(&retired, &scope, &of_retired),
        "retired",
    );
    let other = w.formation("other");
    let foreign = w.component(&other, "elsewhere");
    refuses(
        &w.caller,
        on_component(&site, &scope, &foreign),
        "foreign-component",
    );
    let caller = w.component(&site, "caller");
    let link = w.link(&site, &caller, &component, 9000);
    refuses(&w.caller, on_component(&site, &scope, &caller), "linked");
    refuses(
        &w.caller,
        on_component(&site, &scope, &component),
        "linked-as-target",
    );
    w.accepts(REMOVE_LINK, &on_link(&site, &scope, &link), "removed");

    // A config mount names it (MountConfig answers 501: arranged through the storage port).
    let mut ports = w.ports();
    let mount = ConfigMountId(Uuid(mint()));
    ConfigMountStorage::put(
        &mut ports,
        ConfigMountSnapshot {
            state: ConfigMountState::Declared,
            data: ConfigMountData {
                mount_id: mount.clone(),
                formation_id: FormationId(Uuid(site.clone())),
                component_id: component_id(&component),
                config_id: ConfigId(Uuid(mint())),
                kind: MountKind::Env,
                target: "APP_".to_owned(),
            },
        },
    );
    refuses(
        &w.caller,
        on_component(&site, &scope, &component),
        "mounted",
    );
    ConfigMountStorage::delete(&mut ports, &mount);

    // A scale setting names it (SetScale answers 501: arranged through the storage port).
    let setting = ScaleSettingId(Uuid(mint()));
    ScaleSettingStorage::put(
        &mut ports,
        ScaleSettingSnapshot {
            state: ScaleSettingState::Declared,
            data: ScaleSettingData {
                scale_setting_id: setting.clone(),
                formation_id: FormationId(Uuid(site.clone())),
                environment_id: EnvironmentId(Uuid(w.ids.environment_id.clone())),
                component_id: component_id(&component),
                min_replicas: 1,
                max_replicas: 2,
            },
        },
    );
    refuses(&w.caller, on_component(&site, &scope, &component), "scaled");
    ScaleSettingStorage::delete(&mut ports, &setting);

    w.accepts(
        REMOVE_COMPONENT,
        &on_component(&site, &scope, &component),
        "removed",
    );
    assert_eq!(
        ComponentStorage::get(&w.ports(), &component_id(&component)),
        None
    );
}

#[test]
fn remove_from_border_answers_each_refusal_and_takes_the_component_off_the_border() {
    let w = World::new();
    let site = w.ids.formation_id.clone();
    let scope = w.scope().to_owned();
    let gateway = w.component(&site, "gateway");
    let refuses = |caller: &Value, input: Value, outcome: &str| {
        w.refuses(caller, REMOVE_FROM_BORDER, &input, outcome);
    };

    refuses(
        &w.other,
        on_component(&site, &scope, &gateway),
        "not-callers-scope",
    );
    refuses(
        &w.caller,
        on_component(&mint(), &scope, &gateway),
        "no-such-formation",
    );
    refuses(
        &w.caller,
        on_component(&site, &scope, &mint()),
        "unknown-component",
    );
    refuses(
        &w.other,
        on_component(&site, &w.other_scope, &gateway),
        "formation-of-other-scope",
    );
    let retired = w.formation("retired");
    let of_retired = w.component(&retired, "old");
    w.retire(&retired);
    refuses(
        &w.caller,
        on_component(&retired, &scope, &of_retired),
        "retired",
    );
    let other = w.formation("other");
    let foreign = w.component(&other, "elsewhere");
    refuses(
        &w.caller,
        on_component(&site, &scope, &foreign),
        "foreign-component",
    );

    w.accepts(
        ADD_TO_BORDER,
        &on_component(&site, &scope, &gateway),
        "bordered",
    );
    let on_border = |w: &World| {
        ComponentStorage::get(&w.ports(), &component_id(&gateway))
            .expect("the component row")
            .data
            .on_border
    };
    assert!(on_border(&w));
    let body = w.accepts(
        REMOVE_FROM_BORDER,
        &on_component(&site, &scope, &gateway),
        "unbordered",
    );
    assert_eq!(
        body["published"][0]["event"],
        json!("weft.architecture.ComponentUnbordered"),
        "{body}"
    );
    assert_eq!(
        body["published"][0]["payload"],
        json!({"component_id": gateway, "formation_id": site}),
        "{body}"
    );
    assert!(!on_border(&w));
    let components = w.view("weft.architecture.FormationComponents", &site);
    let row = components
        .iter()
        .find(|row| row["component_id"] == json!(gateway))
        .unwrap_or_else(|| panic!("no gateway in {components:?}"));
    assert_eq!(row["on_border"], json!(false), "{row}");
    // Off the border, it is taken off again, unchanged.
    w.accepts(
        REMOVE_FROM_BORDER,
        &on_component(&site, &scope, &gateway),
        "unbordered",
    );
    assert!(!on_border(&w));
}

#[test]
fn remove_link_answers_each_refusal_in_declaration_order() {
    let w = World::new();
    let site = w.ids.formation_id.clone();
    let scope = w.scope().to_owned();
    let api = w.component(&site, "api");
    let link = w.link(&site, &api, &w.ids.component_id, 8080);
    let refuses = |caller: &Value, input: Value, outcome: &str| {
        w.refuses(caller, REMOVE_LINK, &input, outcome);
    };

    refuses(&w.other, on_link(&site, &scope, &link), "not-callers-scope");
    // The link's own row answers ahead of the formation the request names (cloudspec 6f71abf):
    // a missing formation is reached only by a link whose formation row is gone.
    refuses(&w.caller, on_link(&mint(), &scope, &link), "foreign-link");
    let gone = w.formation("gone");
    let e = w.component(&gone, "e");
    let f = w.component(&gone, "f");
    let of_gone = w.link(&gone, &e, &f, 80);
    FormationStorage::delete(&mut w.ports(), &FormationId(Uuid(gone.clone())));
    refuses(
        &w.caller,
        on_link(&gone, &scope, &of_gone),
        "no-such-formation",
    );
    refuses(&w.caller, on_link(&site, &scope, &mint()), "unknown-link");
    refuses(
        &w.other,
        on_link(&site, &w.other_scope, &link),
        "formation-of-other-scope",
    );
    let retired = w.formation("retired");
    let a = w.component(&retired, "a");
    let b = w.component(&retired, "b");
    let of_retired = w.link(&retired, &a, &b, 80);
    w.retire(&retired);
    refuses(&w.caller, on_link(&retired, &scope, &of_retired), "retired");
    let other = w.formation("other");
    let c = w.component(&other, "c");
    let d = w.component(&other, "d");
    let foreign = w.link(&other, &c, &d, 80);
    refuses(&w.caller, on_link(&site, &scope, &foreign), "foreign-link");

    w.accepts(REMOVE_LINK, &on_link(&site, &scope, &link), "removed");
    // Removed, it is unknown; the link of the other formation stays.
    refuses(&w.caller, on_link(&site, &scope, &link), "unknown-link");
    let held: Vec<String> = weft_impl::links::list(&w.ports())
        .into_iter()
        .map(|row| row.data.link_id.0 .0)
        .collect();
    assert!(held.contains(&foreign) && !held.contains(&link), "{held:?}");
}

/// cloudspec 6f71abf (`story:cloudspec-pin-6f71abf`): a subject no row carries has one answer,
/// its `unknown-<x>`, ahead of every row guard, also when the formation the request names is
/// missing. `RemoveConfig` and `ChangeScale` are not here: weft answers both with the unmet
/// obligation (501).
#[test]
fn an_unknown_subject_answers_its_unknown_outcome_before_a_missing_formation() {
    let w = World::new();
    let scope = w.scope().to_owned();
    for (command, field, outcome) in [
        (REMOVE_COMPONENT, "component_id", "unknown-component"),
        (REMOVE_FROM_BORDER, "component_id", "unknown-component"),
        (REMOVE_LINK, "link_id", "unknown-link"),
        (REMOVE_ROUTE, "route_id", "unknown-route"),
        (CHANGE_CONFIG, "config_id", "unknown-config"),
        (UNMOUNT_CONFIG, "mount_id", "unknown-mount"),
        (CHANGE_CONFIG_OVERRIDE, "override_id", "unknown-override"),
        (REMOVE_CONFIG_OVERRIDE, "override_id", "unknown-override"),
        (REMOVE_SCALE, "scale_setting_id", "unknown-scale-setting"),
        (REMOVE_TIER, "tier_id", "unknown-tier"),
    ] {
        let input = on_subject(command, &mint(), &scope, field, &mint());
        w.refuses(&w.caller, command, &input, outcome);
    }
    // weft-edge accepts `RemoveEndpoint` and is reached by no network (`ess/components.yaml`), so
    // its generated behaviour is asked in process, with the caller acting in the scope.
    let ports = w.ports();
    ports.set_caller(CallerAttributes {
        scope_id: Some(scope.clone()),
        ..CallerAttributes::default()
    });
    let outcome = Generated::new(ports).remove_endpoint(RemoveEndpoint {
        scope_id: ScopeId(uuid(&scope)),
        endpoint_id: EndpointId(uuid(&mint())),
    });
    assert!(
        matches!(outcome, Ok(RemoveEndpointOutcome::UnknownEndpoint { .. })),
        "{outcome:?}"
    );
}

/// cloudspec 6f71abf: a subject of another formation answers from its own row, `foreign-<x>`,
/// ahead of the formation the request names, which here is missing, and the row stays.
/// `RemoveComponent` and `RemoveFromBorder` read the component as a row set (ESS admits no
/// `when_subject` beside one, ESS-COMMAND-009), and under ESS's one precedence rule a row-set
/// refusal answers after the `exists: false` of the formation (step 4): they answer
/// `no-such-formation`, and `foreign-component` once the formation is there.
#[test]
fn a_subject_of_another_formation_answers_from_its_own_row_before_a_missing_formation() {
    let w = World::new();
    let scope = w.scope().to_owned();
    let other = w.formation("other");
    let of_other = FormationId(uuid(&other));
    let component = w.component(&other, "c");
    let target = w.component(&other, "d");
    let link = w.link(&other, &component, &target, 80);
    let environment = EnvironmentId(uuid(&w.ids.environment_id));

    // The rows no command of weft writes (their creating commands answer 501), arranged through
    // the storage port in the other formation.
    let mut ports = w.ports();
    let (route, config, mount, override_id, setting, tier) =
        (mint(), mint(), mint(), mint(), mint(), mint());
    RouteStorage::put(
        &mut ports,
        RouteSnapshot {
            state: RouteState::Declared,
            data: RouteData {
                route_id: RouteId(uuid(&route)),
                formation_id: of_other.clone(),
                endpoint_id: EndpointId(uuid(&mint())),
                path: "/".to_owned(),
                component_id: component_id(&component),
                port: Port(8080),
            },
        },
    );
    ConfigStorage::put(
        &mut ports,
        ConfigSnapshot {
            state: ConfigState::Declared,
            data: ConfigData {
                config_id: ConfigId(uuid(&config)),
                formation_id: of_other.clone(),
                name: ConfigName("app".to_owned()),
                data: std::collections::BTreeMap::new(),
            },
        },
    );
    ConfigMountStorage::put(
        &mut ports,
        ConfigMountSnapshot {
            state: ConfigMountState::Declared,
            data: ConfigMountData {
                mount_id: ConfigMountId(uuid(&mount)),
                formation_id: of_other.clone(),
                component_id: component_id(&component),
                config_id: ConfigId(uuid(&config)),
                kind: MountKind::Env,
                target: "APP_".to_owned(),
            },
        },
    );
    ConfigOverrideStorage::put(
        &mut ports,
        ConfigOverrideSnapshot {
            state: ConfigOverrideState::Declared,
            data: ConfigOverrideData {
                override_id: ConfigOverrideId(uuid(&override_id)),
                formation_id: of_other.clone(),
                config_id: ConfigId(uuid(&config)),
                environment_id: environment.clone(),
                data: std::collections::BTreeMap::new(),
            },
        },
    );
    ScaleSettingStorage::put(
        &mut ports,
        ScaleSettingSnapshot {
            state: ScaleSettingState::Declared,
            data: ScaleSettingData {
                scale_setting_id: ScaleSettingId(uuid(&setting)),
                formation_id: of_other.clone(),
                environment_id: environment,
                component_id: component_id(&component),
                min_replicas: 1,
                max_replicas: 2,
            },
        },
    );
    TierStorage::put(
        &mut ports,
        TierSnapshot {
            state: TierState::Declared,
            data: TierData {
                tier_id: TierId(uuid(&tier)),
                formation_id: of_other,
                name: TierName("edge".to_owned()),
                summary: String::new(),
                rank: 1,
                reaches: None,
            },
        },
    );

    let missing = mint();
    for (command, field, subject, outcome) in [
        (REMOVE_LINK, "link_id", &link, "foreign-link"),
        (REMOVE_ROUTE, "route_id", &route, "foreign-route"),
        (CHANGE_CONFIG, "config_id", &config, "foreign-config"),
        (UNMOUNT_CONFIG, "mount_id", &mount, "foreign-mount"),
        (
            CHANGE_CONFIG_OVERRIDE,
            "override_id",
            &override_id,
            "foreign-override",
        ),
        (
            REMOVE_CONFIG_OVERRIDE,
            "override_id",
            &override_id,
            "foreign-override",
        ),
        (
            REMOVE_SCALE,
            "scale_setting_id",
            &setting,
            "foreign-scale-setting",
        ),
        (REMOVE_TIER, "tier_id", &tier, "foreign-tier"),
        (
            REMOVE_COMPONENT,
            "component_id",
            &component,
            "no-such-formation",
        ),
        (
            REMOVE_FROM_BORDER,
            "component_id",
            &component,
            "no-such-formation",
        ),
    ] {
        let input = on_subject(command, &missing, &scope, field, subject);
        w.refuses(&w.caller, command, &input, outcome);
    }
    let site = w.ids.formation_id.clone();
    for command in [REMOVE_COMPONENT, REMOVE_FROM_BORDER] {
        let input = on_subject(command, &site, &scope, "component_id", &component);
        w.refuses(&w.caller, command, &input, "foreign-component");
    }

    let ports = w.ports();
    assert!(RouteStorage::get(&ports, &RouteId(uuid(&route))).is_some());
    assert!(ConfigStorage::get(&ports, &ConfigId(uuid(&config))).is_some());
    assert!(ConfigMountStorage::get(&ports, &ConfigMountId(uuid(&mount))).is_some());
    assert!(ConfigOverrideStorage::get(&ports, &ConfigOverrideId(uuid(&override_id))).is_some());
    assert!(ScaleSettingStorage::get(&ports, &ScaleSettingId(uuid(&setting))).is_some());
    assert!(TierStorage::get(&ports, &TierId(uuid(&tier))).is_some());
}

/// Statement 2: each of the three views answers 200 with the rows of the formation it names,
/// and none of another formation.
#[test]
fn the_formation_views_answer_the_rows_of_their_formation() {
    let w = World::new();
    let site = w.ids.formation_id.clone();
    let api = w.component(&site, "api");
    let link = w.link(&site, &api, &w.ids.component_id, 8080);
    let other = w.formation("other");
    let c = w.component(&other, "c");
    let d = w.component(&other, "d");
    w.link(&other, &c, &d, 80);

    // FormationLinks: the link with both ends by name; its absent `to_port` is not on the wire.
    assert_eq!(
        w.view("weft.architecture.FormationLinks", &site),
        vec![json!({
            "link_id": link,
            "formation_id": site,
            "caller_component_id": api,
            "caller_name": "api",
            "target_component_id": w.ids.component_id,
            "target_name": "site",
            "protocol": "Tcp",
            "port": 8080,
        })]
    );

    // FormationWorkloads: the definitions' assignment of the workload to component `site`.
    let workloads = w.view("weft.architecture.FormationWorkloads", &site);
    assert_eq!(workloads.len(), 1, "{workloads:?}");
    let row = &workloads[0];
    assert_eq!(
        (
            row["formation_id"].clone(),
            row["formation_revision_id"].clone(),
            row["environment_id"].clone(),
            row["component_id"].clone(),
            row["component"].clone(),
            row["workload_id"].clone(),
        ),
        (
            json!(site),
            json!(w.ids.revision_id),
            json!(w.ids.environment_id),
            json!(w.ids.component_id),
            json!("site"),
            json!(w.ids.workload_id),
        ),
        "{row}"
    );
    assert!(row["component_workload_id"].is_string(), "{row}");
    assert_eq!(
        w.view("weft.architecture.FormationWorkloads", &other),
        Vec::<Value>::new()
    );

    // FormationBorder: weft stores no route (AddRoute answers 501), so no formation has a row.
    assert_eq!(
        w.view("weft.architecture.FormationBorder", &site),
        Vec::<Value>::new()
    );
}

/// The premise of the `routed` refusals left unwired: no route can be stored, because
/// `AddRoute` answers 501. When it answers otherwise, `RemoveComponent` and `RemoveFromBorder`
/// read the stored routes (`routed`), and this test changes with them.
#[test]
fn the_routed_refusals_wait_for_add_route() {
    let w = World::new();
    let site = w.ids.formation_id.clone();
    let input = json!({
        "formation_id": site,
        "endpoint_id": mint(),
        "path": "/",
        "component_id": w.ids.component_id,
        "port": 8080,
    });
    let (status, body) = w.send(&w.caller, ADD_ROUTE, &input);
    assert_eq!(status, 501, "{body}");
}
