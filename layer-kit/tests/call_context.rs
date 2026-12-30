#![cfg(feature = "auth")]

use layer_kit::auth::{mint, mint_v1, verify, verify_v1, CallContext, Claims, Scope};

const KEY: &[u8] = b"synthetic";

#[test]
fn incomplete_context_cannot_be_minted() {
    let mut input = call();
    input.scope = Scope::Project(String::new());
    assert!(mint_v1(KEY, &input).is_none());
    input.scope = Scope::Workspace;
    input.subject.clear();
    assert!(mint_v1(KEY, &input).is_none());
}

fn call() -> CallContext {
    CallContext {
        claims: Claims {
            workspace: "w".into(),
            project: None,
            tool: "reader".into(),
            exp: 100,
        },
        subject: "a".into(),
        grants: vec!["read".into()],
        scope: Scope::Project("p".into()),
        request_id: "r1".into(),
    }
}

#[test]
fn verified_fields_survive_without_promoting_or_requiring_provenance() {
    let mut input = call();
    for origin in [None, Some("source".into())] {
        input.claims.project = origin;
        let token = mint_v1(KEY, &input).unwrap();
        let result = verify_v1(KEY, "reader", 99, &token).unwrap();
        assert!(result == input);
        assert!(verify(KEY, "reader", 99, &token).is_none());
    }
    input.subject = "b".into();
    input.request_id = "r2".into();
    input.grants.clear();
    input.scope = Scope::Workspace;
    input.claims.project = None;
    let token = mint_v1(KEY, &input).unwrap();
    assert!(verify_v1(KEY, "reader", 99, &token) == Some(input));
}

#[test]
fn legacy_never_supplies_a_verified_subject_or_scope() {
    let claims = call().claims;
    let token = mint(KEY, &claims);
    assert_eq!(verify(KEY, "reader", 99, &token), Some(claims));
    assert!(verify_v1(KEY, "reader", 99, &token).is_none());
}

#[test]
fn checks_audience_expiry_and_signature_before_returning_context() {
    let token = mint_v1(KEY, &call()).unwrap();
    assert!(verify_v1(KEY, "writer", 99, &token).is_none());
    assert!(verify_v1(KEY, "reader", 101, &token).is_none());
    assert!(verify_v1(b"different", "reader", 99, &token).is_none());
}
