#![cfg(feature = "server")]

use layer_kit::{
    auth::{mint, mint_v1, CallContext, Claims, Scope},
    serve::v1::{router, Call, Handler},
};
use reqwest::{Client, StatusCode};
use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

struct Owner(Arc<AtomicUsize>);

impl Handler for Owner {
    async fn authorize(&self, call: &Call) -> bool {
        // Fixture store: document one belongs to project p, document two to q.
        let ctx = &call.context;
        ctx.claims.workspace == "ws"
            && ctx.subject == "alice"
            && ctx.scope == Scope::Project("p".into())
            && call.arguments["document"] == "one"
            && call.method == "test.read"
            && ctx.grants == ["read"]
    }

    async fn dispatch(&self, call: Call) -> Result<Value, Value> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(json!([
            call.method,
            call.context.request_id,
            call.arguments["document"]
        ]))
    }
}

#[tokio::test]
async fn receiver_v1() {
    let count = Arc::new(AtomicUsize::new(0));
    let key = b"synthetic";
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/v1/mcp", listener.local_addr().unwrap());
    let app = router("test", key.to_vec(), Owner(count.clone()));
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = Client::builder().no_proxy().build().unwrap();
    let mut ctx = CallContext {
        claims: Claims {
            workspace: "ws".into(),
            project: Some("q".into()),
            tool: "test".into(),
            exp: chrono::Utc::now().timestamp() + 45,
        },
        subject: "alice".into(),
        grants: vec!["read".into()],
        scope: Scope::Project("p".into()),
        request_id: "r1".into(),
    };
    let token = mint_v1(key, &ctx).unwrap();
    let request = |bearer: &str, name: &str, doc: &str| {
        client.post(&url).bearer_auth(bearer).json(&json!({
            "jsonrpc": "2.0", "id": 7, "method": "tools/call",
            "params": {
                "name": name,
                "arguments": {"document": doc, "project_id": "p", "grants": ["write"]}
            }
        }))
    };
    let send = |bearer: &str, name: &str, doc: &str| {
        request(bearer, name, doc)
            .header("x-request-id", "r1")
            .send()
    };
    let response = send(&token, "test_read", "one").await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["id"], 7);
    assert_eq!(
        body["result"]["structuredContent"],
        json!(["test.read", "r1", "one"])
    );
    for (name, doc) in [
        ("test_write", "one"),
        ("test.write", "one"),
        ("test_read", "two"),
    ] {
        assert_eq!(
            send(&token, name, doc).await.unwrap().status(),
            StatusCode::FORBIDDEN
        );
    }
    for change in [
        (|c: &mut CallContext| c.subject = "bob".into()) as fn(&mut CallContext),
        |c| c.scope = Scope::Project("q".into()),
        |c| c.grants.clear(),
        |c| c.claims.workspace = "other".into(),
    ] {
        let mut changed =
            layer_kit::auth::verify_v1(key, "test", chrono::Utc::now().timestamp(), &token)
                .unwrap();
        change(&mut changed);
        assert_eq!(
            send(&mint_v1(key, &changed).unwrap(), "test_read", "one")
                .await
                .unwrap()
                .status(),
            StatusCode::FORBIDDEN
        );
    }
    for malformed in [
        json!(["2.0", 7, "tools/call", {"name":"test_read", "arguments":{"document":"one"}}]),
        json!({"jsonrpc":"2.0", "id":7, "method":"tools/call", "params":["test_read", {"document":"one"}]}),
        json!({"jsonrpc":"2.0", "id":7, "method":"tools/list"}),
        json!({"jsonrpc":"2.0", "method":"tools/call", "params":{"name":"test_read"}}),
    ] {
        let response = client
            .post(&url)
            .bearer_auth(&token)
            .header("x-request-id", "r1")
            .json(&malformed)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }
    let legacy = mint(key, &ctx.claims);
    ctx.claims.tool = "other".into();
    let other = mint_v1(key, &ctx).unwrap();
    ctx.claims.tool = "test".into();
    ctx.claims.exp = 1;
    let expired = mint_v1(key, &ctx).unwrap();
    let valid = || request(&token, "test_read", "one");
    for bad in [
        valid(),
        valid().header("x-request-id", "wrong"),
        valid()
            .header("x-request-id", "r1")
            .header("x-request-id", "r1"),
        valid().header("x-request-id", "r1").bearer_auth(&legacy),
        request(&legacy, "test_read", "one").header("x-request-id", "r1"),
        request(&other, "test_read", "one").header("x-request-id", "r1"),
        request(&expired, "test_read", "one").header("x-request-id", "r1"),
    ] {
        assert_eq!(bad.send().await.unwrap().status(), StatusCode::UNAUTHORIZED);
    }
    assert_eq!(count.load(Ordering::SeqCst), 1);
    server.abort();
}
