//! Pure, deterministic evaluation of a contradiction.v1 snapshot.
//!
//! Compares statements, decisions and changes by claim, conditions and time
//! intervals. Performs no I/O, reads no clock and uses no external services.
use crate::invalid_short;
pub use crate::MAX_SHORT;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;

pub const CONTRADICTION_CONTRACT_VERSION: &str = "contradiction.v1";
pub const MAX_STATEMENTS: usize = 200;
pub const MAX_DECISIONS: usize = 50;
pub const MAX_CHANGES: usize = 50;
pub const MAX_TEXT: usize = 2000;
pub const MAX_FINDINGS: usize = 20;
pub const MAX_REPORT_TEXT: usize = 400;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ContradictionSnapshot {
    pub contract_version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub considered_at: Option<i64>,
    pub statements: Vec<Statement>,
    pub decisions: Vec<Decision>,
    pub changes: Vec<Change>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Statement {
    pub id: String,
    pub series_id: String,
    pub revision: String,
    pub text: String,
    pub source: Source,
    pub claim: Claim,
    pub conditions: Conditions,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub owner: String,
    pub kind: String,
    pub id: String,
    pub version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Claim {
    pub subject: String,
    pub predicate: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
    pub polarity: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Conditions {
    pub applies_to: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub applicability_ref: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub valid_from: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub valid_until: Option<i64>,
    pub confirmed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Decision {
    pub id: String,
    pub revision: String,
    pub text: String,
    pub source: Source,
    pub conditions: Conditions,
    pub basis: Vec<Basis>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub claim: Option<Claim>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decided_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Basis {
    pub series_id: String,
    pub revision: String,
    pub required: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Change {
    pub id: String,
    pub kind: String,
    pub previous: Formulation,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub successor: Option<Formulation>,
    pub reason: String,
    pub changed_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Formulation {
    pub series_id: String,
    pub revision: String,
    pub text: String,
    pub source: Source,
    pub claim: Claim,
    pub conditions: Conditions,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ContradictionReport {
    pub contract_version: String,
    pub findings: Vec<ReportEntry>,
    pub differences: Vec<ReportEntry>,
    pub pending: Vec<ReportEntry>,
    pub limits: Limits,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Limits {
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ReportEntry {
    pub kind: String,
    pub reason: String,
    pub revision: String,
    pub texts: Vec<TextRef>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TextRef {
    pub role: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub series_id: Option<String>,
    pub revision: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conditions: Option<Conditions>,
    pub text: String,
    #[serde(default)]
    pub truncated: bool,
}

fn check_line(s: &str, what: &str) -> Result<(), String> {
    if s.trim().is_empty() {
        return Err(format!("{what} must not be blank"));
    }
    if s.chars().count() > MAX_TEXT {
        return Err(format!("{what} exceeds {MAX_TEXT} characters"));
    }
    Ok(())
}

fn check_short(s: &str, what: &str) -> Result<(), String> {
    if invalid_short(s) {
        return Err(format!("invalid {what}"));
    }
    Ok(())
}

fn check_opt_short(s: &Option<String>, what: &str) -> Result<(), String> {
    match s {
        Some(v) if v.chars().count() > MAX_SHORT || (!v.trim().is_empty() && invalid_short(v)) => {
            Err(format!("invalid {what}"))
        }
        _ => Ok(()),
    }
}

fn check_source(source: &Source) -> Result<(), String> {
    check_short(&source.owner, "source owner")?;
    check_short(&source.kind, "source kind")?;
    check_short(&source.id, "source id")?;
    check_short(&source.version, "source version")?;
    Ok(())
}

fn check_conditions(conditions: &Conditions) -> Result<(), String> {
    if !matches!(
        conditions.applies_to.as_str(),
        "project" | "direction" | "industry"
    ) {
        return Err("unknown applies_to".into());
    }
    check_opt_short(&conditions.applicability_ref, "applicability_ref")?;
    check_opt_short(&conditions.scope, "scope")?;
    check_opt_short(&conditions.project_id, "project_id")?;
    check_opt_short(&conditions.plan_id, "plan_id")?;
    check_opt_short(&conditions.run_id, "run_id")?;
    if let (Some(from), Some(until)) = (conditions.valid_from, conditions.valid_until) {
        if until <= from {
            return Err("valid_until must be greater than valid_from".into());
        }
    }
    Ok(())
}

fn check_claim(claim: &Claim) -> Result<(), String> {
    check_short(&claim.subject, "claim subject")?;
    check_short(&claim.predicate, "claim predicate")?;
    if claim.value.as_ref().is_some_and(oversized_value) {
        return Err(format!("claim value exceeds {MAX_TEXT} characters"));
    }
    Ok(())
}

fn check_formulation(f: &Formulation, label: &str) -> Result<(), String> {
    check_short(&f.series_id, &format!("{label} series_id"))?;
    check_short(&f.revision, &format!("{label} revision"))?;
    check_line(&f.text, &format!("{label} text"))?;
    check_source(&f.source)?;
    check_claim(&f.claim)?;
    check_conditions(&f.conditions)?;
    Ok(())
}

fn oversized_value(value: &Value) -> bool {
    match value {
        Value::String(s) => s.chars().count() > MAX_TEXT,
        Value::Array(values) => values.iter().any(oversized_value),
        Value::Object(values) => values
            .iter()
            .any(|(k, v)| k.chars().count() > MAX_TEXT || oversized_value(v)),
        _ => false,
    }
}

fn validate(snapshot: &ContradictionSnapshot) -> Result<(), String> {
    if snapshot.contract_version != CONTRADICTION_CONTRACT_VERSION {
        return Err(format!("expected {CONTRADICTION_CONTRACT_VERSION}"));
    }
    if snapshot.statements.len() > MAX_STATEMENTS {
        return Err(format!("too many statements (max {MAX_STATEMENTS})"));
    }
    if snapshot.decisions.len() > MAX_DECISIONS {
        return Err(format!("too many decisions (max {MAX_DECISIONS})"));
    }
    if snapshot.changes.len() > MAX_CHANGES {
        return Err(format!("too many changes (max {MAX_CHANGES})"));
    }
    for s in &snapshot.statements {
        check_short(&s.id, "statement id")?;
        check_short(&s.series_id, "series_id")?;
        check_short(&s.revision, "revision")?;
        check_line(&s.text, "statement text")?;
        check_source(&s.source)?;
        check_claim(&s.claim)?;
        check_conditions(&s.conditions)?;
    }
    for d in &snapshot.decisions {
        check_short(&d.id, "decision id")?;
        check_short(&d.revision, "revision")?;
        check_line(&d.text, "decision text")?;
        check_source(&d.source)?;
        check_conditions(&d.conditions)?;
        if let Some(claim) = &d.claim {
            check_claim(claim)?;
        }
        for b in &d.basis {
            check_short(&b.series_id, "basis series_id")?;
            check_short(&b.revision, "basis revision")?;
        }
    }
    for c in &snapshot.changes {
        check_short(&c.id, "change id")?;
        check_formulation(&c.previous, "previous")?;
        match (c.kind.as_str(), c.successor.as_ref()) {
            ("replaced", Some(s)) => check_formulation(s, "successor")?,
            ("replaced", None) => return Err("replaced change requires successor".into()),
            ("retired" | "expired", None) => {}
            ("retired" | "expired", Some(_)) => {
                return Err("retired or expired change must not have successor".into())
            }
            _ => return Err("unknown change kind".into()),
        }
        check_line(&c.reason, "change reason")?;
    }
    Ok(())
}

fn opt(s: &Option<String>) -> Option<&str> {
    s.as_deref().map(str::trim).filter(|s| !s.is_empty())
}

fn different_scope(a: &Conditions, b: &Conditions) -> Option<&'static str> {
    if a.applies_to != b.applies_to {
        return Some("applies_to differs");
    }
    let reference = opt(&a.applicability_ref);
    if reference != opt(&b.applicability_ref) || (a.applies_to != "project" && reference.is_none())
    {
        return Some("applicability_ref differs or is missing");
    }
    let (left, right) = (opt(&a.project_id), opt(&b.project_id));
    if left != right && (a.applies_to == "project" || (left.is_some() && right.is_some())) {
        return Some("project_id differs");
    }
    for (reason, left, right) in [
        ("scope differs", &a.scope, &b.scope),
        ("plan_id differs", &a.plan_id, &b.plan_id),
        ("run_id differs", &a.run_id, &b.run_id),
    ] {
        if opt(left).zip(opt(right)).is_some_and(|(x, y)| x != y) {
            return Some(reason);
        }
    }
    None
}

fn build_text_ref(
    role: &str,
    id: &str,
    series_id: Option<&str>,
    revision: &str,
    text: &str,
    source: &Source,
    conditions: &Conditions,
) -> TextRef {
    let mut chars = text.chars();
    TextRef {
        role: role.into(),
        id: Some(id.into()),
        series_id: series_id.map(Into::into),
        revision: revision.into(),
        source: Some(source.clone()),
        conditions: Some(conditions.clone()),
        text: chars.by_ref().take(MAX_REPORT_TEXT).collect(),
        truncated: chars.next().is_some(),
    }
}

fn formulation_ref(
    role: &str,
    change_id: &str,
    f: &Formulation,
    matched: Option<&Statement>,
) -> (TextRef, Conditions) {
    let id = matched.map_or(change_id, |s| s.id.as_str());
    let source = matched.map_or(&f.source, |s| &s.source);
    let mut conditions = matched.map_or_else(|| f.conditions.clone(), |s| s.conditions.clone());
    conditions.confirmed &= f.conditions.confirmed;
    let text_ref = build_text_ref(
        role,
        id,
        Some(&f.series_id),
        &f.revision,
        &f.text,
        source,
        &conditions,
    );
    (text_ref, conditions)
}

struct Item<'a> {
    claim: &'a Claim,
    conditions: Conditions,
    text: TextRef,
    since: Option<i64>,
    decision_idx: Option<usize>,
    change_idx: Option<usize>,
}

fn difference(a: &Item<'_>, b: &Item<'_>, at: Option<i64>) -> Option<&'static str> {
    if let Some(reason) = different_scope(&a.conditions, &b.conditions) {
        return Some(reason);
    }
    let start = [
        a.conditions.valid_from,
        b.conditions.valid_from,
        a.since,
        b.since,
    ]
    .into_iter()
    .flatten()
    .max();
    let end = [a.conditions.valid_until, b.conditions.valid_until]
        .into_iter()
        .flatten()
        .min();
    if start.zip(end).is_some_and(|(s, e)| s >= e) {
        return Some("time intervals do not overlap");
    }
    if let Some(t) = at {
        if start.is_some_and(|s| t < s) || end.is_some_and(|e| t >= e) {
            return Some("considered_at is outside the common time interval");
        }
    }
    None
}

fn claims_conflict(x: &Claim, y: &Claim) -> bool {
    if x.subject.trim() != y.subject.trim() || x.predicate.trim() != y.predicate.trim() {
        return false;
    }
    (x.value == y.value && x.polarity != y.polarity)
        || (x.polarity && y.polarity && x.value != y.value)
}

pub fn evaluate(snapshot: &ContradictionSnapshot) -> Result<ContradictionReport, String> {
    validate(snapshot)?;
    let mut findings = Vec::new();
    let mut differences = Vec::new();
    let mut pending = Vec::new();
    let mut truncated = false;

    let statement = |series_id: &str, revision: &str| {
        snapshot
            .statements
            .iter()
            .find(|s| s.series_id == series_id && s.revision == revision)
    };

    // Ignore future changes and unconfirmed replacements. A raw statement or
    // unmatched raw successor stays available for pending review, but cannot
    // withdraw a confirmed revision or mark a decision stale.
    let mut withdrawn: HashSet<(&str, &str)> = HashSet::new();
    let mut successors: HashSet<(&str, &str)> = HashSet::new();
    let mut changes = Vec::new();
    let mut raw_successors = Vec::new();
    for c in &snapshot.changes {
        if let Some(s) = &c.successor {
            let matched = statement(&s.series_id, &s.revision);
            let confirmed =
                s.conditions.confirmed && matched.map_or(true, |row| row.conditions.confirmed);
            if !confirmed {
                if matched.is_none() && !snapshot.considered_at.is_some_and(|t| c.changed_at > t) {
                    raw_successors.push((c, s));
                }
                continue;
            }
            successors.insert((s.series_id.as_str(), s.revision.as_str()));
        }
        if snapshot.considered_at.is_some_and(|t| c.changed_at > t) {
            continue;
        }
        withdrawn.insert((c.previous.series_id.as_str(), c.previous.revision.as_str()));
        changes.push((c, statement(&c.previous.series_id, &c.previous.revision)));
    }

    // Filtering by (series_id, revision) handles chains and cycles without traversal
    // and never collides across distinct series sharing a revision string.
    let mut items = Vec::new();
    for s in &snapshot.statements {
        let key = (s.series_id.as_str(), s.revision.as_str());
        if withdrawn.contains(&key) || successors.contains(&key) {
            continue;
        }
        items.push(Item {
            claim: &s.claim,
            conditions: s.conditions.clone(),
            text: build_text_ref(
                "statement",
                &s.id,
                Some(&s.series_id),
                &s.revision,
                &s.text,
                &s.source,
                &s.conditions,
            ),
            since: None,
            decision_idx: None,
            change_idx: None,
        });
    }

    let mut stale_pairs = HashSet::new();
    for (di, d) in snapshot.decisions.iter().enumerate() {
        let decision = build_text_ref(
            "decision",
            &d.id,
            None,
            &d.revision,
            &d.text,
            &d.source,
            &d.conditions,
        );
        for (ci, &(c, original)) in changes.iter().enumerate() {
            if d.decided_at.is_some_and(|t| c.changed_at <= t) {
                continue;
            }
            let prev_confirmed = c.previous.conditions.confirmed
                && original.map_or(true, |s| s.conditions.confirmed);
            let Some(basis) = d.basis.iter().find(|b| {
                b.required
                    && prev_confirmed
                    && b.series_id == c.previous.series_id
                    && b.revision == c.previous.revision
            }) else {
                continue;
            };
            stale_pairs.insert((di, ci));
            let (target, kind, prefix) = if d.conditions.confirmed {
                (&mut findings, "stale_decision", "")
            } else {
                (&mut pending, "pending", "Unconfirmed decision: ")
            };
            if target.len() == MAX_FINDINGS {
                truncated = true;
                continue;
            }
            let (previous, _) = formulation_ref("previous", &c.id, &c.previous, original);
            let mut texts = vec![decision.clone(), previous];
            if let Some(s) = &c.successor {
                let (succ, _) =
                    formulation_ref("successor", &c.id, s, statement(&s.series_id, &s.revision));
                texts.push(succ);
            }
            truncated |= texts.iter().any(|t| t.truncated);
            target.push(ReportEntry {
                kind: kind.into(),
                reason: format!(
                    "{prefix}Required basis {}@{} was {} at {}. {}",
                    basis.series_id, basis.revision, c.kind, c.changed_at, c.reason
                ),
                revision: d.revision.clone(),
                texts,
            });
        }
        if let Some(claim) = &d.claim {
            items.push(Item {
                claim,
                conditions: d.conditions.clone(),
                text: decision,
                since: d.decided_at,
                decision_idx: Some(di),
                change_idx: None,
            });
        }
    }
    for (ci, &(c, _)) in changes.iter().enumerate() {
        if let Some(s) = &c.successor {
            if !withdrawn.contains(&(s.series_id.as_str(), s.revision.as_str())) {
                let (text, conditions) =
                    formulation_ref("successor", &c.id, s, statement(&s.series_id, &s.revision));
                items.push(Item {
                    claim: &s.claim,
                    conditions,
                    text,
                    since: Some(c.changed_at),
                    decision_idx: None,
                    change_idx: Some(ci),
                });
            }
        }
    }
    for (c, s) in raw_successors {
        if !withdrawn.contains(&(s.series_id.as_str(), s.revision.as_str())) {
            let (text, conditions) = formulation_ref("successor", &c.id, s, None);
            items.push(Item {
                claim: &s.claim,
                conditions,
                text,
                since: Some(c.changed_at),
                decision_idx: None,
                change_idx: None,
            });
        }
    }

    for (i, a) in items.iter().enumerate() {
        for b in &items[i + 1..] {
            let (x, y) = (a.claim, b.claim);
            if !claims_conflict(x, y) {
                continue;
            }
            // Decisions precede successors. Their own stale basis already explains this pair.
            if a.decision_idx
                .zip(b.change_idx)
                .is_some_and(|pair| stale_pairs.contains(&pair))
            {
                continue;
            }
            let (list, kind, reason) =
                if let Some(reason) = difference(a, b, snapshot.considered_at) {
                    (&mut differences, "difference", reason)
                } else if !a.conditions.confirmed || !b.conditions.confirmed {
                    (
                        &mut pending,
                        "pending",
                        "Unconfirmed raw claim needs owner review",
                    )
                } else {
                    (
                        &mut findings,
                        "contradiction",
                        "Conflicting claims under overlapping conditions",
                    )
                };
            if list.len() == MAX_FINDINGS {
                truncated = true;
                continue;
            }
            let field = if x.value != y.value {
                "value"
            } else {
                "polarity"
            };
            truncated |= a.text.truncated || b.text.truncated;
            list.push(ReportEntry {
                kind: kind.into(),
                reason: format!(
                    "{reason}. Different {field} for {} / {}",
                    x.subject, x.predicate
                ),
                revision: b.text.revision.clone(),
                texts: vec![a.text.clone(), b.text.clone()],
            });
        }
    }
    Ok(ContradictionReport {
        contract_version: CONTRADICTION_CONTRACT_VERSION.into(),
        findings,
        differences,
        pending,
        limits: Limits { truncated },
    })
}
