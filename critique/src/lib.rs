//! Pure, advisory evaluation of critique.v1 and contradiction.v1 snapshots.
pub mod contradiction;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub use contradiction::{
    evaluate as evaluate_contradictions, ContradictionReport, ContradictionSnapshot,
    CONTRADICTION_CONTRACT_VERSION,
};

pub const CONTRACT_VERSION: &str = "critique.v1";
pub const MAX_TASKS: usize = 500;
pub const MAX_SHORT: usize = 160;
pub const MAX_CRITERION: usize = 40_000;
pub const MAX_FINDINGS: usize = 3;

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanSnapshot {
    pub contract_version: String,
    pub plan_id: String,
    pub project_id: String,
    pub plan_revision: String,
    pub success_criteria: Vec<String>,
    pub tasks: Vec<Task>,
    pub cancelled_task_ids: Vec<String>,
    pub policy: Policy,
    pub code: Code,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Task {
    pub title: String,
    pub status: String,
    pub depends_on: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    pub no_code: bool,
    pub lenses: Option<Vec<String>>,
}

impl Policy {
    fn allows(&self, lens: &str) -> bool {
        self.lenses
            .as_ref()
            .map_or(true, |l| l.iter().any(|s| s == lens))
    }

    pub fn code_allowed(&self) -> bool {
        !self.no_code
            && ["env", "security", "reuse"]
                .iter()
                .any(|lens| self.allows(lens))
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "mode", deny_unknown_fields)]
pub enum Code {
    Unknown {},
    NotApplicable {},
    Observed {
        commit: String,
        tracked_dotenv: bool,
        npm_without_lock: bool,
        repeated_source_blob: bool,
    },
}

#[derive(Debug, Serialize, Deserialize)]
pub struct CritiqueReport {
    pub contract_version: String,
    pub plan_revision: String,
    pub findings: Vec<Finding>,
    pub coverage: String,
    pub test_execution: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Finding {
    pub lens: String,
    pub key: String,
    pub title: String,
}

layer_kit::layer_error!(InvalidSnapshot {
    Validation(validation, "The snapshot cannot be evaluated under critique.v1."),
});

fn invalid_short(s: &str) -> bool {
    s.trim().is_empty()
        || s.chars().count() > MAX_SHORT
        || s.trim()
            .strip_prefix('-')
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

pub fn evaluate(plan: &PlanSnapshot) -> Result<CritiqueReport, InvalidSnapshot> {
    if plan.contract_version != CONTRACT_VERSION {
        return Err(InvalidSnapshot::validation("expected critique.v1"));
    }
    if plan.tasks.len() > MAX_TASKS {
        return Err(InvalidSnapshot::validation("too many tasks"));
    }
    if [&plan.plan_id, &plan.project_id, &plan.plan_revision]
        .into_iter()
        .chain(&plan.cancelled_task_ids)
        .any(|s| invalid_short(s))
        || plan
            .success_criteria
            .iter()
            .any(|s| s.chars().count() > MAX_CRITERION)
    {
        return Err(InvalidSnapshot::validation(
            "invalid identifier, revision or criterion",
        ));
    }
    if plan.policy.lenses.iter().flatten().any(|lens| {
        !matches!(
            lens.as_str(),
            "env" | "security" | "reuse" | "verification" | "resilience" | "decomposition"
        )
    }) {
        return Err(InvalidSnapshot::validation("unknown critique lens"));
    }

    let mut findings = Vec::new();
    let mut signal = |lens: &str, key: &str, title: &str| {
        if findings.len() < MAX_FINDINGS && plan.policy.allows(lens) {
            findings.push(Finding {
                lens: lens.into(),
                key: key.into(),
                title: title.into(),
            });
        }
    };
    let mut repeated_source = false;
    let coverage = match &plan.code {
        Code::Observed {
            commit,
            tracked_dotenv,
            npm_without_lock,
            repeated_source_blob,
        } => {
            if !plan.policy.code_allowed() {
                return Err(InvalidSnapshot::validation("code observations disabled"));
            }
            if !matches!(commit.len(), 40 | 64) || !commit.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(InvalidSnapshot::validation("expected full commit hash"));
            }
            repeated_source = *repeated_source_blob;
            if *tracked_dotenv {
                signal("security", "tracked_dotenv", "Local observer reports a tracked .env entry. Check whether it is intended for publication.");
            }
            if *npm_without_lock {
                signal("env", "node_lock", "Local observer found a root package.json without a recognised root lockfile. Check the install environment.");
            }
            "self_reported"
        }
        Code::NotApplicable {} => "not_applicable",
        Code::Unknown {} if plan.policy.no_code => "not_applicable",
        Code::Unknown {} => "unknown",
    };

    let cancelled: HashSet<_> = plan.cancelled_task_ids.iter().map(String::as_str).collect();
    let mut titles = HashSet::new();
    let mut duplicate = false;
    let mut blocked = false;
    let mut missing_criteria = plan.tasks.is_empty();
    for task in &plan.tasks {
        if invalid_short(&task.title)
            || invalid_short(&task.status)
            || task.depends_on.iter().any(|id| invalid_short(id))
        {
            return Err(InvalidSnapshot::validation(
                "invalid task title, status or dependency",
            ));
        }
        if task.status != "cancelled" {
            // Match SQLite lower(trim(title)): ASCII case and ordinary spaces.
            duplicate |= !titles.insert(task.title.trim_matches(' ').to_ascii_lowercase());
            blocked |= task.status != "done"
                && task.depends_on.iter().any(|id| {
                    cancelled.contains(id.as_str())
                        || cancelled.contains(format!("tsk_{id}").as_str())
                });
        }
        missing_criteria |= matches!(task.status.as_str(), "todo" | "in_progress");
    }
    if blocked {
        signal(
            "resilience",
            "blocked_task",
            "An unfinished task depends on a cancelled task. Check the fallback.",
        );
    }
    if missing_criteria && plan.success_criteria.iter().all(|s| s.trim().is_empty()) {
        signal(
            "verification",
            "criteria",
            "The plan has no structured success criteria. Check how completion will be verified.",
        );
    }
    if repeated_source {
        signal("reuse", "source_copy", "Local observer reports identical source files directly under src/. Compare their callers and ownership before sharing an implementation.");
    }
    if duplicate {
        signal(
            "reuse",
            "repeated_title",
            "Plan tasks share a title. Check whether they cover different work.",
        );
    }
    if plan.tasks.is_empty() {
        signal(
            "decomposition",
            "empty_plan",
            "The plan has no tasks or subplans. Check whether it needs work items.",
        );
    }
    Ok(CritiqueReport {
        contract_version: CONTRACT_VERSION.into(),
        plan_revision: plan.plan_revision.clone(),
        findings,
        coverage: coverage.into(),
        test_execution: "unknown".into(),
    })
}
