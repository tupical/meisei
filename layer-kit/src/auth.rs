//! Platform→tool auth contract (C3). The mcpbox.ru platform mints a
//! short-lived token; a layer server validates it OFFLINE with a configured
//! shared key and never reads the platform's database. Boundary-clean: no
//! mcpbox dependency.
//!
//! Token format (stub): `<claims_b64url>.<sig_b64url>` where
//! `sig = HMAC-SHA256(secret, claims_b64url)`. Claims are JSON.
//!
//! NOTE (hardening path): swap the shared-secret HMAC for an asymmetric
//! signature (Ed25519) so the platform holds the private key and tools only
//! carry the public key. Until then a layer server's port MUST be bound to
//! localhost so only the co-located platform can reach it.

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;

type HmacSha256 = Hmac<Sha256>;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Claims {
    /// Cloud workspace id.
    pub workspace: String,
    /// Project id within the workspace (optional for workspace-scoped calls).
    #[serde(default)]
    pub project: Option<String>,
    /// Tool this token is audience-scoped to — must equal this service's tool.
    pub tool: String,
    /// Unix-seconds expiry.
    pub exp: i64,
}

fn sign(secret: &[u8], claims_b64: &str) -> HmacSha256 {
    let mut mac = HmacSha256::new_from_slice(secret).expect("HMAC accepts any key length");
    mac.update(claims_b64.as_bytes());
    mac
}

/// Mint a token using the shared platform→tool contract.
pub fn mint(secret: &[u8], claims: &Claims) -> String {
    encode(secret, claims)
}

fn encode(secret: &[u8], claims: &impl Serialize) -> String {
    let claims_b64 = URL_SAFE_NO_PAD.encode(serde_json::to_vec(claims).expect("claims serialize"));
    let sig = URL_SAFE_NO_PAD.encode(sign(secret, &claims_b64).finalize().into_bytes());
    format!("{claims_b64}.{sig}")
}

/// Validate signature, expiry, audience (`tool`) and a non-empty workspace —
/// `''` is the store's unscoped namespace (see `store::Store::scoped`), which
/// no token may reach. `now` is unix-seconds.
/// Signature comparison is constant-time via `hmac::Mac::verify_slice`.
pub fn verify(secret: &[u8], expected_tool: &str, now: i64, token: &str) -> Option<Claims> {
    let claims: Claims = decode(secret, token)?;
    valid_for(&claims, expected_tool, now).then_some(claims)
}

fn decode<T: serde::de::DeserializeOwned>(secret: &[u8], token: &str) -> Option<T> {
    let (claims_b64, sig_b64) = token.split_once('.')?;
    let sig = URL_SAFE_NO_PAD.decode(sig_b64).ok()?;
    sign(secret, claims_b64).verify_slice(&sig).ok()?;
    serde_json::from_slice(&URL_SAFE_NO_PAD.decode(claims_b64).ok()?).ok()
}

fn valid_for(claims: &Claims, expected_tool: &str, now: i64) -> bool {
    claims.exp >= now && claims.tool == expected_tool && !claims.workspace.is_empty()
}

/// Explicit scope of the issuer's checks. Never derive this from `Claims::project`.
#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    Workspace,
    Project(String),
}

/// Issuer-supplied context, not an authorization decision. `claims.project` is
/// provenance only. An empty grant list conveys no permissions.
#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CallContext {
    pub claims: Claims,
    pub subject: String,
    pub grants: Vec<String>,
    pub scope: Scope,
    pub request_id: String,
}

// Nest the original claims so an unmodified legacy reader cannot silently
// discard the restrictions and dispatch a workspace-wide call.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope<T> {
    version: u8,
    context: T,
}

const CONTEXT_VERSION: u8 = 1;

impl CallContext {
    fn complete(&self) -> bool {
        let present = |s: &str| !s.trim().is_empty();
        present(&self.claims.workspace)
            && present(&self.claims.tool)
            && self.claims.project.iter().all(|p| present(p))
            && present(&self.subject)
            && present(&self.request_id)
            && self.grants.iter().all(|g| present(g))
            && match &self.scope {
                Scope::Workspace => true,
                Scope::Project(p) => present(p),
            }
    }
}

/// Sign only fields already checked by the platform, never raw tool arguments.
pub fn mint_v1(secret: &[u8], context: &CallContext) -> Option<String> {
    context.complete().then(|| {
        encode(
            secret,
            &Envelope {
                version: CONTEXT_VERSION,
                context,
            },
        )
    })
}

/// Verify the issuer's v1 context. The owner still checks the object and
/// required grants. A failed verification must not trigger a legacy retry.
pub fn verify_v1(secret: &[u8], expected_tool: &str, now: i64, token: &str) -> Option<CallContext> {
    let Envelope { version, context }: Envelope<CallContext> = decode(secret, token)?;
    (version == CONTEXT_VERSION
        && context.complete()
        && valid_for(&context.claims, expected_tool, now))
    .then_some(context)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signed_but_incomplete_or_unsupported_context_is_rejected() {
        use serde_json::json;
        let valid = json!({"version": 1, "context": {
            "claims": claims("reader", 100), "subject": "a", "request_id": "r",
            "grants": ["read"], "scope": {"project":"p"}
        }});
        let read =
            |value: &serde_json::Value| verify_v1(b"test", "reader", 99, &encode(b"test", value));
        assert!(read(&valid).is_some());
        for field in ["scope", "subject", "request_id", "grants"] {
            let mut bad = valid.clone();
            bad["context"].as_object_mut().unwrap().remove(field);
            assert!(read(&bad).is_none(), "missing {field}");
        }
        for (path, value) in [
            ("/version", json!(2)),
            ("/context/scope", json!(null)),
            ("/context/scope/project", json!(" ")),
            ("/context/claims/project", json!("")),
            ("/context/claims/workspace", json!(" ")),
            ("/context/subject", json!("")),
            ("/context/request_id", json!(" ")),
            ("/context/grants/0", json!("")),
        ] {
            let mut bad = valid.clone();
            *bad.pointer_mut(path).unwrap() = value;
            assert!(read(&bad).is_none(), "invalid {path}");
        }
    }

    fn claims(tool: &str, exp: i64) -> Claims {
        Claims {
            workspace: "ws1".into(),
            project: Some("p1".into()),
            tool: tool.into(),
            exp,
        }
    }

    #[test]
    fn valid_token_round_trips() {
        let secret = b"platform-secret";
        let t = mint(secret, &claims("test-tool", 10_000));
        assert_eq!(
            verify(secret, "test-tool", 9_999, &t).unwrap().workspace,
            "ws1"
        );
    }

    #[test]
    fn token_wire_format_is_stable() {
        let claims = Claims {
            workspace: "workspace-1".into(),
            project: Some("project-1".into()),
            tool: "torii".into(),
            exp: 1_800_000_000,
        };
        let token = mint(b"fixed-secret", &claims);
        assert_eq!(
            token,
            "eyJ3b3Jrc3BhY2UiOiJ3b3Jrc3BhY2UtMSIsInByb2plY3QiOiJwcm9qZWN0LTEiLCJ0b29sIjoidG9yaWkiLCJleHAiOjE4MDAwMDAwMDB9.4ZUc212HFNw78tT7seElX0HgZjorhLVGTGQ_7WlRqA0"
        );
        assert_eq!(
            verify(b"fixed-secret", "torii", 1_700_000_000, &token),
            Some(claims)
        );

        let claims = Claims {
            workspace: "workspace-1".into(),
            project: None,
            tool: "torii".into(),
            exp: 1_800_000_000,
        };
        let token = mint(b"fixed-secret", &claims);
        assert_eq!(
            token,
            "eyJ3b3Jrc3BhY2UiOiJ3b3Jrc3BhY2UtMSIsInByb2plY3QiOm51bGwsInRvb2wiOiJ0b3JpaSIsImV4cCI6MTgwMDAwMDAwMH0.ZDQSmjgauWhqrmdu_u7ZL9LIQ9VeDcT-h5TdrZshuAc"
        );
        assert_eq!(
            verify(b"fixed-secret", "torii", 1_700_000_000, &token),
            Some(claims)
        );
    }

    #[test]
    fn rejects_wrong_secret_expiry_and_audience() {
        let secret = b"platform-secret";
        let t = mint(secret, &claims("test-tool", 10_000));
        assert!(
            verify(b"other", "test-tool", 1, &t).is_none(),
            "wrong secret"
        );
        assert!(verify(secret, "test-tool", 10_001, &t).is_none(), "expired");
        assert!(
            verify(secret, "other-tool", 1, &t).is_none(),
            "wrong audience"
        );
        assert!(
            verify(secret, "test-tool", 1, "garbage").is_none(),
            "malformed"
        );
        let mut no_ws = claims("test-tool", 10_000);
        no_ws.workspace.clear();
        assert!(
            verify(secret, "test-tool", 1, &mint(secret, &no_ws)).is_none(),
            "empty workspace would reach the unscoped store namespace"
        );
    }
}
