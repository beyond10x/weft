//! The groups of a formation (`story:architecture-groups`): `weft.architecture.CreateGroup` and
//! `weft.architecture.RemoveGroup` (`ess/cloud/9-composition/architecture.yaml`) against a
//! control host in this process, each refusal in the guard order of `AddComponent`. A refusal
//! writes no row; the storage port arranges what no command reaches (a retired formation).

use serde_json::{json, Value};
use weft_client::Expect;
use weft_impl::behaviour::{FormationStorage, GroupStorage};
use weft_impl::context::mint;
use weft_impl::Ports;
use weft_testkit::in_process::InProcess;
use weft_testkit::steps::{self, Path};
use weft_types::primitives::Uuid;
use weft_types::shared::{FormationId, GroupId};

const CREATE_FORMATION: &str = "weft.architecture.CreateFormation";
const CREATE_GROUP: &str = "weft.architecture.CreateGroup";
const REMOVE_GROUP: &str = "weft.architecture.RemoveGroup";
const FORMATION_GROUPS: &str = "weft.architecture.FormationGroups";

/// Tenant `acme` with its account and scope (the operator and tenant path), its formation `site`,
/// and a second tenant `globex` with its account and scope.
struct World {
    host: InProcess,
    path: Path,
    /// A caller acting in `acme`'s account.
    caller: Value,
    /// `acme`'s formation `site`.
    site: String,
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
        let caller = steps::path_caller(&path);
        let site = steps::create_formation(client, &caller, &path.scope_id);
        let other_tenant = steps::create_tenant(client, "globex");
        let other_account = steps::create_account(client, &other_tenant);
        let other_scope = steps::record_account_scope(client, &other_account);
        let other = steps::account_caller(&other_tenant, &other_account, &other_scope);
        Self {
            host,
            path,
            caller,
            site,
            other_scope,
            other,
        }
    }

    fn scope(&self) -> &str {
        &self.path.scope_id
    }

    fn ports(&self) -> Ports {
        self.host.ports()
    }

    /// The answer's body to `command` with `input`, sent as a Deployer with `caller`.
    fn send(&self, caller: &Value, command: &str, input: &Value) -> Value {
        let answer = self
            .host
            .client()
            .command(command, steps::DEPLOYER, caller.clone(), input.clone())
            .expect("the control host answers");
        assert!(
            answer.body["outcome"].is_string(),
            "{command} {input}: no outcome in {} {}",
            answer.status,
            answer.body
        );
        answer.body
    }

    /// `input` of `command` answers the refusal `outcome` naming `error`, and the group rows
    /// stay as they were.
    fn refuses(&self, caller: &Value, command: &str, input: &Value, outcome: &str, error: &str) {
        let before = format!("{:?}", GroupStorage::list(&self.ports()));
        let body = self.send(caller, command, input);
        assert_eq!(body["outcome"], json!(outcome), "{command} {input}: {body}");
        assert!(
            body.to_string().contains(error),
            "{command} {input}: no {error} in {body}"
        );
        assert_eq!(
            format!("{:?}", GroupStorage::list(&self.ports())),
            before,
            "{command} {input} changed a group row"
        );
    }

    /// A formation of `acme` named `name`: its identity.
    fn formation(&self, name: &str) -> String {
        let input = json!({"scope_id": self.scope(), "name": name, "zones": [], "parity": [], "journeys": []});
        let body = self
            .host
            .client()
            .command(
                CREATE_FORMATION,
                steps::ACCOUNT_ADMIN,
                self.caller.clone(),
                input,
            )
            .ok_body(202);
        assert_eq!(body["outcome"], json!("created"), "{body}");
        published(&body, "formation_id")
    }

    /// Moves formation `id` to `Retired` through the storage port.
    fn retire_formation(&self, id: &str) {
        let mut ports = self.ports();
        let key = FormationId(Uuid(id.to_owned()));
        let mut row = FormationStorage::get(&ports, &key).expect("the formation row");
        row.state = weft_types::architecture::FormationState::Retired;
        FormationStorage::put(&mut ports, row);
    }

    /// `CreateGroup` of group `name` in `acme`'s formation `formation`, accepted: the group's
    /// identity.
    fn group(&self, formation: &str, name: &str) -> String {
        let body = self.send(
            &self.caller,
            CREATE_GROUP,
            &create(formation, self.scope(), name),
        );
        assert_eq!(body["outcome"], json!("created"), "{body}");
        published(&body, "group_id")
    }

    /// The rows of `FormationGroups` of `formation`.
    fn groups(&self, formation: &str) -> Vec<Value> {
        self.host
            .client()
            .view(FORMATION_GROUPS, &[("formation_id", formation)])
            .ok_body(200)["rows"]
            .as_array()
            .expect("rows")
            .clone()
    }
}

/// The member `field` of the first published event's payload.
fn published(body: &Value, field: &str) -> String {
    body["published"][0]["payload"][field]
        .as_str()
        .unwrap_or_else(|| panic!("no {field} in the published payload of {body}"))
        .to_owned()
}

/// The input of `CreateGroup`: group `name` in `formation`, acting in `scope`, at the top.
fn create(formation: &str, scope: &str, name: &str) -> Value {
    json!({"formation_id": formation, "scope_id": scope, "name": name, "summary": "the shop's backend"})
}

/// The input of `CreateGroup`: group `name` in `formation`, acting in `scope`, inside the part
/// `parent`.
fn create_in(formation: &str, scope: &str, name: &str, parent: &str) -> Value {
    json!({"formation_id": formation, "scope_id": scope, "name": name, "summary": "the shop's backend", "parent": parent})
}

/// The input of `RemoveGroup`.
fn remove(formation: &str, scope: &str, group: &str) -> Value {
    json!({"formation_id": formation, "scope_id": scope, "group_id": group})
}

/// Acceptance 1: a group created reads back with the values sent (its parent the formation's
/// scope, named by the account, cloudspec 3f39b49); a second of the same name in the same
/// formation is refused `name-taken`, and in another formation the name is free.
#[test]
fn create_group_reads_back_and_a_second_of_the_same_name_is_name_taken() {
    let w = World::new();
    let scope_name = w.path.account_id.clone();
    let body = w.send(
        &w.caller,
        CREATE_GROUP,
        &create_in(&w.site, w.scope(), "backend", &scope_name),
    );
    assert_eq!(body["outcome"], json!("created-in-scope"), "{body}");
    let event = &body["published"][0];
    assert_eq!(
        event["event"],
        json!("weft.architecture.GroupCreated"),
        "{body}"
    );
    assert_eq!(
        (
            event["payload"]["formation_id"].clone(),
            event["payload"]["name"].clone()
        ),
        (json!(w.site), json!("backend")),
        "{body}"
    );
    let id = published(&body, "group_id");

    let groups = w.groups(&w.site);
    assert_eq!(groups.len(), 1, "{groups:?}");
    assert_eq!(
        groups[0],
        json!({"group_id": id, "formation_id": w.site, "name": "backend", "summary": "the shop's backend", "parent": scope_name}),
    );
    let row = GroupStorage::get(&w.ports(), &GroupId(Uuid(id.clone()))).expect("the group row");
    assert_eq!(row.data.name.0, "backend");

    w.refuses(
        &w.caller,
        CREATE_GROUP,
        &create(&w.site, w.scope(), "backend"),
        "name-taken",
        "GroupNameTaken",
    );
    assert_eq!(w.groups(&w.site).len(), 1);

    let other = w.formation("other");
    w.group(&other, "backend");
    assert_eq!(w.groups(&other).len(), 1);
}

/// Outcome 3: every refusal of `CreateGroup`, in the guard order of `AddComponent`, and no row
/// written.
#[test]
fn create_group_answers_each_guard_in_declaration_order() {
    let w = World::new();
    let refuses = |caller: &Value, input: Value, outcome: &str, error: &str| {
        w.refuses(caller, CREATE_GROUP, &input, outcome, error);
    };

    // not-callers-scope: globex's caller names acme's scope.
    refuses(
        &w.other,
        create(&w.site, w.scope(), "a"),
        "not-callers-scope",
        "NoSuchFormation",
    );
    refuses(
        &w.caller,
        create(&mint(), w.scope(), "a"),
        "no-such-formation",
        "NoSuchFormation",
    );
    // formation-of-other-scope: globex's caller in its own scope, on acme's formation.
    refuses(
        &w.other,
        create(&w.site, &w.other_scope, "a"),
        "formation-of-other-scope",
        "NoSuchFormation",
    );
    let retired = w.formation("retired");
    w.retire_formation(&retired);
    refuses(
        &w.caller,
        create(&retired, w.scope(), "a"),
        "retired",
        "FormationStateConflict",
    );
    // The formation's state is read before the names: a retired formation answers `retired`
    // for a name it holds.
    let held = w.formation("held");
    w.group(&held, "a");
    w.retire_formation(&held);
    refuses(
        &w.caller,
        create(&held, w.scope(), "a"),
        "retired",
        "FormationStateConflict",
    );
}

/// Acceptance 2: a group removed answers `GroupRemoved`, its row is gone and no view lists it;
/// the other group of the formation stays.
#[test]
fn remove_group_emits_group_removed_and_the_row_is_gone() {
    let w = World::new();
    let backend = w.group(&w.site, "backend");
    let frontend = w.group(&w.site, "frontend");

    let body = w.send(
        &w.caller,
        REMOVE_GROUP,
        &remove(&w.site, w.scope(), &backend),
    );
    assert_eq!(body["outcome"], json!("removed"), "{body}");
    let event = &body["published"][0];
    assert_eq!(
        event["event"],
        json!("weft.architecture.GroupRemoved"),
        "{body}"
    );
    assert_eq!(
        event["payload"],
        json!({"group_id": backend, "formation_id": w.site}),
        "{body}"
    );

    assert_eq!(
        GroupStorage::get(&w.ports(), &GroupId(Uuid(backend.clone()))),
        None
    );
    let groups = w.groups(&w.site);
    assert_eq!(groups.len(), 1, "{groups:?}");
    assert_eq!(groups[0]["group_id"], json!(frontend));

    // The name is free again, and the group removed is unknown.
    w.group(&w.site, "backend");
    w.refuses(
        &w.caller,
        REMOVE_GROUP,
        &remove(&w.site, w.scope(), &backend),
        "unknown-group",
        "NoSuchGroup",
    );
}

/// Acceptance 2 and outcome 3: every refusal of `RemoveGroup` in declaration order, and no row
/// deleted. cloudspec 3f39b49 removed `no-such-group` and declares `unknown-group` before
/// `no-such-formation`, so a missing group answers before a missing formation.
#[test]
fn remove_group_answers_each_guard_in_declaration_order() {
    let w = World::new();
    let refuses = |caller: &Value, input: Value, outcome: &str, error: &str| {
        w.refuses(caller, REMOVE_GROUP, &input, outcome, error);
    };
    let group = w.group(&w.site, "backend");

    refuses(
        &w.other,
        remove(&w.site, w.scope(), &group),
        "not-callers-scope",
        "NoSuchFormation",
    );
    // A missing group answers before a missing formation.
    refuses(
        &w.caller,
        remove(&mint(), w.scope(), &mint()),
        "unknown-group",
        "NoSuchGroup",
    );
    refuses(
        &w.caller,
        remove(&mint(), w.scope(), &group),
        "no-such-formation",
        "NoSuchFormation",
    );
    refuses(
        &w.caller,
        remove(&w.site, w.scope(), &mint()),
        "unknown-group",
        "NoSuchGroup",
    );
    // formation-of-other-scope: globex's caller in its own scope, on acme's formation and group;
    // a missing group answers before the formation's scope.
    refuses(
        &w.other,
        remove(&w.site, &w.other_scope, &mint()),
        "unknown-group",
        "NoSuchGroup",
    );
    refuses(
        &w.other,
        remove(&w.site, &w.other_scope, &group),
        "formation-of-other-scope",
        "NoSuchFormation",
    );
    let retired = w.formation("retired");
    let retired_group = w.group(&retired, "backend");
    w.retire_formation(&retired);
    refuses(
        &w.caller,
        remove(&retired, w.scope(), &retired_group),
        "retired",
        "FormationStateConflict",
    );
    // foreign-group: a group of another formation of the same scope.
    let other = w.formation("other");
    refuses(
        &w.caller,
        remove(&other, w.scope(), &group),
        "foreign-group",
        "NoSuchGroup",
    );
    // The formation's state is read before the group's formation.
    refuses(
        &w.caller,
        remove(&retired, w.scope(), &group),
        "retired",
        "FormationStateConflict",
    );
    assert!(
        GroupStorage::get(&w.ports(), &GroupId(Uuid(group))).is_some(),
        "a refusal deleted the group"
    );
}

/// cloudspec 3f39b49, GroupParentNotAdmitted: a group sits at the top (no parent, `created`), in
/// a group of its formation (`created-in-group`) or in the formation's scope, named by the
/// account (`created-in-scope`); a parent that names the group itself is refused `parent-itself`,
/// and any other name, a group of another formation among them, `unknown-parent`. No refusal
/// writes a row.
#[test]
fn create_group_admits_a_parent_of_its_formation_or_its_scope() {
    let w = World::new();
    let scope_name = w.path.account_id.clone();
    let refused = "GroupParentNotAdmitted";

    let top = w.send(&w.caller, CREATE_GROUP, &create(&w.site, w.scope(), "shop"));
    assert_eq!(top["outcome"], json!("created"), "{top}");
    let inner = w.send(
        &w.caller,
        CREATE_GROUP,
        &create_in(&w.site, w.scope(), "cart", "shop"),
    );
    assert_eq!(inner["outcome"], json!("created-in-group"), "{inner}");
    let in_scope = w.send(
        &w.caller,
        CREATE_GROUP,
        &create_in(&w.site, w.scope(), "ops", &scope_name),
    );
    assert_eq!(in_scope["outcome"], json!("created-in-scope"), "{in_scope}");
    let parents: Vec<(Value, Value)> = w
        .groups(&w.site)
        .into_iter()
        .map(|row| (row["name"].clone(), row["parent"].clone()))
        .collect();
    assert!(
        parents.contains(&(json!("cart"), json!("shop")))
            && parents.contains(&(json!("ops"), json!(scope_name))),
        "{parents:?}"
    );

    w.refuses(
        &w.caller,
        CREATE_GROUP,
        &create_in(&w.site, w.scope(), "loop", "loop"),
        "parent-itself",
        refused,
    );
    w.refuses(
        &w.caller,
        CREATE_GROUP,
        &create_in(&w.site, w.scope(), "lost", "nowhere"),
        "unknown-parent",
        refused,
    );
    let other = w.formation("other");
    w.group(&other, "elsewhere");
    w.refuses(
        &w.caller,
        CREATE_GROUP,
        &create_in(&w.site, w.scope(), "lost", "elsewhere"),
        "unknown-parent",
        refused,
    );
    w.refuses(
        &w.caller,
        CREATE_GROUP,
        &create_in(&w.site, w.scope(), "lost", "site"),
        "unknown-parent",
        refused,
    );
}

/// cloudspec 3f39b49: `parent-itself` is an input refusal, after `not-callers-scope` and before
/// the formation is read; `unknown-parent` is the last branch, after `retired` and `name-taken`.
#[test]
fn create_group_reads_the_parent_in_contract_order() {
    let w = World::new();
    let refuses = |caller: &Value, input: Value, outcome: &str, error: &str| {
        w.refuses(caller, CREATE_GROUP, &input, outcome, error);
    };

    refuses(
        &w.other,
        create_in(&w.site, w.scope(), "a", "a"),
        "not-callers-scope",
        "NoSuchFormation",
    );
    refuses(
        &w.caller,
        create_in(&mint(), w.scope(), "a", "a"),
        "parent-itself",
        "GroupParentNotAdmitted",
    );
    w.group(&w.site, "taken");
    refuses(
        &w.caller,
        create_in(&w.site, w.scope(), "taken", "nowhere"),
        "name-taken",
        "GroupNameTaken",
    );
    let retired = w.formation("retired");
    w.retire_formation(&retired);
    refuses(
        &w.caller,
        create_in(&retired, w.scope(), "b", "nowhere"),
        "retired",
        "FormationStateConflict",
    );
}

/// cloudspec 3f39b49, GroupHoldsGroups: a group that another group of its formation names as its
/// parent is not removed; once the inner group is removed, it is. A group of another formation
/// with that parent name holds nothing, and a group of another formation answers
/// `foreign-group` before what it holds is read.
#[test]
fn remove_group_refuses_a_group_that_holds_groups() {
    let w = World::new();
    let outer = w.group(&w.site, "outer");
    let inner_body = w.send(
        &w.caller,
        CREATE_GROUP,
        &create_in(&w.site, w.scope(), "inner", "outer"),
    );
    assert_eq!(
        inner_body["outcome"],
        json!("created-in-group"),
        "{inner_body}"
    );
    let inner = published(&inner_body, "group_id");
    let other = w.formation("other");
    w.group(&other, "outer");
    let namesake = w.send(
        &w.caller,
        CREATE_GROUP,
        &create_in(&other, w.scope(), "beside", "outer"),
    );
    assert_eq!(namesake["outcome"], json!("created-in-group"), "{namesake}");

    w.refuses(
        &w.caller,
        REMOVE_GROUP,
        &remove(&other, w.scope(), &outer),
        "foreign-group",
        "NoSuchGroup",
    );
    w.refuses(
        &w.caller,
        REMOVE_GROUP,
        &remove(&w.site, w.scope(), &outer),
        "holds-groups",
        "GroupHoldsGroups",
    );

    let removed = w.send(&w.caller, REMOVE_GROUP, &remove(&w.site, w.scope(), &inner));
    assert_eq!(removed["outcome"], json!("removed"), "{removed}");
    let removed = w.send(&w.caller, REMOVE_GROUP, &remove(&w.site, w.scope(), &outer));
    assert_eq!(removed["outcome"], json!("removed"), "{removed}");
    assert!(w.groups(&w.site).is_empty());
}
