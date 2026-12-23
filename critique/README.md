# Critique

Critique evaluates a supplied snapshot deterministically. The library reads no
database, checkout or network and makes no writes. Findings are advisory.
They grant no permissions, publish no decisions and do not replace independent review.

## Run

From this directory, set `CRITIQUE_PLATFORM_SECRET` to a shared secret from
your secret store, then run `cargo run --locked -p critique-server`.
The server binds to 127.0.0.1. `CRITIQUE_PORT` defaults to 8095 and
`CRITIQUE_VERSION` defaults to the crate version. Without a secret MCP is closed.

- `GET /healthz` returns service, status, version and build SHA.
- `GET /v1/contract` returns public `layer.v1` metadata, MCP protocol version
  and tool names. Both GET endpoints are open.
- `POST /v1/mcp` accepts JSON-RPC 2.0 with a Bearer token from
  `layer_kit::auth::mint` scoped to tool `critique`, workspace and optionally
  the snapshot project. Use `tools/call` with `critique_contract` and empty
  arguments for `contract_version`, `max_tasks` and `limits`.

## Evaluate

Example request for `critique_evaluate`:

```json
{
  "jsonrpc": "2.0", "id": 1, "method": "tools/call",
  "params": {
    "name": "critique_evaluate",
    "arguments": {
      "snapshot": {
        "contract_version": "critique.v1",
        "plan_id": "plan1", "project_id": "p1", "plan_revision": "r1",
        "success_criteria": ["Review recorded"],
        "tasks": [{"title": "Review", "status": "todo", "depends_on": ["a"]}],
        "cancelled_task_ids": ["tsk_a"],
        "policy": {"no_code": false, "lenses": null},
        "code": {"mode": "unknown"}
      }
    }
  }
}
```

The result in `result.structuredContent` is also provided as JSON text.
Invalid arguments set `result.isError` to true.

```json
{
  "contract_version": "critique.v1", "plan_revision": "r1",
  "findings": [{
    "lens": "resilience", "key": "blocked_task",
    "title": "An unfinished task depends on a cancelled task. Check the fallback."
  }],
  "coverage": "unknown", "test_execution": "unknown"
}
```

All snapshot fields except `lenses` are required. Extra fields are rejected.
Limits are 500 tasks, 160 characters per identifier, revision, status or
title, and 40,000 per success criterion. Blank criteria count as absent.
An empty task list means no work items. A todo or in_progress task requires
plan criteria. This snapshot has no subplans or task acceptance evidence.
Use project-wide cancelled IDs, including prerequisites outside the plan.

`code.mode` may be `unknown`, `not_applicable` or `observed`. The last requires
a full 40- or 64-digit hexadecimal `commit` and three booleans
`tracked_dotenv`, `npm_without_lock` and `repeated_source_blob`. Coverage is
`self_reported` for observations, otherwise the supplied mode, with `unknown`
becoming `not_applicable` under `no_code`. Test execution is always unknown.

Omitted or null lenses enable all checks. An empty list silences them.
Observations require `no_code: false` and at least one enabled code lens
(security, env or reuse). The first three enabled findings are returned in
order of tracked .env (security), missing lockfile (env), cancelled prerequisite
(resilience), missing criteria (verification), copied source and duplicate
titles (reuse), empty plan (decomposition).
