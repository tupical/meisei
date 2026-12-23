use axum::http::StatusCode;
use critique::{
    evaluate, PlanSnapshot, CONTRACT_VERSION, MAX_CRITERION, MAX_FINDINGS, MAX_SHORT, MAX_TASKS,
};
use layer_kit::auth::Claims;
use layer_kit::serve::{serve, McpHandler, ServeConfig};
use serde_json::{json, Value};

struct Handler;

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
                "description":"Return the snapshot contract version and evaluation limits.",
                "inputSchema":{"type":"object","properties":{},"additionalProperties":false}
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
        match method {
            "critique.contract" if params == json!({}) => Ok(json!({
                "contract_version":CONTRACT_VERSION, "max_tasks":MAX_TASKS,
                "limits":{"max_findings":MAX_FINDINGS,"max_short_chars":MAX_SHORT,"max_criterion_chars":MAX_CRITERION}
            })),
            "critique.evaluate"
                if params
                    .as_object()
                    .is_some_and(|p| p.len() == 1 && p.contains_key("snapshot")) =>
            {
                let snapshot: PlanSnapshot = serde_json::from_value(params["snapshot"].take())
                    .map_err(|e| invalid(&format!("invalid snapshot shape: {e}")))?;
                if claims.project.as_deref() != Some(snapshot.project_id.as_str()) {
                    return Err(invalid("project mismatch"));
                }
                let report = evaluate(&snapshot).map_err(|e| invalid(&e.to_string()))?;
                Ok(json!(report))
            }
            "critique.contract" | "critique.evaluate" => Err(invalid("invalid arguments")),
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
}
