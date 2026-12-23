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
                    .map_err(|_| invalid("invalid snapshot shape"))?;
                if claims
                    .project
                    .as_ref()
                    .is_some_and(|p| p != &snapshot.project_id)
                {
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
