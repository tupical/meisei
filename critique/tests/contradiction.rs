use critique::contradiction::{
    evaluate, ContradictionReport, ContradictionSnapshot, MAX_FINDINGS, MAX_TEXT,
};
use serde_json::{from_value, json, Value};

fn source() -> Value {
    json!({"owner":"meisei","kind":"doc","id":"d1","version":"v1"})
}

fn source_with(owner: &str, id: &str) -> Value {
    json!({"owner":owner,"kind":"doc","id":id,"version":"v1"})
}

fn cond(applies_to: &str) -> Value {
    json!({"applies_to":applies_to,"confirmed":true})
}

fn statement(id: &str, rev: &str, value: &str, conditions: Value) -> Value {
    statement_in_series(id, "s1", rev, value, conditions)
}

fn statement_in_series(
    id: &str,
    series_id: &str,
    rev: &str,
    value: &str,
    conditions: Value,
) -> Value {
    json!({
        "id":id,"series_id":series_id,"revision":rev,"text":format!("text {id} says {value}"),
        "source":source(),
        "claim":{"subject":"service","predicate":"port","value":value,"polarity":true},
        "conditions":conditions
    })
}

fn formulation(series_id: &str, rev: &str, text: &str, value: &str, conditions: Value) -> Value {
    json!({
        "series_id":series_id,"revision":rev,"text":text,
        "source":source(),
        "claim":{"subject":"service","predicate":"port","value":value,"polarity":true},
        "conditions":conditions
    })
}

fn snapshot(statements: Vec<Value>, decisions: Vec<Value>, changes: Vec<Value>) -> Value {
    json!({"contract_version":"contradiction.v1","statements":statements,
        "decisions":decisions,"changes":changes})
}

fn report(v: &Value) -> ContradictionReport {
    evaluate(&from_value::<ContradictionSnapshot>(v.clone()).unwrap()).unwrap()
}

#[test]
fn contradiction_on_overlap() {
    let v = snapshot(
        vec![
            statement("a", "r1", "8080", cond("project")),
            statement("b", "r2", "9090", cond("project")),
        ],
        vec![],
        vec![],
    );
    let r = report(&v);
    assert!(r.differences.is_empty() && r.pending.is_empty());
    assert_eq!(r.findings.len(), 1);
    let f = &r.findings[0];
    assert_eq!(f.kind, "contradiction");
    assert_eq!(f.revision, "r2");
    assert_eq!(f.texts.len(), 2);
    assert_eq!(f.texts[0].role, "statement");
    assert_eq!(f.texts[0].id.as_deref(), Some("a"));
    assert_eq!(f.texts[0].series_id.as_deref(), Some("s1"));
    assert_eq!(f.texts[0].revision, "r1");
    assert!(f.texts[0].source.is_some());
    assert!(f.texts[0].conditions.is_some());
    assert_eq!(f.texts[1].id.as_deref(), Some("b"));
    assert!(!f.reason.is_empty());

    // Same value and polarity: no conflict.
    let same = snapshot(
        vec![
            statement("a", "r1", "8080", cond("project")),
            statement("b", "r2", "8080", cond("project")),
        ],
        vec![],
        vec![],
    );
    let r = report(&same);
    assert!(r.findings.is_empty() && r.differences.is_empty());

    // Polarity alone differing on the same value is a conflict.
    let mut flip = statement("c", "r3", "8080", cond("project"));
    flip["claim"]["polarity"] = json!(false);
    let r = report(&snapshot(
        vec![statement("a", "r1", "8080", cond("project")), flip],
        vec![],
        vec![],
    ));
    assert_eq!(r.findings.len(), 1);
}

#[test]
fn non_overlapping_conditions_are_differences() {
    let ranged = |mut c: Value| {
        c["valid_from"] = json!(10);
        c["valid_until"] = json!(20);
        c
    };
    let cases = [
        // applies_to differs
        (
            ranged(cond("project")),
            {
                let mut c = cond("direction");
                c["applicability_ref"] = json!("dir-a");
                statement("b", "r2", "9090", c)
            },
            "applies_to",
        ),
        // empty industry ref vs scoped ref
        (
            ranged({
                let mut c = cond("industry");
                c["applicability_ref"] = json!("ind-a");
                c
            }),
            statement("b", "r2", "9090", cond("industry")),
            "applicability_ref",
        ),
        // project without project_id vs with
        (
            ranged(cond("project")),
            {
                let mut c = cond("project");
                c["project_id"] = json!("p1");
                statement("b", "r2", "9090", c)
            },
            "project_id",
        ),
        // time ranges do not overlap ([10, 20) vs [20, 30))
        (
            ranged(cond("project")),
            {
                let mut c = cond("project");
                c["valid_from"] = json!(20);
                c["valid_until"] = json!(30);
                statement("b", "r2", "9090", c)
            },
            "time",
        ),
        // scope differs
        (
            ranged({
                let mut c = cond("project");
                c["scope"] = json!("web");
                c
            }),
            {
                let mut c = cond("project");
                c["scope"] = json!("api");
                statement("b", "r2", "9090", c)
            },
            "scope",
        ),
    ];
    for (base, other, needle) in cases {
        let v = snapshot(
            vec![statement("a", "r1", "8080", base), other],
            vec![],
            vec![],
        );
        let r = report(&v);
        assert!(r.findings.is_empty(), "{needle}: unexpected finding");
        assert_eq!(r.differences.len(), 1, "{needle}");
        assert_eq!(r.differences[0].kind, "difference");
        assert!(
            r.differences[0].reason.contains(needle),
            "{needle}: {}",
            r.differences[0].reason
        );
    }

    // Adjacent half-open intervals [10, 20) and [20, 30) do not overlap,
    // overlapping [10, 20) and [15, 25) do.
    let mut c2 = cond("project");
    c2["valid_from"] = json!(15);
    c2["valid_until"] = json!(25);
    let r = report(&snapshot(
        vec![
            statement("a", "r1", "8080", {
                let mut c = cond("project");
                c["valid_from"] = json!(10);
                c["valid_until"] = json!(20);
                c
            }),
            statement("b", "r2", "9090", c2),
        ],
        vec![],
        vec![],
    ));
    assert_eq!(r.findings.len(), 1);

    // One open boundary intersects everything; both open intersect.
    let open = cond("project");
    let r = report(&snapshot(
        vec![
            statement("a", "r1", "8080", {
                let mut c = cond("project");
                c["valid_until"] = json!(20);
                c
            }),
            statement("b", "r2", "9090", open),
        ],
        vec![],
        vec![],
    ));
    assert_eq!(r.findings.len(), 1);

    // direction with equal non-empty refs intersects.
    let mut d1 = cond("direction");
    d1["applicability_ref"] = json!("dir-a");
    let mut d2 = cond("direction");
    d2["applicability_ref"] = json!("dir-a");
    let r = report(&snapshot(
        vec![
            statement("a", "r1", "8080", d1),
            statement("b", "r2", "9090", d2),
        ],
        vec![],
        vec![],
    ));
    assert_eq!(r.findings.len(), 1);
}

#[test]
fn stale_decision_required_basis_only() {
    let decision = |basis_required: bool, decided_at: Option<i64>| {
        let mut d = json!({
            "id":"d1","revision":"dr1","text":"use 8080",
            "source":source_with("daruma", "plan-1"),
            "conditions":cond("project"),
            "basis":[{"series_id":"s1","revision":"r1","required":basis_required}],
            "claim":{"subject":"service","predicate":"port","value":"8080","polarity":true}
        });
        if let Some(t) = decided_at {
            d["decided_at"] = json!(t);
        }
        d
    };
    let change = json!({
        "id":"c1","kind":"replaced",
        "previous":formulation("s1", "r1", "old", "8080", cond("project")),
        "successor":formulation("s1", "r2", "new 9090", "9090", cond("project")),
        "reason":"port changed","changed_at":200
    });

    // required, decided_at earlier than change -> stale.
    let r = report(&snapshot(
        vec![],
        vec![decision(true, Some(100))],
        vec![change.clone()],
    ));
    assert_eq!(r.findings.len(), 1);
    let f = &r.findings[0];
    assert_eq!(f.kind, "stale_decision");
    assert_eq!(f.revision, "dr1");
    let roles: Vec<_> = f.texts.iter().map(|t| t.role.as_str()).collect();
    assert_eq!(roles, ["decision", "previous", "successor"]);
    assert_eq!(json!(f.texts[0].source), source_with("daruma", "plan-1"));
    assert_eq!(json!(f.texts[0].conditions), cond("project"));
    assert_eq!(json!(f.texts[2].source), source());
    assert_eq!(json!(f.texts[2].conditions), cond("project"));
    assert!(f.reason.contains("port changed"));

    // required, no decided_at -> stale.
    let r = report(&snapshot(
        vec![],
        vec![decision(true, None)],
        vec![change.clone()],
    ));
    assert_eq!(r.findings.len(), 1);
    assert_eq!(r.findings[0].kind, "stale_decision");

    // These claims still conflict with the successor, independently of staleness.
    let mut unrelated = change.clone();
    unrelated["previous"]["revision"] = json!("r9");
    for (d, c) in [
        (decision(false, Some(100)), &change),
        (decision(true, Some(200)), &change),
        (decision(true, Some(300)), &change),
        (decision(true, Some(100)), &unrelated),
    ] {
        let r = report(&snapshot(vec![], vec![d], vec![c.clone()]));
        assert_eq!(r.findings.len(), 1);
        assert_eq!(r.findings[0].kind, "contradiction");
    }

    let mut no_claim = decision(false, None);
    no_claim.as_object_mut().unwrap().remove("claim");
    assert!(report(&snapshot(vec![], vec![no_claim], vec![change]))
        .findings
        .is_empty());
}

#[test]
fn replacement_is_not_a_dispute_but_successor_can_contradict() {
    let change = json!({
        "id":"c1","kind":"replaced",
        "previous":formulation("s1", "r1", "port 8080", "8080", cond("project")),
        "successor":formulation("s1", "r2", "port 9090", "9090", cond("project")),
        "reason":"port moved","changed_at":50
    });

    // Previous vs successor alone is not a finding.
    let r = report(&snapshot(vec![], vec![], vec![change.clone()]));
    assert!(r.findings.is_empty() && r.differences.is_empty() && r.pending.is_empty());

    // Successor against another active statement -> contradiction with successor revision.
    let r = report(&snapshot(
        vec![statement("s", "r3", "7070", cond("project"))],
        vec![],
        vec![change.clone()],
    ));
    assert_eq!(r.findings.len(), 1);
    let f = &r.findings[0];
    assert_eq!(f.kind, "contradiction");
    let roles: Vec<_> = f.texts.iter().map(|t| t.role.as_str()).collect();
    assert_eq!(roles, ["statement", "successor"]);
    assert_eq!(f.texts[1].revision, "r2");
    assert_eq!(f.texts[1].id.as_deref(), Some("c1"));
    assert_eq!(json!(f.texts[1].source), source());
    assert_eq!(json!(f.texts[1].conditions), cond("project"));
    assert_eq!(f.revision, "r2");

    // Successor against an active decision -> contradiction.
    let decision = json!({
        "id":"d1","revision":"dr1","text":"port stays 7070",
        "source":source_with("daruma", "plan-2"),
        "conditions":cond("project"),
        "basis":[],
        "claim":{"subject":"service","predicate":"port","value":"7070","polarity":true}
    });
    let r = report(&snapshot(vec![], vec![decision], vec![change.clone()]));
    assert_eq!(r.findings.len(), 1);
    let roles: Vec<_> = r.findings[0]
        .texts
        .iter()
        .map(|t| t.role.as_str())
        .collect();
    assert_eq!(roles, ["decision", "successor"]);
    assert_eq!(
        json!(r.findings[0].texts[0].source),
        source_with("daruma", "plan-2")
    );
    assert_eq!(json!(r.findings[0].texts[1].source), source());

    // Retired/expired changes without successor produce nothing.
    let mut retired = change;
    retired["kind"] = json!("retired");
    retired.as_object_mut().unwrap().remove("successor");
    let r = report(&snapshot(vec![], vec![], vec![retired]));
    assert!(r.findings.is_empty());
}

#[test]
fn raw_conflict_is_pending_not_finding() {
    let mut raw_cond = cond("project");
    raw_cond["confirmed"] = json!(false);
    let r = report(&snapshot(
        vec![
            statement("a", "r1", "8080", cond("project")),
            statement("b", "r2", "9090", raw_cond),
        ],
        vec![],
        vec![],
    ));
    assert!(r.findings.is_empty() && r.differences.is_empty());
    assert_eq!(r.pending.len(), 1);
    let p = &r.pending[0];
    assert_eq!(p.kind, "pending");
    assert_eq!(p.texts.len(), 2);
    assert!(p.reason.contains("raw"));

    // Raw agreed with confirmed -> nothing at all.
    let mut raw_same = cond("project");
    raw_same["confirmed"] = json!(false);
    let r = report(&snapshot(
        vec![
            statement("a", "r1", "8080", cond("project")),
            statement("b", "r2", "8080", raw_same),
        ],
        vec![],
        vec![],
    ));
    assert!(r.findings.is_empty() && r.pending.is_empty());
}

#[test]
fn limits_truncation_and_stable_output() {
    // > 200 statements rejected.
    let entries: Vec<Value> = (0..201)
        .map(|i| statement(&format!("id{i}"), "r1", "8080", cond("project")))
        .collect();
    let bad: ContradictionSnapshot = from_value(snapshot(entries, vec![], vec![])).unwrap();
    assert!(evaluate(&bad).is_err());

    // Long texts are cut to 400 chars and flagged.
    let long = "字".repeat(MAX_TEXT);
    let mut a = statement("a", "r1", "8080", cond("project"));
    a["text"] = json!(long);
    let r = report(&snapshot(
        vec![a, statement("b", "r2", "9090", cond("project"))],
        vec![],
        vec![],
    ));
    assert_eq!(r.findings.len(), 1);
    assert_eq!(r.findings[0].texts[0].text.chars().count(), 400);
    assert!(r.findings[0].texts[0].truncated);
    assert!(r.limits.truncated);
    assert!(!r.findings[0].texts[1].truncated);

    // More findings than the cap: first 20 kept, truncated flag set.
    let mut many = Vec::new();
    for i in 0..5 {
        for v in 0..5 {
            many.push(statement(&format!("s{i}v{v}"), "r1", &format!("{v}"), {
                let mut c = cond("project");
                c["scope"] = json!(format!("s{i}"));
                c
            }));
        }
    }
    let r = report(&snapshot(many, vec![], vec![]));
    assert_eq!(r.findings.len(), MAX_FINDINGS);
    assert!(r.limits.truncated);

    // Duplicate ids do not panic and stay deterministic.
    let dup = snapshot(
        vec![
            statement("a", "r1", "8080", cond("project")),
            statement("a", "r1", "8080", cond("project")),
            statement("a", "r2", "9090", cond("project")),
        ],
        vec![],
        vec![],
    );
    let first = report(&dup);
    let second = report(&dup);
    assert_eq!(first, second);
    assert_eq!(first.findings.len(), 2);
}

#[test]
fn validation_and_round_trip() {
    let mut v = snapshot(vec![], vec![], vec![]);
    v["contract_version"] = json!("critique.v1");
    assert!(evaluate(&from_value::<ContradictionSnapshot>(v).unwrap()).is_err());
    let mut v = snapshot(vec![], vec![], vec![]);
    v["statements"] = json!([{"id":"a"}]);
    assert!(from_value::<ContradictionSnapshot>(v).is_err());
    let mut v = snapshot(
        vec![statement("a", "r1", "8080", cond("planet"))],
        vec![],
        vec![],
    );
    assert!(evaluate(&from_value::<ContradictionSnapshot>(v.clone()).unwrap()).is_err());
    v = snapshot(
        vec![statement("a", "r1", "8080", cond("project"))],
        vec![],
        vec![],
    );
    v["extra"] = json!(1);
    assert!(from_value::<ContradictionSnapshot>(v).is_err());
    let mut v = snapshot(
        vec![statement("a", "r1", "8080", cond("project"))],
        vec![],
        vec![],
    );
    v["statements"][0]["id"] = json!(" ");
    assert!(evaluate(&from_value::<ContradictionSnapshot>(v).unwrap()).is_err());
    let mut v = snapshot(
        vec![statement("a", "r1", "8080", cond("project"))],
        vec![],
        vec![],
    );
    v["statements"][0]["text"] = json!("x".repeat(MAX_TEXT + 1));
    assert!(evaluate(&from_value::<ContradictionSnapshot>(v).unwrap()).is_err());
    let mut v = snapshot(vec![], vec![], vec![]);
    v["changes"] = json!([{
        "id":"c","kind":"bogus",
        "previous":formulation("s1", "r1", "t", "1", cond("project")),
        "reason":"why","changed_at":1
    }]);
    assert!(evaluate(&from_value::<ContradictionSnapshot>(v).unwrap()).is_err());

    let ok = snapshot(
        vec![
            statement("a", "r1", "8080", cond("project")),
            statement("b", "r2", "9090", cond("project")),
        ],
        vec![],
        vec![],
    );
    let parsed: ContradictionSnapshot = from_value(ok.clone()).unwrap();
    assert_eq!(json!(parsed), ok);
    let out = json!(report(&ok));
    let back: ContradictionReport = from_value(out.clone()).unwrap();
    assert_eq!(back, report(&ok));
    assert_eq!(out["contract_version"], "contradiction.v1");
    assert_eq!(out["limits"]["truncated"], false);
}

#[test]
fn considered_at_and_raw_respect_half_open_intervals() {
    let mut v = snapshot(
        vec![
            statement("a", "a", "1", cond("project")),
            statement("b", "b", "2", cond("project")),
        ],
        vec![],
        vec![],
    );
    v["statements"][0]["conditions"]["valid_from"] = json!(10);
    v["statements"][1]["conditions"]["valid_until"] = json!(20);
    assert_eq!(report(&v).findings.len(), 1);
    for t in [10, 19] {
        v["considered_at"] = json!(t);
        assert_eq!(report(&v).findings.len(), 1);
    }
    v["statements"][0]["conditions"]["confirmed"] = json!(false);
    assert_eq!(report(&v).pending.len(), 1);
    for t in [9, 20] {
        v["considered_at"] = json!(t);
        let r = report(&v);
        assert!(r.findings.is_empty() && r.pending.is_empty());
        assert!(r.differences[0].reason.contains("considered_at"));
    }
}

#[test]
fn empty_references_and_scope_wildcards() {
    for area in ["direction", "industry"] {
        let v = snapshot(
            vec![
                statement("a", "a", "1", cond(area)),
                statement("b", "b", "2", cond(area)),
            ],
            vec![],
            vec![],
        );
        assert!(report(&v).differences[0]
            .reason
            .contains("applicability_ref"));
    }
    for key in [
        "applicability_ref",
        "scope",
        "project_id",
        "plan_id",
        "run_id",
    ] {
        let mut v = snapshot(
            vec![
                statement("a", "a", "1", cond("project")),
                statement("b", "b", "2", cond("project")),
            ],
            vec![],
            vec![],
        );
        v["statements"][0]["conditions"][key] = json!("x");
        assert_eq!(
            report(&v).findings.len(),
            usize::from(matches!(key, "scope" | "plan_id" | "run_id"))
        );
        v["statements"][1]["conditions"][key] = json!("y");
        assert!(report(&v).differences[0].reason.contains(key));
    }
}

fn replacement() -> Value {
    json!({
        "id":"c","kind":"replaced",
        "previous":formulation("s1", "r1", "old", "1", cond("project")),
        "successor":formulation("s1", "r2", "new", "2", cond("project")),
        "reason":"port moved","changed_at":50
    })
}

#[test]
fn mirrored_revisions_and_cycles_do_not_create_disputes() {
    let mut v = snapshot(
        vec![
            statement("a", "r1", "1", cond("project")),
            statement("b", "r2", "2", cond("project")),
            statement("other", "r3", "3", cond("project")),
        ],
        vec![],
        vec![replacement()],
    );
    let r = report(&v);
    assert_eq!(r.findings.len(), 1);
    let f = &r.findings[0];
    assert_eq!(f.texts[1].role, "successor");
    // Matched statement supplies its own statement id ("b"), not the change id ("c").
    assert_eq!(f.texts[1].id.as_deref(), Some("b"));
    assert_eq!(json!(f.texts[1].source), source());
    assert_eq!(f.revision, "r2");
    v["statements"][2]["conditions"]["valid_until"] = json!(50);
    let r = report(&v);
    assert!(r.findings.is_empty());
    assert_eq!(r.differences.len(), 1);
    v["statements"][2]["conditions"] = cond("project");
    v["statements"][1]["conditions"]["project_id"] = json!("p");
    assert!(report(&v).differences[0].reason.contains("project_id"));

    let mut reverse = replacement();
    reverse["previous"] = replacement()["successor"].clone();
    reverse["successor"] = replacement()["previous"].clone();
    v["changes"] = json!([replacement(), reverse]);
    let r = report(&v);
    assert_eq!(r, report(&v));
    assert!(r.findings.is_empty() && r.differences.is_empty() && r.pending.is_empty());
}

#[test]
fn withdrawn_basis_preserves_source_and_reason_without_a_decision_claim() {
    let decision = json!({
        "id":"d","revision":"d1","text":"use port 1",
        "source":source_with("daruma", "plan-1"),
        "conditions":cond("project"),
        "basis":[{"series_id":"s1","revision":"r1","required":true}]
    });
    for kind in ["retired", "expired"] {
        let mut change = replacement();
        change["kind"] = json!(kind);
        change.as_object_mut().unwrap().remove("successor");
        let v = snapshot(
            vec![
                statement("old", "r1", "1", cond("project")),
                statement("live", "r3", "3", cond("project")),
            ],
            vec![decision.clone()],
            vec![change],
        );
        let r = report(&v);
        assert_eq!(r.findings.len(), 1);
        let f = &r.findings[0];
        assert_eq!(f.kind, "stale_decision");
        assert!(f.reason.contains(kind) && f.reason.contains("port moved"));
        assert_eq!(f.texts.len(), 2);
        assert_eq!(f.texts[0].id.as_deref(), Some("d"));
        assert_eq!(json!(f.texts[0].source), source_with("daruma", "plan-1"));
        assert_eq!(f.texts[1].id.as_deref(), Some("old"));
        assert_eq!(f.texts[1].series_id.as_deref(), Some("s1"));
        assert_eq!(json!(f.texts[1].source), source());
    }
}

#[test]
fn collection_limits_and_nested_validation() {
    let d = json!({
        "id":"d","revision":"d1","text":"test",
        "source":source(),"conditions":cond("project"),"basis":[]
    });
    let s = statement("a", "r3", "2", cond("project"));
    let full = snapshot(vec![s.clone(); 200], vec![d; 50], vec![replacement(); 50]);
    assert!(!report(&full).limits.truncated);
    for field in ["statements", "decisions", "changes"] {
        let mut v = full.clone();
        let list = v[field].as_array_mut().unwrap();
        list.push(list[0].clone());
        assert!(evaluate(&from_value(v).unwrap()).is_err());
    }
    for (path, bad) in [
        ("/source/version", json!("x".repeat(161))),
        ("/conditions/scope", json!(" ".repeat(161))),
        ("/claim/value", json!([{"nested":"x".repeat(2001)}])),
    ] {
        let mut row = s.clone();
        row["conditions"]["scope"] = json!("web");
        *row.pointer_mut(path).unwrap() = bad;
        assert!(evaluate(&from_value(snapshot(vec![row], vec![], vec![])).unwrap()).is_err());
    }
    for path in [
        "/statements/0/conditions",
        "/changes/0/previous/claim",
        "/changes/0/successor",
        "/decisions/0",
    ] {
        let mut v = full.clone();
        v.pointer_mut(path).unwrap()["unknown"] = json!(1);
        assert!(from_value::<ContradictionSnapshot>(v).is_err());
    }
}

#[test]
fn raw_or_future_change_cannot_invalidate_a_confirmed_basis() {
    let decision = json!({
        "id":"d","revision":"d1","text":"use port 1",
        "source":source(),"conditions":cond("project"),
        "basis":[{"series_id":"s1","revision":"r1","required":true}]
    });
    let mut v = snapshot(
        vec![
            statement("a", "r1", "1", cond("project")),
            statement("b", "r2", "2", cond("project")),
        ],
        vec![decision],
        vec![replacement()],
    );
    v["statements"][1]["conditions"]["confirmed"] = json!(false);
    let r = report(&v);
    assert!(r.findings.is_empty());
    assert_eq!(r.pending.len(), 1);
    assert_eq!(r.pending[0].texts[0].revision, "r1");
    v["statements"][1]["conditions"]["confirmed"] = json!(true);
    v["considered_at"] = json!(49);
    assert!(report(&v).findings.is_empty());
    v["considered_at"] = json!(50);
    assert_eq!(report(&v).findings[0].kind, "stale_decision");
    v["statements"][0]["series_id"] = json!("other");
    v["changes"][0]["previous"]["series_id"] = json!("other");
    assert!(report(&v).findings.is_empty());
    v["statements"][0]["series_id"] = json!("s1");
    v["changes"][0]["previous"]["series_id"] = json!("s1");
    v["statements"][0]["conditions"]["confirmed"] = json!(false);
    assert!(report(&v).findings.is_empty());
}

#[test]
fn decision_and_unmatched_successor_preserve_sources_and_respect_scope_and_confirmation() {
    // Finding #1: Decisions and unmatched Change.successor formulations carry
    // their own source and conditions, never acting as global wildcards across
    // disjoint scopes or treating unconfirmed items as confirmed.
    let mut p1_cond = cond("project");
    p1_cond["project_id"] = json!("p1");
    p1_cond["scope"] = json!("api");

    let mut p2_cond = cond("project");
    p2_cond["project_id"] = json!("p2");
    p2_cond["scope"] = json!("api");

    let mut dir_cond = cond("direction");
    dir_cond["applicability_ref"] = json!("dir-backend");

    let stmt_p1 = statement("stmt-p1", "r1", "8080", p1_cond.clone());

    // Decision in p2 vs Statement in p1 -> difference ("project_id differs"), NOT contradiction.
    let dec_p2 = json!({
        "id":"dec-p2","revision":"dr1","text":"p2 uses 9090",
        "source":source_with("shirabe", "adr-2"),
        "conditions":p2_cond.clone(),
        "basis":[],
        "claim":{"subject":"service","predicate":"port","value":"9090","polarity":true}
    });
    let r = report(&snapshot(vec![stmt_p1.clone()], vec![dec_p2], vec![]));
    assert!(r.findings.is_empty() && r.pending.is_empty());
    assert_eq!(r.differences.len(), 1);
    assert!(r.differences[0].reason.contains("project_id differs"));
    assert_eq!(
        json!(r.differences[0].texts[1].source),
        source_with("shirabe", "adr-2")
    );
    assert_eq!(json!(r.differences[0].texts[1].conditions), p2_cond);

    // Unmatched Change.successor in direction vs Statement in project -> difference ("applies_to differs").
    let mut dir_change = json!({
        "id":"chg-dir","kind":"replaced",
        "previous":formulation("s-dir", "v1", "dir old", "7000", dir_cond.clone()),
        "successor":formulation("s-dir", "v2", "dir new", "9090", dir_cond.clone()),
        "reason":"direction updated","changed_at":10
    });
    dir_change["successor"]["source"] = source_with("kioku", "k-dir-2");
    let r = report(&snapshot(vec![stmt_p1.clone()], vec![], vec![dir_change]));
    assert!(r.findings.is_empty() && r.pending.is_empty());
    assert_eq!(r.differences.len(), 1);
    assert!(r.differences[0].reason.contains("applies_to differs"));
    assert_eq!(r.differences[0].texts[1].id.as_deref(), Some("chg-dir"));
    assert_eq!(
        json!(r.differences[0].texts[1].source),
        source_with("kioku", "k-dir-2")
    );
    assert_eq!(json!(r.differences[0].texts[1].conditions), dir_cond);

    // Unconfirmed Decision under overlapping scope -> pending, NOT contradiction.
    let mut raw_p1 = p1_cond.clone();
    raw_p1["confirmed"] = json!(false);
    let raw_dec = json!({
        "id":"dec-raw","revision":"dr-raw","text":"draft 9090",
        "source":source_with("daruma", "draft-plan"),
        "conditions":raw_p1.clone(),
        "basis":[],
        "claim":{"subject":"service","predicate":"port","value":"9090","polarity":true}
    });
    let r = report(&snapshot(vec![stmt_p1.clone()], vec![raw_dec], vec![]));
    assert!(r.findings.is_empty() && r.differences.is_empty());
    assert_eq!(r.pending.len(), 1);
    assert_eq!(r.pending[0].kind, "pending");
    assert_eq!(
        json!(r.pending[0].texts[1].source),
        source_with("daruma", "draft-plan")
    );

    // Unmatched unconfirmed Change.successor does NOT withdraw confirmed previous
    // and routes its conflict to pending, NOT findings.
    let raw_unmatched_change = json!({
        "id":"chg-raw","kind":"replaced",
        "previous":formulation("s1", "r1", "confirmed 8080", "8080", p1_cond.clone()),
        "successor":formulation("s1", "r2", "raw 9090", "9090", raw_p1.clone()),
        "reason":"unconfirmed proposal","changed_at":25
    });
    let r = report(&snapshot(vec![stmt_p1], vec![], vec![raw_unmatched_change]));
    assert!(r.findings.is_empty() && r.differences.is_empty());
    assert_eq!(r.pending.len(), 1);
    assert_eq!(r.pending[0].texts[0].id.as_deref(), Some("stmt-p1"));
    assert_eq!(r.pending[0].texts[1].id.as_deref(), Some("chg-raw"));

    // Unconfirmed Decision with a stale basis routes to pending, NOT confirmed findings.
    let raw_stale_dec = json!({
        "id":"dec-raw-stale","revision":"dr-s","text":"draft use 1",
        "source":source_with("daruma", "draft-2"),
        "conditions":raw_p1,
        "basis":[{"series_id":"s1","revision":"r1","required":true}]
    });
    let r = report(&snapshot(vec![], vec![raw_stale_dec], vec![replacement()]));
    assert!(r.findings.is_empty());
    assert_eq!(r.pending.len(), 1);
    assert!(r.pending[0].reason.contains("Unconfirmed decision"));
}

#[test]
fn distinct_series_sharing_revision_strings_do_not_collide() {
    // Finding #2: Replacing or retiring series_a@v1 must NOT withdraw unrelated
    // series_b@v1, must NOT misattribute stale_decision across series, and
    // omitting previous from statements must NOT bypass series_id or confirmed checks.
    let s_a = statement_in_series("stmt-a", "series_a", "v1", "8080", cond("project"));
    let s_b = statement_in_series("stmt-b", "series_b", "v1", "8080", cond("project"));
    let s_c = statement_in_series("stmt-c", "series_c", "v1", "9090", cond("project"));

    let retire_a = json!({
        "id":"chg-a","kind":"retired",
        "previous":formulation("series_a", "v1", "retire a", "8080", cond("project")),
        "reason":"series_a retired","changed_at":100
    });
    let dec_on_b = json!({
        "id":"dec-b","revision":"dr-b","text":"depends on series_b@v1",
        "source":source_with("daruma", "plan-b"),
        "conditions":cond("project"),
        "basis":[{"series_id":"series_b","revision":"v1","required":true}]
    });

    let r = report(&snapshot(
        vec![s_a, s_b, s_c],
        vec![dec_on_b.clone()],
        vec![retire_a.clone()],
    ));
    // series_b@v1 (8080) is still active and contradicts series_c@v1 (9090);
    // dec_on_b is NOT stale because series_a@v1 (not series_b@v1) was retired.
    assert_eq!(r.findings.len(), 1);
    assert_eq!(r.findings[0].kind, "contradiction");
    assert_eq!(r.findings[0].texts[0].id.as_deref(), Some("stmt-b"));
    assert_eq!(r.findings[0].texts[1].id.as_deref(), Some("stmt-c"));

    // Even when statements is completely empty (previous omitted from statements),
    // retiring series_a@v1 must NOT mark dec_on_b (series_b@v1) stale, and an
    // unconfirmed previous in series_b@v1 must NOT mark dec_on_b stale either.
    let r = report(&snapshot(vec![], vec![dec_on_b.clone()], vec![retire_a]));
    assert!(r.findings.is_empty() && r.pending.is_empty());

    let mut raw_cond = cond("project");
    raw_cond["confirmed"] = json!(false);
    let retire_raw_b = json!({
        "id":"chg-raw-b","kind":"retired",
        "previous":formulation("series_b", "v1", "raw b", "8080", raw_cond),
        "reason":"discarded raw","changed_at":100
    });
    let r = report(&snapshot(vec![], vec![dec_on_b], vec![retire_raw_b]));
    assert!(r.findings.is_empty() && r.pending.is_empty());

    // Successor revision collision: replacing series_a@v1 -> series_a@v2 must NOT
    // suppress an active statement series_b@v2 in snapshot.statements.
    let replace_a = json!({
        "id":"chg-rep-a","kind":"replaced",
        "previous":formulation("series_a", "v1", "old a", "8080", cond("project")),
        "successor":formulation("series_a", "v2", "new a", "8080", cond("project")),
        "reason":"reworded a","changed_at":50
    });
    let s_b_v2 = statement_in_series("stmt-b2", "series_b", "v2", "9090", cond("project"));
    let r = report(&snapshot(vec![s_b_v2], vec![], vec![replace_a]));
    assert_eq!(r.findings.len(), 1);
    assert_eq!(r.findings[0].kind, "contradiction");
    assert_eq!(r.findings[0].texts[0].id.as_deref(), Some("stmt-b2"));
}

#[test]
fn negative_polarity_claims_only_conflict_when_logically_incompatible() {
    // Finding #3:
    // 1. Two prohibitions with different values ("port != 8080" and "port != 9090") -> consistent.
    let mut not_8080 = statement("a", "r1", "8080", cond("project"));
    not_8080["claim"]["polarity"] = json!(false);
    let mut not_9090 = statement("b", "r2", "9090", cond("project"));
    not_9090["claim"]["polarity"] = json!(false);
    let r = report(&snapshot(vec![not_8080.clone(), not_9090], vec![], vec![]));
    assert!(r.findings.is_empty() && r.differences.is_empty() && r.pending.is_empty());

    // 2. Prohibition + positive requirement with different values ("port != 8080" and "port == 9090") -> consistent.
    let is_9090 = statement("c", "r3", "9090", cond("project"));
    let r = report(&snapshot(
        vec![not_8080.clone(), is_9090.clone()],
        vec![],
        vec![],
    ));
    assert!(r.findings.is_empty() && r.differences.is_empty() && r.pending.is_empty());
    // Symmetric order ("port == 9090" then "port != 8080") -> also consistent.
    let r = report(&snapshot(
        vec![is_9090.clone(), not_8080.clone()],
        vec![],
        vec![],
    ));
    assert!(r.findings.is_empty() && r.differences.is_empty() && r.pending.is_empty());

    // 3. Prohibition + positive requirement with SAME value ("port != 8080" and "port == 8080") -> contradiction (polarity).
    let is_8080 = statement("d", "r4", "8080", cond("project"));
    let r = report(&snapshot(vec![not_8080, is_8080.clone()], vec![], vec![]));
    assert_eq!(r.findings.len(), 1);
    assert!(r.findings[0].reason.contains("Different polarity"));

    // 4. Two positive requirements with different values ("port == 8080" and "port == 9090") -> contradiction (value).
    let r = report(&snapshot(vec![is_8080, is_9090], vec![], vec![]));
    assert_eq!(r.findings.len(), 1);
    assert!(r.findings[0].reason.contains("Different value"));

    // 5. Value-less presence claims (value: None) with opposite polarities -> contradiction (polarity).
    let mut tls_on = statement("e", "r5", "true", cond("project"));
    tls_on["claim"] = json!({"subject":"tls","predicate":"enabled","polarity":true});
    let mut tls_off = statement("f", "r6", "false", cond("project"));
    tls_off["claim"] = json!({"subject":"tls","predicate":"enabled","polarity":false});
    let r = report(&snapshot(vec![tls_on, tls_off], vec![], vec![]));
    assert_eq!(r.findings.len(), 1);
    assert!(r.findings[0].reason.contains("Different polarity"));
}

#[test]
fn rejects_invalid_change_successor_combinations_and_inverted_intervals() {
    // Finding #5:
    // 1. kind == "replaced" without successor -> rejected.
    let mut replaced_no_succ = replacement();
    replaced_no_succ
        .as_object_mut()
        .unwrap()
        .remove("successor");
    let bad: ContradictionSnapshot =
        from_value(snapshot(vec![], vec![], vec![replaced_no_succ])).unwrap();
    assert!(evaluate(&bad).unwrap_err().contains("requires successor"));

    // 2. kind == "retired" | "expired" with successor -> rejected.
    for kind in ["retired", "expired"] {
        let mut with_succ = replacement();
        with_succ["kind"] = json!(kind);
        let bad: ContradictionSnapshot =
            from_value(snapshot(vec![], vec![], vec![with_succ])).unwrap();
        assert!(evaluate(&bad)
            .unwrap_err()
            .contains("must not have successor"));
    }

    // 3. valid_until <= valid_from (equal and inverted) rejected across statements,
    // decisions, change.previous, and change.successor.
    for (from, until) in [(10, 10), (100, 50)] {
        let mut bad_cond = cond("project");
        bad_cond["valid_from"] = json!(from);
        bad_cond["valid_until"] = json!(until);

        let stmt_bad: ContradictionSnapshot = from_value(snapshot(
            vec![statement("a", "r1", "8080", bad_cond.clone())],
            vec![],
            vec![],
        ))
        .unwrap();
        assert!(evaluate(&stmt_bad)
            .unwrap_err()
            .contains("valid_until must be greater than valid_from"));

        let dec_bad: ContradictionSnapshot = from_value(snapshot(
            vec![],
            vec![json!({
                "id":"d","revision":"d1","text":"t","source":source(),
                "conditions":bad_cond.clone(),"basis":[]
            })],
            vec![],
        ))
        .unwrap();
        assert!(evaluate(&dec_bad)
            .unwrap_err()
            .contains("valid_until must be greater than valid_from"));

        let mut chg_prev_bad = replacement();
        chg_prev_bad["previous"]["conditions"] = bad_cond.clone();
        let prev_bad: ContradictionSnapshot =
            from_value(snapshot(vec![], vec![], vec![chg_prev_bad])).unwrap();
        assert!(evaluate(&prev_bad)
            .unwrap_err()
            .contains("valid_until must be greater than valid_from"));

        let mut chg_succ_bad = replacement();
        chg_succ_bad["successor"]["conditions"] = bad_cond;
        let succ_bad: ContradictionSnapshot =
            from_value(snapshot(vec![], vec![], vec![chg_succ_bad])).unwrap();
        assert!(evaluate(&succ_bad)
            .unwrap_err()
            .contains("valid_until must be greater than valid_from"));
    }
}
