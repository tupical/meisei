use critique::{evaluate, CritiqueReport, PlanSnapshot};
use serde_json::{from_value, json, Value};

fn snapshot() -> Value {
    json!({"contract_version":"critique.v1","plan_id":"pl","project_id":"p","plan_revision":"r",
        "tasks":[],"success_criteria":["  "],"cancelled_task_ids":["tsk_a"],
        "policy":{"no_code":false,"lenses":null},"code":{"mode":"unknown"}})
}

fn observed() -> Value {
    json!({"mode":"observed","commit":"A".repeat(40),"tracked_dotenv":true,
        "npm_without_lock":true,"repeated_source_blob":true})
}

fn report(v: &Value) -> CritiqueReport {
    evaluate(&from_value(v.clone()).unwrap()).unwrap()
}

fn keys(v: &Value) -> Vec<String> {
    report(v).findings.into_iter().map(|f| f.key).collect()
}

#[test]
fn empty_and_criteria() {
    let mut v = snapshot();
    assert_eq!(keys(&v), ["criteria", "empty_plan"]);
    v["tasks"] = json!([{"title":"Check","status":"in_progress","depends_on":[]}]);
    assert_eq!(keys(&v), ["criteria"]);
    v["success_criteria"] = json!(["", "Ready"]);
    assert!(keys(&v).is_empty());
}

#[test]
fn cancelled_dependencies_and_titles() {
    let mut v = snapshot();
    v["tasks"] = json!([
        {"title":" Test ","status":"done","depends_on":["tsk_a"]},
        {"title":"test","status":"cancelled","depends_on":["a"]}]);
    assert!(keys(&v).is_empty());
    v["tasks"][1]["status"] = json!("in_review");
    assert_eq!(keys(&v), ["blocked_task", "repeated_title"]);
    v["tasks"][1]["depends_on"] = json!(["tsk_a"]);
    assert_eq!(keys(&v), ["blocked_task", "repeated_title"]);
}

#[test]
fn code_order_and_filter_before_limit() {
    let mut v = snapshot();
    v["code"] = observed();
    v["tasks"] = json!([{"title":"test","status":"todo","depends_on":["a"]}]);
    assert_eq!(report(&v).coverage, "self_reported");
    assert_eq!(keys(&v), ["tracked_dotenv", "node_lock", "blocked_task"]);
    v["policy"]["lenses"] = json!(["reuse", "verification", "resilience"]);
    assert_eq!(keys(&v), ["blocked_task", "criteria", "source_copy"]);
    v["policy"]["lenses"] = json!(["verification"]);
    assert!(evaluate(&from_value(v.clone()).unwrap()).is_err());
    v["policy"] = json!({"no_code":true});
    assert!(evaluate(&from_value(v.clone()).unwrap()).is_err());
    v["code"] = json!({"mode":"unknown"});
    assert_eq!(report(&v).coverage, "not_applicable");
    v["policy"] = json!({"no_code":false,"lenses":[]});
    assert_eq!(report(&v).coverage, "unknown");
    assert!(keys(&v).is_empty());
    v["code"] = json!({"mode":"not_applicable"});
    assert_eq!(report(&v).coverage, "not_applicable");
}

#[test]
fn bounds_and_bad_fields() {
    let mut v = snapshot();
    let task = json!({"title":"x".repeat(160),"status":"done","depends_on":[]});
    v["tasks"] = json!(vec![&task; 500]);
    assert_eq!(keys(&v), ["repeated_title"]);
    v["tasks"].as_array_mut().unwrap().push(task);
    assert!(evaluate(&from_value(v).unwrap()).is_err());
    for (field, value) in [
        ("contract_version", json!("critique.v2")),
        ("plan_revision", json!("-1")),
        ("plan_id", json!(" ")),
        ("project_id", json!("p".repeat(161))),
        ("success_criteria", json!(["a".repeat(40_001)])),
        (
            "tasks",
            json!([{"title":"","status":"todo","depends_on":[]}]),
        ),
    ] {
        let mut v = snapshot();
        v[field] = value;
        assert!(evaluate(&from_value(v).unwrap()).is_err(), "{field}");
    }
    let mut v = snapshot();
    v["code"] = observed();
    for commit in ["abc".into(), "g".repeat(40), "0".repeat(65)] {
        v["code"]["commit"] = json!(commit);
        assert!(evaluate(&from_value(v.clone()).unwrap()).is_err());
    }
    v["code"]["commit"] = json!("f".repeat(64));
    assert_eq!(report(&v).coverage, "self_reported");
}

#[test]
fn strict_json_and_repeatable_report() {
    let mut v = snapshot();
    let plan: PlanSnapshot = from_value(v.clone()).unwrap();
    assert_eq!(json!(plan), v);
    let out = json!(report(&v));
    let back: CritiqueReport = from_value(out.clone()).unwrap();
    assert_eq!(json!(back), json!(report(&v)));
    assert_eq!(out["contract_version"], "critique.v1");
    assert_eq!(out["plan_revision"], "r");
    assert_eq!(out["test_execution"], "unknown");
    for field in ["extra", "code/extra", "policy/extra"] {
        let mut bad = v.clone();
        if let Some((key, extra)) = field.split_once('/') {
            bad[key][extra] = json!(1)
        } else {
            bad[field] = json!(1)
        }
        assert!(from_value::<PlanSnapshot>(bad).is_err());
    }
    v["code"] = observed();
    v["code"]
        .as_object_mut()
        .unwrap()
        .remove("repeated_source_blob");
    assert!(from_value::<PlanSnapshot>(v).is_err());
}
