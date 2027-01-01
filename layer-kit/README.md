# Layer Kit

## Platform call context (`auth` feature)

`mint` and `verify` keep the original token bytes and `Claims` API. For a
consumer explicitly configured for v1, use `mint_v1` and `verify_v1` instead.
The same signed payload now contains `version: 1` and `context`, with the
original `claims` nested so old readers reject it rather than drop restrictions.
Never retry a failed v1 call with a legacy token. The existing HTTP scaffold
still uses the legacy API; this library change does not switch any route.

The platform must supply the authenticated `subject`, effective `grants`,
checked `scope` and `request_id` from its trusted call state, not tool inputs.
`claims.project` records origin only. Missing provenance does **not** select
`Scope::Workspace`: that requires a separate workspace-wide check. Use
`Scope::Project(id)` only for a confirmed project. If neither scope has been
confirmed, do not mint. Empty grants confer nothing. Do not pass the nested
claims alone to a legacy handler or store as an authorization decision.

Verification checks the signed fields, audience and expiry offline. It cannot
check revocation or membership. The receiving owner must bind the context to
the request, check the needed grants and scope, and recheck object access.

### Opt-in receiver (`server` feature)

`serve::v1::router(tool, secret, handler)` returns a separate Axum router for
single JSON-RPC `tools/call` requests at `POST /v1/mcp`. It does not bind a
socket or change `serve`, discovery, or any running layer. Use only on a
separate trusted local listener. Do not combine it with a legacy fallback.

The receiver requires one Bearer v1 token (remaining lifetime over zero and
at most 60 seconds) and one matching `X-Request-ID` (visible ASCII, no spaces).
Authentication failures return 401; malformed or unsupported frames return 400.
The signature does **not** bind the body. `Handler::authorize` receives the
actual normalized method (`test_read` → `test.read`), arguments and verified
context. Deny unknown methods, check effective grants and subject, and resolve
object membership in the owner's store against the verified workspace and
scope. Never derive authority from `project_id` arguments or provenance.
Denial returns 403 without dispatch. `dispatch` receives the same call; enforce
mutable permissions transactionally there. Offline verification alone cannot
establish revocation. Do not log tokens, arguments or results.

## Updating to 0.2.0

Before the first restart, back up every service's `{TOOL}_DB`. Migration 0002
irreversibly drops the unused `events` table and has no down migration.

Dropping the table does not shrink the database file. After the restart, run
`VACUUM` manually on each database if reclaiming disk space is desired; it is
intentionally not part of the transactional sqlx migration.

### Migration 0003: old rows land in the unscoped workspace

Migration 0003 confines every object to a tenant: the key becomes
`(workspace, kind, id)` and each row records the workspace/project of the
platform token that wrote it. Rows written before 0003 have no known owner, so
the migration moves them to workspace `''` — the unscoped namespace. No
platform token reaches it (`auth::verify` rejects an empty workspace), so after
the restart those objects look missing to every caller. Nothing is deleted;
the rows are still in the file.

To keep them, hand them to their owner once 0003 has run (`sqlite3
"$ENMA_DB"`, and so on for every `{TOOL}_DB`; back up first). The value is
the bare workspace UUID that the platform puts in the token's `workspace`
claim:

```sql
UPDATE OR IGNORE objects SET workspace = '<workspace-uuid>' WHERE workspace = '';
SELECT kind, id FROM objects WHERE workspace = '';
```

Adopted rows keep an empty `project`, so they become workspace-wide objects
visible to every project of that workspace. `OR IGNORE` skips a row whose
`(kind, id)` the workspace has already written since the upgrade: tenant data
is never overwritten, and the `SELECT` lists what stayed unscoped. This works
only if the database served one workspace before 0003. A database shared by
several workspaces kept no record of whose row was whose — assign those by
`kind`/`id` from your own records, or leave them unscoped.

## Strict structured output

Function tools opt in with `"strict": true`. Layer Kit preserves that flag for
both Responses and Chat Completions and closes every object schema recursively.
Tools without the flag are sent unchanged for compatibility with providers
that do not implement OpenAI strict schemas. Token-budget exhaustion and
invalid response schemas are distinguished by `AiError::kind()`, an explicit
field set by the constructor — never parsed from the message. Wrap with
`AiError::context()` to keep the kind; a body that fails to decode is a
transport fault (`Other`), not a schema error.

## AI protocols

`AiConfig.api_protocol` (wire value of `ai.api_protocol` or env
`OPENAI_API_PROTOCOL`) selects the provider dialect: `responses` (default),
`chat_completions` or `anthropic_messages`. An unknown value rejects the AI
config instead of falling back. `anthropic_messages` posts to
`{base}/v1/messages` (base is the bare host, default
`https://api.anthropic.com`; a trailing `/v1` is tolerated) with `x-api-key`
and `anthropic-version: 2023-06-01` instead of Bearer, always sends
`max_tokens`, and lifts `system` messages of an array input into the
top-level `system` field. `text` and `tool_use` blocks become outputs; a
`stop_reason` of `max_tokens` is an `OutputBudget` error. Prompt caching and
message batches are not supported here.
