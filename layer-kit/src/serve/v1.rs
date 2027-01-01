//! Explicit v1-only receiver for single `tools/call` requests. Not mounted by `serve`.
use super::{dispatch_method, now_secs};
use crate::auth::{verify_v1, CallContext};
use axum::{
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode},
    routing::post,
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{future::Future, sync::Arc};

/// The actual operation, normalized once for both policy and execution.
/// Arguments are untrusted; neither they nor claims.project grant access.
pub struct Call {
    pub context: CallContext,
    pub method: String,
    pub arguments: Value,
}

/// Implemented by the data owner, never by a legacy Claims-only adapter.
pub trait Handler: Send + Sync + 'static {
    /// Check the subject, workspace, scope, grants for this method and access
    /// to the resolved object. Deny unknown operations and lookup failures.
    fn authorize(&self, call: &Call) -> impl Future<Output = bool> + Send;
    /// Recheck mutable permissions at the point of use. Return only public results.
    fn dispatch(&self, call: Call) -> impl Future<Output = Result<Value, Value>> + Send;
}

struct Receiver<H> {
    tool: &'static str,
    secret: Vec<u8>,
    handler: H,
}

/// Mount on a dedicated listener instead of the legacy MCP route. No fallback.
pub fn router<H: Handler>(tool: &'static str, secret: Vec<u8>, handler: H) -> Router {
    Router::new()
        .route("/v1/mcp", post(receive::<H>))
        .with_state(Arc::new(Receiver {
            tool,
            secret,
            handler,
        }))
}

fn single<'a>(headers: &'a HeaderMap, key: &str) -> Option<&'a str> {
    let mut values = headers.get_all(key).iter();
    let first = values.next()?.to_str().ok()?;
    values.next().is_none().then_some(first)
}

impl<H> Receiver<H> {
    fn verify(&self, headers: &HeaderMap) -> Option<CallContext> {
        if self.secret.is_empty() {
            return None;
        }
        let token = single(headers, "authorization")?.strip_prefix("Bearer ")?;
        let id = single(headers, "x-request-id")?;
        let now = now_secs();
        let ctx = verify_v1(&self.secret, self.tool, now, token)?;
        (ctx.request_id == id
            && id.bytes().all(|b| b.is_ascii_graphic())
            && ctx.claims.exp > now
            && ctx.claims.exp <= now + 60)
            .then_some(ctx)
    }
}

// Flatten extensions so serde requires maps, not positional struct arrays.
#[derive(Deserialize)]
struct Request {
    jsonrpc: String,
    id: Value,
    method: String,
    params: Params,
    #[serde(flatten)]
    _extensions: serde_json::Map<String, Value>,
}

#[derive(Deserialize)]
struct Params {
    name: String,
    #[serde(default = "empty_args")]
    arguments: Value,
    #[serde(flatten)]
    _extensions: serde_json::Map<String, Value>,
}

fn empty_args() -> Value {
    json!({})
}

async fn receive<H: Handler>(
    State(state): State<Arc<Receiver<H>>>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<Value>, StatusCode> {
    let context = state.verify(&headers).ok_or(StatusCode::UNAUTHORIZED)?;
    let req: Request = serde_json::from_slice(&body).map_err(|_| StatusCode::BAD_REQUEST)?;
    if req.jsonrpc != "2.0"
        || req.method != "tools/call"
        || !(req.id.is_string() || req.id.is_number())
        || req.params.name.trim().is_empty()
        || !req.params.arguments.is_object()
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    let call = Call {
        context,
        method: dispatch_method(state.tool, &req.params.name),
        arguments: req.params.arguments,
    };
    if !state.handler.authorize(&call).await {
        return Err(StatusCode::FORBIDDEN);
    }
    if call.context.claims.exp <= now_secs() {
        return Err(StatusCode::UNAUTHORIZED);
    }
    let (payload, is_error) = match state.handler.dispatch(call).await {
        Ok(value) => (value, false),
        Err(value) => (value, true),
    };
    Ok(Json(
        json!({"jsonrpc":"2.0","id":req.id,"result":super::tool_result(payload,is_error)}),
    ))
}
