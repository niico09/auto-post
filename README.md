# auto-post

A small engine and CLI that runs **HTTP workflows described in JSON**: chain
requests, pass values between them, and recover automatically when something
fails (for example, re-login when a JWT expires and retry).

The engine (`auto-post-core`) is a library; the CLI (`auto-post-cli`, binary
`auto-post`) is a thin layer on top. A UI is planned on the same crate.

## Concept

A project is a directory:

```
my-project/
  globals.json        optional, project-wide variables
  requests/*.json     reusable HTTP definitions
  workflows/*.json    ordered steps that bind requests together
```

The file name (without `.json`) is the request/workflow name.

**Request definitions vs. workflow bindings.** A request declares what it needs
(`inputs`) and what it produces (`outputs`). It never mentions globals or other
steps: templates inside a request can only read `{{inputs.*}}`. A workflow step
*binds* the request's inputs from whatever scope it wants. The same request can
therefore be used in two workflows without either contract leaking into the
other.

**Scopes** (readable in workflow templates as `{{scope.path}}`):

| Scope | Content | Lifetime |
| --- | --- | --- |
| `globals` | `globals.json`, `--global` overrides, values written by `set_global` | whole execution, shared and mutable |
| `locals` | the workflow's `locals` | one workflow run |
| `inputs` | the workflow's declared inputs | one workflow run |
| `steps.<id>` | outputs of earlier steps of this workflow | one workflow run |

Inside a request only `inputs` is available.

**Templates.** `"{{steps.login.token}}"` as the whole string keeps the JSON type
of the value (number, object, ...). Embedded in longer text
(`"Bearer {{inputs.token}}"`) values are stringified. A missing variable is an
error naming the path.

**Recovery.** A request step can declare `on_status`. When the response has that
status, the recovery workflow runs (it may update globals, e.g. store a new
token) and the failed step is retried with its bindings re-resolved, up to
`max` times. Any other non-2xx status without a policy fails the run.

## Manifest reference

Unknown fields are rejected everywhere.

### `globals.json`

A JSON object: `{ "base_url": "https://api.example.com", "user": "demo" }`.

### `requests/<name>.json`

```json
{
  "method": "POST",
  "url": "{{inputs.base_url}}/auth/login",
  "headers": { "Content-Type": "application/json" },
  "body": { "username": "{{inputs.username}}" },
  "inputs": { "base_url": {}, "username": {}, "page": { "default": 1 } },
  "outputs": { "token": { "from": "body", "path": "$.token" } }
}
```

* `method`: `GET`, `POST`, `PUT`, `PATCH`, `DELETE`, `HEAD`, `OPTIONS`. `url` is required.
* `headers` (string values) and `body` (any JSON, sent as JSON) are optional and
  may contain templates over `inputs`.
* `inputs`: an input without `default` is required.
* `outputs`: extractors, see below.

### Extractors

`{ "from": "body" | "header" | "status", "path": ... }`

* `body`: `path` is `$.a.b[0].c`; omitted means the whole parsed JSON body.
* `header`: `path` is the header name (case-insensitive); the value is a string.
* `status`: the numeric status code; `path` is ignored.

### `workflows/<name>.json`

```json
{
  "inputs": { "user": { "default": "demo" } },
  "locals": { "api": "{{globals.base_url}}" },
  "steps": [ ... ],
  "outputs": { "name": "{{steps.me.name}}" }
}
```

* `inputs`: same shape as request inputs. `locals`: values resolved at start over
  `globals` and `inputs`. `outputs`: templates resolved after the last step;
  they are what the CLI prints and what a calling step receives.

Each step has an `id` (unique in the workflow) and exactly one of `request` or
`workflow`:

```json
{
  "id": "me",
  "request": "get_profile",
  "with": { "base_url": "{{locals.api}}", "token": "{{globals.token}}" },
  "extract": { "status": { "from": "status" } },
  "set_global": { "token": "{{steps.me.token}}" },
  "on_status": { "401": { "run": "login", "then": "retry", "max": 1 } }
}
```

* `with`: input bindings (all required inputs must be bound; unknown ones are
  rejected). Values may be templates over `globals`, `locals`, `steps`, `inputs`.
* `workflow`: instead of `request`, calls a nested workflow; `with` maps its
  inputs and the step's outputs are that workflow's `outputs`. `extract` and
  `on_status` are not allowed on workflow steps. Workflow cycles are rejected.
* `extract`: extra outputs (request steps), overriding declared outputs with the
  same name.
* `set_global`: after the step succeeds, each value is resolved (the step's own
  outputs are visible as `steps.<id>.*`) and stored in `globals`.
* `on_status`: keyed by HTTP status. `run` is a workflow name that must not have
  required inputs; `then` is `retry` (the only action, default); `max` defaults
  to 1. Each status counts its own attempts; exceeding `max` fails the run.

## CLI

```
auto-post validate [--dir <project>] [--workspace <file>]
auto-post run <workflow> [--dir <project>] [--input KEY=VALUE]...
                         [--global KEY=VALUE]... [--verbose]
auto-post run <workflow> --workspace <file> --service <name> [--env <name>]
                         [--input KEY=VALUE]... [--global KEY=VALUE]... [--verbose]
```

* `--dir` defaults to the current directory. `--dir` and `--workspace` are
  mutually exclusive; `--service` is required with `--workspace`, and
  `--service`/`--env` require `--workspace`.
* `validate` prints `OK: ...` or the first error (unknown references, missing
  bindings, duplicate step ids, cycles, malformed JSON with the file path).
* `validate --workspace` validates every service and prints `OK: N service(s),
  0 problem(s)` when clean. Broken cross-service references and workspace-wide
  workflow cycles are structured problems, printed one per line as
  `service[/workflow[/step]]: message`; every problem is printed and the
  command exits `1`.
* `run` prints the workflow outputs as pretty JSON on stdout. In workspace
  mode `--service` selects the entry service and `--env` selects a workspace
  environment (otherwise `defaultEnvironment` applies).
* `--input` / `--global`: `VALUE` is parsed as JSON when valid (`3`, `true`,
  `{"a":1}`), otherwise used as a string. `--global` overrides `globals.json`
  (handy for secrets or per-environment URLs) and, in workspace mode, has the
  highest precedence.
* `--verbose` logs each request and status on stderr. Values of `Authorization`,
  `Cookie` (and their proxy/set variants) headers are masked as `***`. URLs are
  logged as written, so avoid secrets in query strings.
* HTTP requests time out after 30 seconds.
* Exit codes: `0` success, `1` validation or run failure, `2` usage error.

Try the example (the base URL is a placeholder, so `run` needs a real API; the
test suite runs it against a fake server):

```
cargo run -p auto-post-cli -- validate --dir examples/basic
cargo run -p auto-post-cli -- run profile --dir examples/basic \
    --global base_url=https://your-api.test --global password=secret --verbose
```

`examples/basic` shows globals, locals, a nested workflow (`profile` calls
`login`), `set_global` to share the login token, and a 401 recovery that re-runs
`login` and retries `get_profile`.

## Multi-service workspaces

A workspace file, `auto-post.workspace.json`, groups several auto-post project
directories under service names:

```json
{
  "version": 1,
  "services": [
    { "name": "auth", "path": "../auth", "hue": 265 },
    { "name": "orders", "path": "../orders", "hue": 195, "enabled": false }
  ],
  "globals": { "base_url": "https://api.example.com" },
  "environments": { "dev": { "base_url": "http://localhost:3000" } },
  "defaultEnvironment": "dev",
  "overrides": {
    "orders": {
      "globals": { "page_size": 50 },
      "environments": { "dev": { "base_url": "http://localhost:4000" } }
    }
  }
}
```

`version` must be `1` and unknown keys are rejected. Each service `name` is
unique and matches `[A-Za-z0-9][A-Za-z0-9_-]*` (no `:`); `path` is relative to
the workspace file (`..` is allowed, absolute paths are rejected) and must be
an auto-post project with `requests/` and `workflows/`. `hue` is 0-359 and
`enabled` defaults to `true` (disabled services stay listed but cannot be
targeted). `overrides` keys must name known services/environments, and
`defaultEnvironment` a known environment.

A run's initial globals are layered low to high: workspace `globals`; the
service's own `globals.json`; `overrides.<service>.globals`;
`environments.<env>` (`--env`, else `defaultEnvironment`);
`overrides.<service>.environments.<env>`; CLI `--global`. An unknown service,
disabled service or unknown environment is an error. During a run the globals
map is shared mutably by cross-service calls; a target service's `globals.json`
is not re-merged mid-run, and requests still see only `inputs`.

Step `request`, `workflow` and `on_status.<code>.run` references may be
qualified as `service:name` (split on the first `:`; an unqualified name stays
in the current service, and a service may qualify itself). Exact broken-ref
messages are `unknown service "auth" in reference "auth:login"`,
`service "auth" is disabled (reference "auth:login")`,
`unknown request "login" in service "auth"` and
`unknown workflow "login" in service "auth"`. Broken references and
workspace-wide workflow cycles are problems, not load failures: `validate
--workspace` reports them, and a run fails when it reaches the offending step.

```
auto-post validate --workspace auto-post.workspace.json
auto-post run main --workspace auto-post.workspace.json --service orders --env dev
```

## Postman-compatible collections

`auto-post-collection` implements the headless core of Postman: nested
collection folders, environments and secrets, inherited authentication,
declarative assertions, JavaScript pre-request/test scripts, and a collection
runner. It is exposed by `auto-post-cli`; there is no UI.

See `examples/postman/demo.postman_collection.json` and
`examples/postman/dev.postman_environment.json` for a complete example. Its
base URL is a placeholder, so use `--var base_url=https://your-api.test` or edit
the environment before running it against a real API.

### Collection import and export

The importer and exporter support **Postman Collection v2.1**
(`https://schema.getpostman.com/json/collection/v2.1.0/collection.json`).
Unknown Postman fields are ignored during import. Supported collection data
includes:

* Nested folders and requests, collection/folder variables, descriptions, and
  collection/folder/request events and authentication.
* `GET`, `POST`, `PUT`, `PATCH`, `DELETE`, `HEAD`, and `OPTIONS` methods
  (normalized to uppercase).
* URLs as strings or Postman URL objects, enabled/disabled headers, raw bodies
  with an optional raw language, and urlencoded bodies with enabled/disabled
  pairs.
* Bearer, Basic, API-key, and no-auth settings, plus
  `x-auto-post-assertions` on requests.

`collection export` reads a collection and writes canonical v2.1 JSON. The
importer and exporter preserve the supported collection model across a
round-trip; unsupported Postman features are not added by the exporter.

### Environments, variables, and secrets

Environment and globals files use Postman's environment JSON shape: `name` and
`values`, where each value has a `key`, any JSON `value`, a `type` of
`"default"` or `"secret"`, and an optional `enabled` flag. Values are enabled
by default. `_postman_variable_scope` may be `"environment"` or `"globals"`.

Template reads use this precedence, from highest to lowest:

```
local > environment > collection > globals
```

The last entry for a key wins within a scope. Folder variables overlay the
collection variables from the outermost folder to the innermost, so the
innermost value wins. `--var KEY=VALUE` overrides the environment scope; its
value is parsed as JSON when valid, just like `--global` for workflow runs.

Script writes to environment, globals, and collection variables persist for
the rest of the collection run, but are never written back to their files.
Local variables are new for each item.

Enabled, non-empty environment/global secrets are redacted as `***` in verbose
logs and resolved URLs in the report. Response `authorization`,
`proxy-authorization`, `cookie`, and `set-cookie` headers are also redacted.

### `{{variable}}` templates

Postman-style `{{name}}` placeholders (the name is trimmed) are resolved in
URLs, enabled header names and values, raw bodies, urlencoded keys and values,
and authentication fields.

* An unknown variable fails the item with ``unknown variable `<name>``.
* `{{}}` or a whitespace-only placeholder fails with
  `empty variable placeholder`.
* An opening `{{` without a closing `}}` is left literal.
* Strings are inserted as-is; null becomes an empty string; numbers, booleans,
  objects, and arrays use compact JSON.
* Substitution is not recursive: a `{{...}}` sequence inside an inserted value
  is not expanded again.

### Inherited authentication

Authentication is resolved along `collection -> outer folders -> inner folders
-> request`; the closest explicit setting wins. `noauth` disables inherited
authentication, while no setting anywhere means no authentication. Bearer and
Basic add an `Authorization` header. API keys can add either a header or a
percent-encoded query parameter. An explicit request header with the same name
(case-insensitive) always wins over generated authentication; an empty API-key
header name adds nothing.

### JavaScript scripts

Pre-request and test events run synchronously in a fresh embedded JavaScript
engine for each script. Scripts share variable scopes through the API, not JS
global state. An infinite or excessively long loop is stopped at the
1,000,000-iteration limit.

The supported API is:

* `pm.variables.get/set/unset/has/replaceIn`; `set` writes to local scope.
* `pm.environment`, `pm.globals`, and `pm.collectionVariables`, each with
  `get/set/unset/has` for that scope.
* Read-only `pm.request.method` and `pm.request.url`; `pm.request.headers`
  supports `get(name)`, `upsert({key, value})`, `add({key, value})`, and
  `remove(name)`.
* In test scripts, `pm.response` provides `code`, canonical `status`, `text()`,
  `json()`, `headers.get(name)`, and `responseTime` in milliseconds. It is
  `undefined` in pre-request scripts.
* `pm.test(name, fn)` records passed/failed tests. `pm.expect` supports `to`,
  `be`, `have`, and `not` chains with `equal`, `eql`, `above`, `below`,
  `include`, `property`, `a`/`an`, `lengthOf`, and the `true`, `false`, `null`,
  `undefined`, and `ok` flags.
* `console.log`, `console.warn`, and `console.error` append captured messages
  to the item's report logs.

For each request, pre-request scripts run from collection to outer folders,
inner folders, then the request. Templates and auth are then resolved and the
request is sent. Declarative assertions run after the response, followed by
test scripts from request to inner folders, outer folders, then collection. An
uncaught pre-request error aborts the item before sending; an uncaught test
error is reported while retaining tests already registered.

### Declarative assertions

A request can declare `x-auto-post-assertions`. Every assertion is evaluated,
even when an earlier one fails. For example:

```json
{
  "x-auto-post-assertions": [
    { "type": "status_equals", "value": 200 },
    { "type": "json_exists", "path": "$.token" },
    { "type": "header_contains", "name": "content-type", "value": "json" },
    { "type": "duration_below_ms", "value": 2000 }
  ]
}
```

The supported types are `status_equals` (`value`), `status_in` (`values`),
`json_exists` (`path`), `json_equals` (`path`, `value`), `body_contains`
(`value`), `header_equals` (`name`, `value`), `header_contains` (`name`,
`value`), and `duration_below_ms` (`value`). JSON paths use the same `$.a.b[0]`
syntax as workflow extractors; header lookup is case-insensitive.

### Runner report

A run prints a pretty JSON report with this shape:

```json
{
  "collection": "auto-post Postman demo",
  "passed": 1,
  "failed": 0,
  "items": [
    {
      "name": "Get profile",
      "path": ["Demo API", "Account", "Get profile"],
      "method": "GET",
      "url": "https://api.example.com/me",
      "response": {
        "status": 200,
        "headers": [{ "name": "content-type", "value": "application/json" }],
        "body": "{\"name\":\"demo\"}",
        "duration_ms": 12
      },
      "tests": [{ "name": "status equals 200", "passed": true, "error": null }],
      "logs": [],
      "error": null,
      "passed": true
    }
  ]
}
```

Requests run in document order (depth-first). `--folder` and `--item` filter
them by folder path or request name. `passed` and `failed` count items, not
individual tests. An item passes when it has no run error and all of its tests
pass; an HTTP error status alone does not fail an item without an assertion or
test that rejects it. Transport errors have `response: null` and an `error`.

### Collection CLI

```
auto-post collection run <collection.json> [--environment <file>] [--globals <file>]
    [--folder <name>]... [--item <name>]... [--var KEY=VALUE]... [--verbose]
auto-post collection export <collection.json> [--output <file>]
```

For example:

```
auto-post collection run examples/postman/demo.postman_collection.json \
    --environment examples/postman/dev.postman_environment.json \
    --folder "Demo API" --var base_url=https://your-api.test --verbose

auto-post collection export examples/postman/demo.postman_collection.json \
    --output normalized.postman_collection.json
```

`collection run` writes the report to stdout and verbose request logs to
stderr. `collection export` writes to stdout unless `--output` is given. Exit
codes are `0` for a successful export or a run with no failed items, `1` for a
failed item, file/import error, or run error, and `2` for invalid CLI
arguments. File/import errors are printed as `error: <message>` on stderr.

### Phase 1 limitations / not supported

* No UI and no `pm.sendRequest`; scripts are synchronous only.
* No Postman dynamic variables such as `{{$timestamp}}` or `{{$guid}}`.
* No `formdata`, `file`, or `graphql` body modes.
* No OAuth2, AWS, digest, or other authentication types beyond bearer, Basic,
  API key, and no-auth.
* No cookie jar.
* Duplicate enabled request headers are folded case-insensitively; the last
  header wins rather than preserving duplicates.
* No mock servers, monitors, generated documentation, or Postman cloud sync.
* No environment export and no write-back of runtime variable changes to
  collection, environment, or globals files.

## Development

```
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

The runner depends on the `HttpClient` trait, so workflows are tested with fake
transports and no network.

## Desktop app (work in progress)

`apps/desktop` is a [Tauri 2](https://tauri.app) app: a React + TypeScript
frontend and a Rust backend (`apps/desktop/src-tauri`) that calls
`auto-post-core`. The backend crate is not part of the root Cargo workspace,
so `cargo test --workspace` never builds WebKit or needs the frontend.

Its look follows the approved prototype in `design/prototype/`
(`auto-post-shell.html`).

Today the app can add project folders as services or open a multi-service
workspace. It lists every service in the sidebar and the service rail, opens
files from any service in editor tabs, and searches everything from the palette.
It shows the engine's validation problems per service.

Request files open in a request editor: edit the method, URL, headers, JSON
body, input defaults and output extractors, with `{{inputs.*}}` templates
highlighted. `Save` (`Ctrl+S`) validates the manifest through the engine and
writes the file; invalid edits and unknown fields are refused. `Send`
(`Ctrl+Enter`) executes the request through `auto-post-core` using the
service/workspace globals (including the resolved `base_url`) and the current
input values; required inputs without a value are prompted first. The response
panel shows status, duration, size, headers (credential headers masked) and a
JSON body tree where selecting any value proposes an extractor `$.path` that is
appended to the request outputs and persisted on save.

Workflow files open in the workflow builder: a visual pipeline of ordered steps
(service avatar, method or FLOW badge and the full `service:name` reference for
cross-service targets, `with` bindings, `set_global`, and the amber dashed
`on_status` recovery loop) with a step inspector, or the same document as JSON
in CodeMirror. The Calls picker lists every request and workflow in the open
workspace grouped by service and writes `service:name` for cross-service
targets; `with` bindings use `{{scope.path}}` templates and flag missing
required inputs; `on_status` edits status, recovery workflow, action and max
retries. `Save` (`Ctrl+S`) validates the manifest through the engine and writes
the workflow file; validation problems come from the real engine after edits,
highlight broken references in JSON mode, block running with a `Run blocked`
banner and link to Problems. The run view is not built yet.

Requirements: Rust, Node.js with pnpm, and the
[Tauri system dependencies](https://tauri.app/start/prerequisites/) (WebKitGTK
4.1 on Linux).

```
cd apps/desktop
pnpm install
pnpm tauri dev        # run the app
pnpm test             # frontend tests (vitest)
pnpm build            # typecheck + production frontend build
cd src-tauri && cargo test
```

Keyboard: `Ctrl+K` search everything, `Ctrl+P` go to file, `Alt+1..9` switch
service, `/` filter the sidebar, `Ctrl+W` close tab, `Ctrl+S` save the request
or workflow, `Ctrl+Enter` send the request.

## Roadmap

* Desktop app: run view, globals and environments, service map (see
  `odd/tasks/desktop-ui.md`).
* Structured run events (per step, per recovery) instead of request-level
  logging.
* More recovery actions beyond `retry`, and non-JSON bodies.
