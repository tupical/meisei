use axum::http::StatusCode;
use critique::contradiction::{
    self, ContradictionSnapshot, MAX_CHANGES, MAX_DECISIONS, MAX_REPORT_TEXT, MAX_STATEMENTS,
    MAX_TEXT,
};
use critique::{
    evaluate, PlanSnapshot, CONTRACT_VERSION, CONTRADICTION_CONTRACT_VERSION, MAX_CRITERION,
    MAX_FINDINGS, MAX_SHORT, MAX_TASKS,
};
use layer_kit::auth::Claims;
use layer_kit::serve::{serve, McpHandler, ServeConfig};
use serde_json::{json, Value};

struct Handler;

fn snapshot_project_ids(snapshot: &ContradictionSnapshot) -> impl Iterator<Item = &str> {
    snapshot
        .statements
        .iter()
        .map(|s| &s.conditions)
        .chain(snapshot.decisions.iter().map(|d| &d.conditions))
        .chain(snapshot.changes.iter().map(|c| &c.previous.conditions))
        .chain(
            snapshot
                .changes
                .iter()
                .filter_map(|c| c.successor.as_ref().map(|s| &s.conditions)),
        )
        .filter_map(|c| c.project_id.as_deref())
        .map(str::trim)
        .filter(|id| !id.is_empty())
}

impl McpHandler for Handler {
    fn tools(&self) -> Vec<Value> {
        vec![
            json!({
                "name":"critique_evaluate",
                "description":"Evaluate a critique.v1 snapshot without persisting findings.",
                "inputSchema":{"type":"object","properties":{"snapshot":{"type":"object"}},
                    "required":["snapshot"],"additionalProperties":false}
            }),
            json!({
                "name":"critique_contract",
                "description":"Return the plan and contradiction snapshot contracts and evaluation limits.",
                "inputSchema":{"type":"object","properties":{},"additionalProperties":false}
            }),
            json!({
                "name":"critique_contradictions",
                "description":"Evaluate a contradiction.v1 snapshot: contradictions, condition differences, pending raw conflicts and stale decisions.",
                "inputSchema":{"type":"object","properties":{"snapshot":{"type":"object"}},
                    "required":["snapshot"],"additionalProperties":false}
            }),
        ]
    }

    async fn dispatch(
        &self,
        claims: &Claims,
        method: &str,
        mut params: Value,
    ) -> Result<Value, (StatusCode, Value)> {
        let invalid = |detail: &str| {
            (
                StatusCode::BAD_REQUEST,
                json!({"error":"invalid_params","detail":detail}),
            )
        };
        let snapshot_only = params
            .as_object()
            .is_some_and(|p| p.len() == 1 && p.contains_key("snapshot"));
        match method {
            "critique.contract" if params == json!({}) => Ok(json!({
                "contract_version":CONTRACT_VERSION, "max_tasks":MAX_TASKS,
                "limits":{"max_findings":MAX_FINDINGS,"max_short_chars":MAX_SHORT,"max_criterion_chars":MAX_CRITERION},
                "contradiction_contract":CONTRADICTION_CONTRACT_VERSION,
                "contradiction_limits":{"max_findings":contradiction::MAX_FINDINGS,"max_statements":MAX_STATEMENTS,
                    "max_decisions":MAX_DECISIONS,"max_changes":MAX_CHANGES,"max_text_chars":MAX_TEXT,
                    "max_short_chars":MAX_SHORT,"max_report_text_chars":MAX_REPORT_TEXT}
            })),
            "critique.evaluate" if snapshot_only => {
                let snapshot: PlanSnapshot = serde_json::from_value(params["snapshot"].take())
                    .map_err(|e| invalid(&format!("invalid snapshot shape: {e}")))?;
                if claims.project.as_deref() != Some(snapshot.project_id.as_str()) {
                    return Err(invalid("project mismatch"));
                }
                let report = evaluate(&snapshot).map_err(|e| invalid(&e.to_string()))?;
                Ok(json!(report))
            }
            "critique.contradictions" if snapshot_only => {
                let snapshot: ContradictionSnapshot =
                    serde_json::from_value(params["snapshot"].take())
                        .map_err(|e| invalid(&format!("invalid snapshot shape: {e}")))?;
                if let Some(project) = claims.project.as_deref() {
                    if snapshot_project_ids(&snapshot).any(|id| id != project) {
                        return Err(invalid("project mismatch"));
                    }
                }
                let report = contradiction::evaluate(&snapshot).map_err(|e| invalid(&e))?;
                Ok(json!(report))
            }
            "critique.contract" | "critique.evaluate" | "critique.contradictions" => {
                Err(invalid("invalid arguments"))
            }
            _ => Err((StatusCode::BAD_REQUEST, json!({"error":"unknown_method"}))),
        }
    }
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt().json().init();
    serve(
        ServeConfig {
            tool: "critique",
            default_port: 8095,
            default_version: env!("CARGO_PKG_VERSION"),
            git_sha: option_env!("GIT_SHA").unwrap_or("dev"),
        },
        Handler,
    )
    .await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use layer_kit::auth::Claims;

    fn claims(project: Option<&str>) -> Claims {
        Claims {
            workspace: "w".into(),
            project: project.map(Into::into),
            tool: "critique".into(),
            exp: i64::MAX / 2,
        }
    }

    fn snapshot(project: &str) -> Value {
        json!({
            "contract_version": "critique.v1", "plan_id": "p", "project_id": project,
            "plan_revision": "r", "success_criteria": [], "tasks": [],
            "cancelled_task_ids": [], "policy": {"no_code": false, "lenses": null},
            "code": {"mode": "not_applicable"}
        })
    }

    fn source() -> Value {
        json!({"owner":"o","kind":"k","id":"i","version":"v"})
    }

    fn cond(project_id: Option<&str>) -> Value {
        let mut c = json!({"applies_to":"project","confirmed":true});
        if let Some(id) = project_id {
            c["project_id"] = json!(id);
        }
        c
    }

    #[tokio::test]
    async fn dispatch_checks_project_contract_and_shape() {
        let h = Handler;
        let ok = h
            .dispatch(
                &claims(Some("p1")),
                "critique.evaluate",
                json!({"snapshot": snapshot("p1")}),
            )
            .await
            .unwrap();
        assert_eq!(ok["contract_version"], CONTRACT_VERSION);
        let keys: Vec<_> = ok["findings"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["key"].as_str().unwrap())
            .collect();
        assert_eq!(keys, ["criteria", "empty_plan"]);

        for project in [None, Some("p2")] {
            let err = h
                .dispatch(
                    &claims(project),
                    "critique.evaluate",
                    json!({"snapshot": snapshot("p1")}),
                )
                .await
                .unwrap_err();
            assert_eq!(err.1["detail"], "project mismatch");
        }
        let bad_shape = h
            .dispatch(
                &claims(Some("p1")),
                "critique.evaluate",
                json!({"snapshot": {"plan_id": 1}}),
            )
            .await
            .unwrap_err();
        assert!(bad_shape.1["detail"]
            .as_str()
            .unwrap()
            .starts_with("invalid snapshot shape"));
        let contract = h
            .dispatch(&claims(None), "critique.contract", json!({}))
            .await
            .unwrap();
        assert_eq!(contract["contract_version"], CONTRACT_VERSION);
        let unknown = h
            .dispatch(&claims(None), "critique.other", json!({}))
            .await
            .unwrap_err();
        assert_eq!(unknown.1["error"], "unknown_method");
    }

    fn contradiction_snapshot() -> Value {
        json!({
            "contract_version":"contradiction.v1",
            "statements":[
                {"id":"a","series_id":"s1","revision":"r1","text":"port 8080","source":source(),
                 "claim":{"subject":"service","predicate":"port","value":"8080","polarity":true},
                 "conditions":cond(None)},
                {"id":"b","series_id":"s1","revision":"r2","text":"port 9090","source":source(),
                 "claim":{"subject":"service","predicate":"port","value":"9090","polarity":true},
                 "conditions":cond(None)}
            ],
            "decisions":[],"changes":[]
        })
    }

    #[tokio::test]
    async fn contradictions_dispatch_and_contract() {
        let h = Handler;
        let tools = h.tools();
        let names: Vec<_> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert_eq!(
            names,
            [
                "critique_evaluate",
                "critique_contract",
                "critique_contradictions"
            ]
        );

        let contract = h
            .dispatch(&claims(None), "critique.contract", json!({}))
            .await
            .unwrap();
        assert_eq!(contract["contract_version"], CONTRACT_VERSION);
        assert_eq!(contract["contradiction_contract"], "contradiction.v1");
        assert_eq!(contract["contradiction_limits"]["max_statements"], 200);
        assert_eq!(contract["contradiction_limits"]["max_decisions"], 50);
        assert_eq!(contract["contradiction_limits"]["max_changes"], 50);
        assert_eq!(contract["limits"]["max_findings"], 3);
        assert_eq!(contract["contradiction_limits"]["max_findings"], 20);
        assert_eq!(
            contract["contradiction_limits"]["max_report_text_chars"],
            400
        );

        let ok = h
            .dispatch(
                &claims(None),
                "critique.contradictions",
                json!({"snapshot": contradiction_snapshot()}),
            )
            .await
            .unwrap();
        assert_eq!(ok["contract_version"], "contradiction.v1");
        assert_eq!(ok["findings"][0]["kind"], "contradiction");
        assert_eq!(ok["limits"]["truncated"], false);

        // Foreign snapshot (critique.v1) is rejected as a shape error.
        let foreign = h
            .dispatch(
                &claims(Some("p1")),
                "critique.contradictions",
                json!({"snapshot": snapshot("p1")}),
            )
            .await
            .unwrap_err();
        assert!(foreign.1["detail"]
            .as_str()
            .unwrap()
            .starts_with("invalid snapshot shape"));

        // Wrong contract version is rejected.
        let mut wrong = contradiction_snapshot();
        wrong["contract_version"] = json!("contradiction.v2");
        let err = h
            .dispatch(
                &claims(None),
                "critique.contradictions",
                json!({"snapshot": wrong}),
            )
            .await
            .unwrap_err();
        assert!(err.1["detail"]
            .as_str()
            .unwrap()
            .contains("contradiction.v1"));

        for args in [
            json!({}),
            json!({"snapshot":contradiction_snapshot(),"extra":1}),
        ] {
            let bad_args = h
                .dispatch(&claims(None), "critique.contradictions", args)
                .await
                .unwrap_err();
            assert_eq!(bad_args.1["detail"], "invalid arguments");
        }
    }

    #[tokio::test]
    async fn contradictions_checks_project_scope_across_all_items_and_allows_workspace_tokens() {
        // Workspace-scoped token (claims.project == None) permits multi-project
        // snapshots within the workspace and surfaces cross-project differences.
        let mut cross_project = contradiction_snapshot();
        cross_project["statements"][0]["conditions"]["project_id"] = json!("p1");
        cross_project["statements"][1]["conditions"]["project_id"] = json!("p2");
        let ws_ok = Handler
            .dispatch(
                &claims(None),
                "critique.contradictions",
                json!({"snapshot": cross_project}),
            )
            .await
            .unwrap();
        assert!(ws_ok["findings"].as_array().unwrap().is_empty());
        assert_eq!(ws_ok["differences"][0]["kind"], "difference");
        assert!(ws_ok["differences"][0]["reason"]
            .as_str()
            .unwrap()
            .contains("project_id differs"));

        // Project-scoped token (claims.project == Some("p1")) rejects any
        // mismatched non-blank project_id across statements, decisions,
        // change.previous, and change.successor, while accepting matching
        // (including whitespace-padded " p1 ") or unscoped items.
        let mut base = contradiction_snapshot();
        base["statements"][1]["conditions"]["project_id"] = json!(" p1 ");
        base["decisions"] = json!([{
            "id":"d1","revision":"dr1","text":"use 8080","source":source(),
            "conditions":cond(Some("p1")),"basis":[]
        }]);
        base["changes"] = json!([{
            "id":"c1","kind":"replaced",
            "previous":{"series_id":"s2","revision":"r1","text":"old","source":source(),
                "claim":{"subject":"db","predicate":"engine","value":"pg","polarity":true},
                "conditions":cond(Some("p1"))},
            "successor":{"series_id":"s2","revision":"r2","text":"new","source":source(),
                "claim":{"subject":"db","predicate":"engine","value":"sqlite","polarity":true},
                "conditions":cond(Some("p1"))},
            "reason":"switched","changed_at":10
        }]);

        let ok = Handler
            .dispatch(
                &claims(Some("p1")),
                "critique.contradictions",
                json!({"snapshot": base}),
            )
            .await
            .unwrap();
        assert_eq!(ok["differences"][0]["kind"], "difference");

        for pointer in [
            "/statements/1/conditions/project_id",
            "/decisions/0/conditions/project_id",
            "/changes/0/previous/conditions/project_id",
            "/changes/0/successor/conditions/project_id",
        ] {
            let mut mismatched = base.clone();
            *mismatched.pointer_mut(pointer).unwrap() = json!("p2");
            let err = Handler
                .dispatch(
                    &claims(Some("p1")),
                    "critique.contradictions",
                    json!({"snapshot": mismatched}),
                )
                .await
                .unwrap_err();
            assert_eq!(err.0, StatusCode::BAD_REQUEST, "{pointer}");
            assert_eq!(
                err.1,
                json!({"error":"invalid_params","detail":"project mismatch"}),
                "{pointer}"
            );
        }

        // Unknown nested fields are still rejected with shape error.
        let mut bad_nested = base;
        bad_nested["statements"][0]["source"]["extra"] = json!(1);
        let err = Handler
            .dispatch(
                &claims(Some("p1")),
                "critique.contradictions",
                json!({"snapshot": bad_nested}),
            )
            .await
            .unwrap_err();
        assert_eq!(err.1["error"], "invalid_params");
        assert!(err.1["detail"].as_str().unwrap().contains("unknown field"));
    }
}
