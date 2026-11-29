//! The record of a refused level step (`cloudspec-step-refusal/1`, cloudspec a910c53,
//! `story:step-refusal-record`, cloudspec's `docs/layers/runtime-ports.md` § Level steps): one JSON
//! line a runtime writes once at start, on standard error, for each level step it does not run.
//!
//! The schema is cloudspec's `crates/cloudspec/format/step-refusal.schema.json`, copied to
//! `tests/fixtures/cloudspec-format/` with its lock `format.lock` (`commit <CLOUDSPEC_REV>`, then
//! `<sha256> <file>`). No JSON Schema validator is linked, as in cloudspec's own tests: [`errors`]
//! reads the schema and applies every keyword it uses (`type: object`, `required`, `properties`
//! with `additionalProperties: false`, `const`, `type: string`, `minLength`, `pattern`), each
//! `pattern` through the matcher [`matcher`] names for exactly that pattern text. A keyword or a
//! pattern the check does not know fails [`the_check_knows_every_keyword_and_pattern_of_the_schema`],
//! so a new schema cannot pass a check that ignores part of it.

use std::path::PathBuf;

use serde_json::Value;

/// The schema fixture's directory.
fn dir() -> PathBuf {
    weft_testkit::repo_root().join("tests/fixtures/cloudspec-format")
}

/// The schema of `cloudspec-step-refusal/1`.
pub(crate) fn schema() -> Value {
    let path = dir().join("step-refusal.schema.json");
    let text = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_slice(&text).expect("the schema is JSON")
}

/// `^[a-z][a-z0-9]*(-[a-z0-9]+)*$`: words of lower case letters and digits joined by `sep`, the
/// first starting with a letter.
fn is_joined(text: &str, sep: char) -> bool {
    let word = |part: &str| {
        !part.is_empty()
            && part
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
    };
    text.starts_with(|c: char| c.is_ascii_lowercase()) && text.split(sep).all(word)
}

/// `^[a-z][a-z0-9_]*(\.[a-z][a-z0-9_]*)*\.[A-Z][A-Za-z0-9]*$`: a qualified name, lower case
/// segments and a last segment starting upper case.
fn is_qualified(text: &str) -> bool {
    let Some((prefix, last)) = text.rsplit_once('.') else {
        return false;
    };
    let segment = |part: &str| {
        part.starts_with(|c: char| c.is_ascii_lowercase())
            && part
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    };
    prefix.split('.').all(segment)
        && last.starts_with(|c: char| c.is_ascii_uppercase())
        && last.chars().all(|c| c.is_ascii_alphanumeric())
}

/// `^P([0-9]+D)?(T([0-9]+H)?([0-9]+M)?([0-9]+(\.[0-9]+)?S)?)?$`: an ISO 8601 duration of days,
/// hours, minutes and seconds, each part optional and in that order.
fn is_duration(text: &str) -> bool {
    /// Takes `<digits><unit>` from the front of `rest`, when it is there; `fraction` allows
    /// `<digits>.<digits>` before the unit.
    fn part(rest: &str, unit: char, fraction: bool) -> Option<&str> {
        let end = rest.find(unit)?;
        let number = &rest[..end];
        let digits = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
        let ok = match number.split_once('.') {
            Some((whole, frac)) => fraction && digits(whole) && digits(frac),
            None => digits(number),
        };
        ok.then(|| &rest[end + 1..])
    }
    let Some(mut rest) = text.strip_prefix('P') else {
        return false;
    };
    if let Some(after) = part(rest, 'D', false) {
        rest = after;
    }
    if let Some(time) = rest.strip_prefix('T') {
        rest = time;
        for (unit, fraction) in [('H', false), ('M', false), ('S', true)] {
            if let Some(after) = part(rest, unit, fraction) {
                rest = after;
            }
        }
    }
    rest.is_empty()
}

/// The matcher of a `pattern` of the schema, for exactly the pattern texts it implements.
fn matcher(pattern: &str) -> Option<fn(&str) -> bool> {
    match pattern {
        "^[a-z][a-z0-9]*(-[a-z0-9]+)*$" => Some(|s| is_joined(s, '-')),
        "^[a-z][a-z0-9]*(_[a-z0-9]+)*$" => Some(|s| is_joined(s, '_')),
        "^[a-z][a-z0-9_]*(\\.[a-z][a-z0-9_]*)*\\.[A-Z][A-Za-z0-9]*$" => Some(is_qualified),
        "^P([0-9]+D)?(T([0-9]+H)?([0-9]+M)?([0-9]+(\\.[0-9]+)?S)?)?$" => Some(is_duration),
        _ => None,
    }
}

/// The keywords of a property that [`errors`] applies.
const PROPERTY_KEYWORDS: [&str; 5] = ["const", "type", "minLength", "pattern", "description"];

/// The keywords of the schema itself that [`errors`] applies or that carry no rule.
const SCHEMA_KEYWORDS: [&str; 7] = [
    "$schema",
    "title",
    "description",
    "type",
    "required",
    "additionalProperties",
    "properties",
];

/// What `schema` refuses in `record`, one entry per refusal; empty when the record validates.
pub(crate) fn errors(schema: &Value, record: &Value) -> Vec<String> {
    let Some(object) = record.as_object() else {
        return vec!["the record is not an object".into()];
    };
    let properties = schema["properties"].as_object().expect("properties");
    let mut out = Vec::new();
    for key in schema["required"].as_array().expect("required") {
        let key = key.as_str().expect("a required key is a string");
        if !object.contains_key(key) {
            out.push(format!("{key}: required and missing"));
        }
    }
    for (key, value) in object {
        let Some(rule) = properties.get(key) else {
            if schema["additionalProperties"] == Value::Bool(false) {
                out.push(format!("{key}: not a property of the schema"));
            }
            continue;
        };
        if let Some(constant) = rule.get("const") {
            if value != constant {
                out.push(format!("{key}: {value} is not {constant}"));
            }
            continue;
        }
        if rule["type"] == "string" {
            let Some(text) = value.as_str() else {
                out.push(format!("{key}: {value} is not a string"));
                continue;
            };
            if let Some(min) = rule["minLength"].as_u64() {
                if (text.chars().count() as u64) < min {
                    out.push(format!("{key}: {text:?} is shorter than {min}"));
                }
            }
            if let Some(pattern) = rule["pattern"].as_str() {
                match matcher(pattern) {
                    Some(matches) if matches(text) => {}
                    Some(_) => out.push(format!("{key}: {text:?} does not match {pattern}")),
                    None => out.push(format!("{key}: no matcher for the pattern {pattern}")),
                }
            }
        }
    }
    out
}

/// The schema uses only keywords [`errors`] applies, and each of its patterns has a matcher: a
/// schema that grows a rule the check does not apply fails here, not silently.
#[test]
fn the_check_knows_every_keyword_and_pattern_of_the_schema() {
    let schema = schema();
    assert_eq!(schema["title"], "cloudspec-step-refusal/1");
    assert_eq!(schema["type"], "object");
    assert_eq!(schema["additionalProperties"], Value::Bool(false));
    for key in schema.as_object().expect("an object").keys() {
        assert!(
            SCHEMA_KEYWORDS.contains(&key.as_str()),
            "schema keyword {key}"
        );
    }
    let properties = schema["properties"].as_object().expect("properties");
    let required: Vec<&str> = schema["required"]
        .as_array()
        .expect("required")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    let mut names: Vec<&str> = properties.keys().map(String::as_str).collect();
    let mut sorted_required = required.clone();
    names.sort_unstable();
    sorted_required.sort_unstable();
    assert_eq!(names, sorted_required, "every property is required");
    for (name, rule) in properties {
        for keyword in rule.as_object().expect("a property is an object").keys() {
            assert!(
                PROPERTY_KEYWORDS.contains(&keyword.as_str()),
                "{name}: keyword {keyword}"
            );
        }
        assert!(
            rule.get("const").is_some() || rule["type"] == "string",
            "{name}: neither const nor a string"
        );
        if let Some(pattern) = rule["pattern"].as_str() {
            assert!(
                matcher(pattern).is_some(),
                "{name}: no matcher for {pattern}"
            );
        }
    }
}

/// The matchers on both sides of each pattern, and the check on records it must refuse: a
/// missing key, a key outside the schema, another `format`, a value that is no string, a
/// `reason` that is not snake_case, an `every` that is no duration.
#[test]
fn the_check_refuses_what_the_schema_refuses() {
    assert!(is_joined("credential-pool", '-'));
    assert!(!is_joined("Credential-pool", '-'));
    assert!(!is_joined("credential--pool", '-'));
    assert!(is_joined("step_loop_deferred", '_'));
    assert!(!is_joined("step-loop-deferred", '_'));
    assert!(!is_joined("_step", '_'));
    assert!(is_qualified("weft.credentials.PendingSessions"));
    assert!(!is_qualified("weft.credentials.pendingSessions"));
    assert!(!is_qualified("PendingSessions"));
    assert!(!is_qualified("weft..PendingSessions"));
    assert!(is_duration("PT1S"));
    assert!(is_duration("P1DT2H3M4.5S"));
    assert!(is_duration("PT5M"));
    assert!(!is_duration("1S"));
    assert!(!is_duration("PT1X"));
    assert!(!is_duration("PT1.S"));
    assert!(!is_duration("P1H"));

    let schema = schema();
    let good = serde_json::json!({
        "format": "cloudspec-step-refusal/1", "component": "credential-pool",
        "view": "weft.credentials.PendingSessions", "command": "weft.credentials.BindSession",
        "actor": "weft.actors.Instance", "every": "PT1S", "reason": "step_loop_deferred",
    });
    assert_eq!(errors(&schema, &good), Vec::<String>::new());
    let with = |key: &str, value: Value| {
        let mut record = good.clone();
        record[key] = value;
        record
    };
    let mut missing = good.clone();
    missing.as_object_mut().expect("an object").remove("reason");
    assert_eq!(errors(&schema, &missing), ["reason: required and missing"]);
    assert_eq!(
        errors(&schema, &with("form", Value::from("level"))),
        ["form: not a property of the schema"]
    );
    assert_eq!(
        errors(
            &schema,
            &with("format", Value::from("cloudspec-step-refusal/2"))
        ),
        ["format: \"cloudspec-step-refusal/2\" is not \"cloudspec-step-refusal/1\""]
    );
    assert_eq!(
        errors(&schema, &with("every", Value::from(1))),
        ["every: 1 is not a string"]
    );
    assert_eq!(
        errors(&schema, &with("reason", Value::from("StepLoopDeferred"))),
        ["reason: \"StepLoopDeferred\" does not match ^[a-z][a-z0-9]*(_[a-z0-9]+)*$"]
    );
    assert_eq!(
        errors(&schema, &with("every", Value::from("1sec"))),
        ["every: \"1sec\" does not match ^P([0-9]+D)?(T([0-9]+H)?([0-9]+M)?([0-9]+(\\.[0-9]+)?S)?)?$"]
    );
    // `PT` matches the pattern (every part is optional) and is shorter than `minLength`.
    assert_eq!(
        errors(&schema, &with("every", Value::from("PT"))),
        ["every: \"PT\" is shorter than 3"]
    );
}

/// The files of the fixture directory, in the order of `format.lock`: the schema, and the two
/// contracts whose KPI names weft serves (cloudspec 7cc0c24: `contracts/core/model_endpoint.yaml`
/// and `architectures/credential_pool.contract.yaml`).
const LOCKED: [&str; 3] = [
    "step-refusal.schema.json",
    "model_endpoint.yaml",
    "credential_pool.contract.yaml",
];

/// `format.lock` names the pin (`CLOUDSPEC_REV` of `Taskfile.yml`) and the sha256 of the schema
/// copy: a pin move that leaves the schema behind, or a changed byte of the copy, fails here.
#[test]
fn the_schema_copy_matches_its_lock_at_the_pin() {
    let text = std::fs::read_to_string(dir().join("format.lock")).expect("format.lock");
    let mut lines = text.lines();
    let commit = lines
        .next()
        .and_then(|line| line.strip_prefix("commit "))
        .expect("the first line of format.lock is `commit <sha>`");
    let taskfile =
        std::fs::read_to_string(weft_testkit::repo_root().join("Taskfile.yml")).expect("Taskfile");
    let pin = taskfile
        .lines()
        .find_map(|line| line.strip_prefix("  CLOUDSPEC_REV: "))
        .expect("Taskfile.yml sets CLOUDSPEC_REV")
        .trim();
    assert_eq!(
        commit, pin,
        "format.lock names {commit}, CLOUDSPEC_REV is {pin}"
    );
    let entries: Vec<(&str, &str)> = lines
        .map(|line| line.split_once(' ').expect("`<sha256> <file>`"))
        .collect();
    assert_eq!(
        entries.iter().map(|(_, file)| *file).collect::<Vec<_>>(),
        LOCKED
    );
    let mut on_disk: Vec<String> = std::fs::read_dir(dir())
        .expect("the fixture directory")
        .map(|entry| {
            entry
                .expect("an entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .filter(|name| name != "format.lock")
        .collect();
    on_disk.sort();
    let mut locked = LOCKED.to_vec();
    locked.sort_unstable();
    assert_eq!(on_disk, locked, "every file is locked");
    for (hex, file) in entries {
        let bytes = std::fs::read(dir().join(file)).expect("the locked file");
        assert_eq!(
            weft_cloudspec::digest(&bytes),
            format!("sha256:{hex}"),
            "{file} does not match its line of format.lock"
        );
    }
}

/// What the control host does not run (cloudspec 7cc0c24, `story:cloudspec-pin-7cc0c24` outcome
/// 6): before it listens it writes, on standard error, one `cloudspec-step-refusal/1` line for
/// each level step of the component `build-pool` (weft runs no build pool), each valid under the
/// schema, and one `weft-not-run/1` line for each block member it does not run that the step
/// record cannot name: the component `build-pool` and its time step `MarkDue`, the trace streams,
/// the telemetry declarations and the member deliveries of `cloud.credentials`, whose two grant
/// steps weft-control runs over the members of its providers file instead
/// (`story:claude-member-secrets`). The commands of both are not served: no component of
/// `ess/components.yaml` accepts them, so the control host has no route for `OpenPool` or
/// `OpenTraceStream` (`404`).
#[test]
fn the_control_host_lists_the_steps_and_blocks_it_does_not_run() {
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};

    let dir = weft_testkit::TempDir::new();
    let mut child = Command::new(weft_testkit::control_host_binary())
        .arg("--state")
        .arg(dir.path().join("state.db"))
        .arg("--placement")
        .arg(weft_testkit::PLACEMENT)
        .arg("--port")
        .arg("0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the control host starts");
    let mut stdout = BufReader::new(child.stdout.take().expect("stdout"));
    let mut listening = String::new();
    stdout.read_line(&mut listening).expect("a line on stdout");
    let address = listening
        .strip_prefix("listening ")
        .and_then(|rest| rest.split_whitespace().next())
        .unwrap_or_else(|| panic!("no listening line: {listening:?}"))
        .to_owned();
    let address: std::net::SocketAddr = address.parse().expect("an address");
    let client = weft_client::Client::new(address);
    let answer = |command: &str| {
        client
            .command(
                command,
                "weft.actors.ClusterOperator",
                serde_json::json!({}),
                serde_json::json!({}),
            )
            .expect("the control host answers")
            .status
    };
    let statuses = (
        answer("weft.builds.OpenPool"),
        answer("weft.observability.OpenTraceStream"),
    );
    child.kill().expect("the control host stops");
    let stderr = child.stderr.take().expect("stderr");
    let lines: Vec<Value> = BufReader::new(stderr)
        .lines()
        .map_while(Result::ok)
        .filter(|line| line.starts_with('{'))
        .map(|line| serde_json::from_str(&line).unwrap_or_else(|e| panic!("{line}: {e}")))
        .collect();
    let _ = child.wait();
    assert_eq!(statuses, (404, 404));

    let schema = schema();
    let steps: Vec<&Value> = lines
        .iter()
        .filter(|line| line["format"] == "cloudspec-step-refusal/1")
        .collect();
    for step in &steps {
        assert_eq!(errors(&schema, step), Vec::<String>::new(), "{step}");
    }
    let named: Vec<(&str, &str, &str)> = steps
        .iter()
        .map(|step| {
            (
                step["component"].as_str().unwrap_or_default(),
                step["view"].as_str().unwrap_or_default(),
                step["command"].as_str().unwrap_or_default(),
            )
        })
        .collect();
    assert_eq!(
        named,
        [
            (
                "build-pool",
                "weft.builds.QueuedJobs",
                "weft.builds.AdmitJob"
            ),
            (
                "build-pool",
                "weft.builds.RecheckJobs",
                "weft.builds.RequeueJob"
            ),
            ("build-pool", "weft.builds.DueJobs", "weft.builds.KillJob"),
        ]
    );
    let not_run: Vec<(&str, &str)> = lines
        .iter()
        .filter(|line| line["format"] == "weft-not-run/1")
        .map(|line| {
            let keys: Vec<&String> = line.as_object().expect("an object").keys().collect();
            assert_eq!(keys, ["block", "format", "name", "reason"], "{line}");
            (
                line["block"].as_str().unwrap_or_default(),
                line["name"].as_str().unwrap_or_default(),
            )
        })
        .collect();
    assert_eq!(
        not_run,
        [
            ("cloud.builds", "build-pool"),
            ("cloud.builds", "weft.builds.MarkDue"),
            ("cloud.observability", "weft.observability.TraceStream"),
            ("cloud.observability", "telemetry"),
            ("cloud.credentials", "weft.credentials.MemberDelivery"),
        ]
    );
}
