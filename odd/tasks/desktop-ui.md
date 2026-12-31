# Feature: desktop-ui (auto-post)

Desktop app for auto-post built from the approved OpenDesign prototype (v3, multi-service workspace).
Branch `feat/desktop-ui-part17` (fast-forwarded to `6ac41f9`), worktree `~/.herdr/worktrees/auto-post/desktop-ui`. Delivery: ask-on-risk. Runners: `cargo test` (Rust), `pnpm test` (vitest, frontend).

## Specs

### S1 Stack (user decision)
User (verbatim): "ninguna, procede con lo que me recomendaste" — answering which UI stack to use, after the
recommendation: Tauri + web frontend with React, Tailwind CSS v4, Radix UI + shadcn/ui, Motion, cmdk,
React Flow (xyflow), CodeMirror 6, Lucide, Sonner, TanStack Virtual, @fontsource (Geist + JetBrains Mono).
Avoid MUI / Ant Design / Chakra.

### S2 Visual reference
The approved prototype is the source of truth for look, motion and IA: "perfecto, me gusta como esta ahora".
Copied into `design/prototype/` (v3 `auto-post-shell.html`, plus v2 and v1 wireframe for history).
Design tokens (oklch colors, radii, control sizes, easing, durations), dark-first theme with light theme,
comfortable/compact density and a Reduce motion toggle that defaults to the system `prefers-reduced-motion`.
Fonts bundled offline (no Google Fonts at runtime).

### S3 Accessibility (carried from the prototype)
WCAG 2.2 AA contrast in both themes, visible focus rings, status always icon + text (never color only),
24px minimum targets, landmarks + skip link + one h1 per screen, aria-live status bar for run progress,
keyboard shortcuts (Ctrl+K palette, Ctrl+P go to file, Ctrl+Enter send, Ctrl+S save, Alt+1..9 services).

### S4 App shell
Service rail, sidebar with every service as a collapsible group (avatar initials + name + problem count, pin,
focus), sidebar filter (`/`), editor tab bar with service color dot, clickable breadcrumb
(workspace / service / file), command palette grouped by service, toasts, status bar.
Data comes from the real engine through Tauri commands (no mock data in the shipped app).

### S5 Multi-service workspace (user request)
User (verbatim): "Si tengo varios microservicios, deberia tener varios workspaces que deberian conectarse entre si.
entonces tengo que ir cambiando a cada rato de ahi, necesito una forma mas facil e intuitiva".
Prototype answer: `auto-post.workspace.json` groups services (each an existing auto-post project dir), shared
globals/environments with per-service overrides, cross-service step references `service:name`.
Confirmed design (L7):
- File `auto-post.workspace.json` at the workspace root, `version: 1` required, unknown keys rejected.
  `services[]`: `name` unique, `[A-Za-z0-9][A-Za-z0-9_-]*` (no `:`); `path` relative to the workspace file (`..`
  allowed, absolute rejected) and must contain `requests/` and `workflows/`; `hue` 0-359 (the prototype's `--sh`
  for avatar, rail dot and map node); `enabled` defaults true (disabled services list but are not targetable).
  Initials derive from the name. `globals`, `environments`, `defaultEnvironment`, `overrides.<service>.{globals,
  environments}` (keys must name known services/environments).
- Precedence for a run's initial globals, low -> high: workspace `globals`; the service's own `globals.json`;
  `overrides.<service>.globals`; `environments.<env>` (`--env`, else `defaultEnvironment`);
  `overrides.<service>.environments.<env>`; CLI `--global k=v`. Unknown service, disabled service or unknown
  env is an error.
- References `service:name` in step `request`, `workflow` and `on_status.<code>.run`; split on the first `:`;
  unqualified = current service; self-qualified allowed; `with` values stay templates. Exact messages:
  `unknown service "auth" in reference "auth:login"`; `service "auth" is disabled (reference "auth:login")`;
  `unknown request "login" in service "auth"`; `unknown workflow "login" in service "auth"`.
- Broken refs are problems, not load failures: `Workspace::validate()` returns structured problems for the
  desktop, CLI `workspace validate` prints them and exits non-zero, running one fails at that step. Cycle
  detection covers the workspace call graph, cross-service edges included.
- Runtime: a run is bound to (workspace, entry service, environment); the globals map seeds from the
  precedence above for the entry service and is shared mutably by cross-service calls; a target service's
  `globals.json` is not re-merged mid-run; requests still see only `inputs`.
- Core: `auto-post-core::workspace` (load, validate, problems, `initial_globals`, target resolution) with
  `Runner::new(project, http)` unchanged and `Runner::new_workspace(workspace, service, http)` added.
- CLI: `validate --workspace <file>`; `run <workflow> --workspace <file> --service <name> [--env <name>]`
  (`--dir` and `--workspace` mutually exclusive; `--env` requires `--workspace`); `--dir` behavior unchanged.
- Desktop (T3b): `open_workspace(path)` Tauri command returning real engine data; `open_service` stays; no mocks.

### S6 Screens (from the prototype)
Request editor (send, response, click-JSON-to-extractor), workflow builder (visual + JSON), run view (timeline,
recovery, masked secrets, scope inspector), globals & environments, problems (grouped by service, jump to),
service map, first-run.

## Tasks
| ID | Specs | Route | Status | Commit |
|----|-------|-------|--------|--------|
| T1 | S1, S2, S3 | inline | done, verified (L8) | 674a55e, 282d00f, fe2503e, 2940796..ce83155 |
| T2 | S4 (+S3) | inline | done, verified (L8) (no env selector / run history yet: no engine data) | e8e9abb, 95498b7, 53c27c9, bec173d |
| T3a | S5 (core workspace + runner `service:name` refs + CLI workspace surface) | inline | done, verified (L9); flow-gated commit pending | — |
| T3b | S5, S4 (Tauri `open_workspace` + desktop wiring) | inline | done, verified (L11); flow-gated commit pending | — |
| T4 | S6 request editor + send | inline | done, verified (L13); flow-gated commit pending | — |
| T5 | S6 workflow builder | inline | done, verified (L15); flow-gated commit pending | — |
| T6 | S6 run view (needs structured run events in core) | inline | pending | — |
| T7 | S6 globals/envs, problems, service map, first-run | inline | pending | — |

T1: scaffold `apps/desktop` (Vite + React + TS) and `apps/desktop/src-tauri` (Tauri 2), style stack,
design tokens/theming/preferences, bundled fonts, prototype copied to `design/prototype/`.
T2: shell components wired to Tauri commands that open a project through `auto-post-core`.
T3a: `auto-post-core::workspace` (file, validation/problems, precedence, runner cross-service resolution) then CLI
(`validate --workspace`, `run --workspace/--service/--env`), tests first.
T3b: Tauri `open_workspace` command + shell wired to real workspace data (rail, sidebar, problems).

## Log
- L1 (2026-12-14) user: "ninguna, procede con lo que me recomendaste"
- L2 Decision: `apps/desktop/src-tauri` is excluded from the root Cargo workspace (own Cargo.lock), so
  `cargo test --workspace` for the engine does not compile WebKit/Tauri and needs no frontend build.
- L3 Commits are gated by herdr-flow (`herdr-flow gate auto-post` must return 0 before committing).
- L4 T1+T2 evidence (2026-12-14): vitest 22 passed (preferences 4, workspace 12, shell integration 6;
  RED observed for preferences, workspace and resolveFile before GREEN); `tsc -b` ok; `vite build` ok;
  oxlint 2 warnings (react only-export-components on Provider+hook files, HMR only);
  src-tauri: fmt ok, clippy -D warnings ok, cargo test 4 passed; root: fmt ok, clippy ok, cargo test 143 passed.
  Not done: app never launched with `pnpm tauri dev` (no visual check), contrast not measured.
- L5 (2026-12-14) user: "tenias que hacerlo en un worktree aparte para no chochar con lo que esta en herdr-flow"
  Work moved to the herdr worktree. My earlier `git add -A` in the main checkout had also staged the uncommitted
  postman-core work (collection crate, cli/core changes, Cargo.lock, parts of Cargo.toml/README); it was restored to
  the main checkout (herdr diff hash back to 5e0ecc366f646950) and removed from this branch. The earlier claim that
  the root Cargo.lock was stale on main was wrong: those lock changes belong to postman-core.
- L6 (2026-12-19) Reconcile: `feat/desktop-ui-part17` (ce83155) was already an ancestor of
  `fix/postman-core-review-fixes` (6ac41f9), so the T1/T2 commits and all design-doc commits were already in the
  main line; nothing to rebase or merge, the worktree was only behind. User decision: keep working in the herdr
  worktree — `git merge --ff-only 6ac41f9` on `feat/desktop-ui-part17`. Commit evidence: T1 = 674a55e (Vite
  scaffold + preferences), 282d00f (design tokens, identity, service rail), fe2503e (Tauri 2 backend), 2940796..ce83155
  (prototype v1/v2/v3 copied to `design/prototype/`). T2 = e8e9abb (workspace model), 95498b7 (tabs/status bar),
  53c27c9 (sidebar, palette, top bar), bec173d (shell assembly + integration tests).
- L7 (2026-12-19) user: "a" — confirmed all of the T3 proposal items (a)-(d): schema, six-level precedence, ref
  rules (self-qualified allowed, broken refs as problems with hard error on run, workspace-wide cycle detection,
  shared mutable globals), CLI surface and the T3a/T3b split. S5 rewritten with the confirmed contract; T3 split
  into T3a (engine) and T3b (desktop).
- L8 (2026-12-30) T1/T2 closure verified on the delivered state (clean checkout at `6ac41f9`):
  root `cargo fmt --all --check` ok, `cargo clippy --workspace --all-targets -- -D warnings` ok,
  `cargo test --workspace` 150 passed; desktop `pnpm test` 34 passed (3 files), `pnpm build` ok, `pnpm lint`
  (oxlint) 2 warnings `react(only-export-components)` in `PreferencesContext.tsx` and `WorkspaceContext.tsx`
  (HMR only); src-tauri `cargo fmt --check` ok, `cargo clippy --all-targets -- -D warnings` ok, `cargo test`
  4 passed. App launched with `pnpm tauri dev`: compiled `target/debug/auto-post-desktop` and rendered the
  first-run shell (service rail, sidebar Workspace / 0 Services, "Every service, one workspace." card, top bar
  with search + Validate, status bar Ready); stopped after the check. S3 contrast measured on both themes:
  every text pair >= 4.5:1 and the focus ring >= 3:1 (min 5.51 focus/surface-2 light, 5.54 on-accent/accent-lo,
  5.64 muted/surface-3 light).
- L9 (2026-12-30) T3a CLI half verified: CLI `validate --workspace <file>` loads the workspace and prints
  `OK: N service(s), 0 problem(s)` or one structured problem per line (`service[/workflow[/step]]: message`)
  to stdout and exits 1; `run <workflow> --workspace <file> --service <name> [--env <name>]` loads the
  workspace, seeds globals with `Workspace::initial_globals` (plus CLI `--global` on top) and runs through
  `Runner::new_workspace`. `--dir` and `--workspace` are mutually exclusive; `--service` requires
  `--workspace`, `--workspace` requires `--service`, `--env` requires `--workspace` (usage errors exit 2);
  `--dir` default and behavior unchanged. README updated with the workspace schema, precedence, reference
  rules and CLI flags. Tests first: new black-box `crates/auto-post-cli/tests/workspace.rs` failed RED
  (5/7 failing) before implementation, then 7/7 passed GREEN; 2 args parse tests added. Evidence:
  `cargo fmt --all --check` ok; `cargo clippy --workspace --all-targets -- -D warnings` ok;
  `cargo test --workspace` 173 passed / 0 failed (core 64, collection 74, cli 35: 11 unit + 5 cli +
  9 collection + 3 example_workflow + 7 workspace). No deviation from the task. Commit pending: per L3 /
  herdr-flow rule, no commit until `herdr-flow gate auto-post@feat/desktop-ui-part23` returns 0; the diff
  also holds this task document update.
- L10 (2026-12-30) T3a round 1 review fixes applied: extracted shared HTTP test server helpers
  (`serve`, `spawn_server`, `TestServer`, `RecordedRequest`, `write_response`) to
  `crates/auto-post-cli/tests/common/mod.rs` and reused from `tests/collection.rs` and
  `tests/workspace.rs`; added private `project_dir` helper in `cli/src/commands.rs` for the duplicated
  `--dir` default; CLI tests now assert exact clean-workspace stdout `OK: 1 service(s), 0 problem(s)\n`
  with empty stderr, cover `--global` overriding the selected environment and `defaultEnvironment`
  fallback without `--env`. Evidence: `cargo fmt --all --check` ok;
  `cargo clippy --workspace --all-targets -- -D warnings` ok; `cargo test --workspace` 175 passed / 0
  failed (core 64, collection 74, cli 37: 11 unit + 5 cli + 9 collection + 3 example_workflow + 9
  workspace). Still uncommitted (flow gate).
- L11 (2026-12-30) T3b verified: Tauri `open_workspace(path)` loads the workspace file through
  `auto_post_core::workspace::load_workspace` and returns `path`, services (`name`, `dir`, `hue`,
  `enabled`, plus requests/workflows from `catalog::read_service`), workspace problems
  (`service`, `workflow`, `step`, `message`), `environments` and `defaultEnvironment`; `open_service`
  is unchanged and both commands are registered. Rust tests first: 3 new `workspace` tests over a
  temp workspace fixture (services/problems/environments, non-file path, version load error) failed
  RED at the stub (2/7), then 7/7 passed GREEN. Desktop wiring: `WorkspaceState` tracks workspace
  metadata and active view (`files`/`problems`), `mapWorkspace` attaches workspace problems to their
  owning service, `serviceHue`, `problemsByService` and `problemTarget` selectors added; the shell
  loads/refreshes/persists a workspace (`auto-post.workspace`, picker in Welcome, sidebar toolbar and
  palette), uses workspace hues for rail/sidebar/tabs/breadcrumb avatars and marks disabled services,
  adds the Problems view grouped by service (every service listed, explicit "No problems", jump to
  the offending workflow), and palette service groups/commands use workspace data; the TopBar
  Validate button revalidates the workspace when one is open. Tests first for mapping/selectors/
  shell. Evidence: desktop `pnpm test` 43 passed (3 files), `pnpm build` ok, `pnpm lint` (oxlint) same
  2 pre-existing `react(only-export-components)` warnings (PreferencesContext, WorkspaceContext);
  src-tauri `cargo fmt --check` ok, `cargo clippy --all-targets -- -D warnings` ok, `cargo test`
  7 passed; root `cargo fmt --all --check` ok, `cargo clippy --workspace --all-targets -- -D warnings`
  ok, `cargo test --workspace` 175 passed (core 64, collection 74, cli 37). No deviation from the
  task. Commit pending per L3 / herdr-flow: no commit until
  `herdr-flow gate auto-post@feat/desktop-ui-part26` returns 0; the diff also holds this task
  document update.
- L12 (2026-12-30) T3b round 1 QA/review fixes applied: added reducer tests for surviving
  tabs/layout and `workspaceCleared` plus a Validate-with-workspace AppShell test; ProblemsView
  Jump buttons now include step and problem index in `aria-label`; `FileView` passes the workspace
  hue to its avatar; validation action extracted to shared `useValidate` hook used by TopBar and
  ProblemsView; `problemTarget` now resolves from the given `ServiceSummary` instead of a global
  name lookup; renamed the local problems map in `mapWorkspace`; extracted `resolve_existing` in
  src-tauri `lib.rs`; AppShell tests reuse `fakeGateway` overrides; removed unused `.filters` CSS.
  Evidence: desktop `pnpm test` 46 passed (3 files), `pnpm build` ok, `pnpm lint` same 2
  pre-existing `only-export-components` warnings; src-tauri `cargo fmt --check` ok,
  `cargo clippy --all-targets -- -D warnings` ok, `cargo test` 7 passed; root `cargo fmt --all
  --check` ok, `cargo clippy --workspace --all-targets -- -D warnings` ok, `cargo test --workspace`
  175 passed. No deviation from the task. Commit remains pending per L3 / herdr-flow.
- L13 (2026-08-27) T4 verified: `RequestEditor` replaces the read-only placeholder for
  request files. Editor: method/URL/headers/body/inputs defaults/outputs, template
  highlighting (`{{inputs.*}}`), resolved `base_url` value+source from service/workspace
  globals, Save (`Ctrl+S`) validates the candidate with `RequestDef` (unknown fields
  rejected) plus project workflow bindings before writing and confines paths to
  `requests/<name>.json`; file problems come from the engine's service problems/reload.
  Send (`Ctrl+Enter`) prompts missing required inputs (except `base_url` satisfied by the
  global), calls new Tauri `send_request` which resolves service/workspace globals and
  runs the current definition through new core `runner::send_request` /
  `Runner::send_request`; response panel has status pill, ms, bytes, Body JSON tree
  (every leaf button → extractor `$.path` with name → outputs, persisted on Save),
  Headers tab with credential headers masked, Sending… state, controlled validation and
  transport errors. Gateway: `readRequest`/`saveRequest`/`sendRequest` added to
  `WorkspaceGateway` + `tauriGateway`; Tauri commands `read_request`, `save_request`,
  `send_request`; core `Workspace::resolve_global` for the base_url source. Tests first
  where practical: desktop `pnpm test` 62 passed (6 files; +16 new editor/selector/
  gateway/component tests), `pnpm build` ok, `pnpm lint` same 2 pre-existing
  `react(only-export-components)` warnings (PreferencesContext, WorkspaceContext);
  src-tauri `cargo fmt --check` ok, `cargo clippy --all-targets -- -D warnings` ok,
  `cargo test` 14 passed (+7 request read/save/send/path/workspace tests with a local
  test server, no public network); root `cargo fmt --all --check` ok,
  `cargo clippy --workspace --all-targets -- -D warnings` ok, `cargo test --workspace`
  178 passed (core 67, collection 74, cli 37). README updated (request editor, Ctrl+S,
  Ctrl+Enter, roadmap). Design/security decisions recorded outside the repo in the flow
  implementation notes. Tauri app not launched interactively. Commit pending per L3 /
  herdr-flow: no commit until the flow gate for this worktree returns 0; the diff also
  holds this task document update.
- L14 (2026-08-27) T4 round 1 QA/review fixes applied: POST/PUT/PATCH with empty
  `bodyText` now serialize without `body` (round-trip test added); Send filters
  `inputValues` to declared inputs (`declaredInputValues`) and editing the draft clears an
  open prompt (send -> edit inputs -> send test added); Tauri `read_request` exposes
  `injectedInputs` from the same helper `send_request` uses and `missingInputs` consumes it;
  `resolve_request_file` rejects symlinks on `requests` and the file and requires canonical
  parent `requests/` plus matching file name (read/save symlink tests added); `save_request`
  resolves globals before writing (failed-save test leaves original unchanged); core
  `Workspace::initial_globals`/`resolve_global` share one ordered `global_layers` helper;
  `request.rs` deduplicates target resolution (`resolve_request_target`) and uses a
  `ValidationMode` enum; `RequestEditor` split into sibling `Tabs`, `HeadersPanel`,
  `BodyPanel`, `InputsPanel`, `OutputsPanel`, `InputPrompt`, `ResponsePanel` components
  with pure draft mutation helpers in `editor.ts`; dead UI `maskHeaderValue` removed (gateway
  masks response headers), `identity`/`serviceStyle` moved to `src/shared`, unused
  `.tab-ink`/`.masked` CSS removed. Evidence: desktop `pnpm test` 65 passed (6 files),
  `pnpm build` ok, `pnpm lint` same 2 pre-existing warnings; src-tauri `cargo fmt --check`
  ok, `cargo clippy --all-targets -- -D warnings` ok, `cargo test` 16 passed; root
  `cargo fmt --all --check` ok, `cargo clippy --workspace --all-targets -- -D warnings` ok,
  `cargo test --workspace` 178 passed (core 67, collection 74, cli 37). Still uncommitted
  per L3 / herdr-flow gate.
- L15 (2026-12-31) T5 verified: the workflow builder replaces the read-only
  `FileView` placeholder (removed). `WorkflowEditor` loads/saves through new Tauri
  `read_workflow`/`save_workflow`/`validate_workflow` commands: view head has
  service avatar/name/path (`workflows/<name>.json`), Visual | JSON mode toggle
  and Save (`Ctrl+S`); visual pipeline shows ordered step cards with target
  method/FLOW badge, service identity, full `service:name` + target hue band and
  avatar for cross-service steps (plus `crosses into <service>` connectors),
  `with` chips, `extract`, `set_global` summary, amber dashed `on_status`
  recovery loop with text label, Outputs and Add step; selecting a step opens
  the inspector with Calls picker listing every workspace request/workflow
  grouped by service (picking another service writes `service:name`), `with`
  bindings using real `{{scope.path}}` templates with scope picker and required
  validation, `on_status` status/run/then/max fields (`then` only `retry`, the
  core's only recovery action) and `set_global` summary; JSON mode edits the same
  document in CodeMirror JSON in sync with visual mode, highlights engine bad
  references and lists engine problems; the Run blocked gate banner shows the
  problem count + View problems while validation problems exist and no run is
  faked. Edits keep the manifest shape valid (unknown fields rejected on parse
  and save); validation problems come from the real engine (`validate_workflow`
  after every valid edit; `validate_parts` + `Workspace::validate_workflow_candidate`
  in core). Rust tests first: core candidate-validation tests + 11 src-tauri
  workflow tests failed RED at stubs then passed; temp workspace fixtures cover
  read/save/validate, catalog/globals keys, path/symlink confinement, save
  rollback and real cross-service/cycle/binding problems. Desktop vitest covers
  workflow model parse/serialize and edits, cross-service ref formatting,
  gateway mapping and WorkflowEditor components. Evidence: root
  `cargo fmt --all --check` ok, `cargo clippy --workspace --all-targets -- -D warnings`
  ok, `cargo test --workspace` 186 passed (core 75, collection 74, cli 37);
  desktop `pnpm test` 97 passed (9 files), `pnpm build` ok, `pnpm lint` only the
  2 pre-existing `react(only-export-components)` warnings (PreferencesContext,
  WorkspaceContext); src-tauri `cargo fmt --check` ok, `cargo clippy --all-targets
  -- -D warnings` ok, `cargo test` 27 passed (+11 workflow). README updated
  (workflow builder, Ctrl+S, roadmap). Design/security decisions recorded outside
  the repo in the flow implementation notes. Tauri app not launched
  interactively. Commit pending per L3 / herdr-flow: no commit until the flow
  gate for this worktree returns 0; the diff also holds this task document
  update.
- L16 (2026-12-31) T5 round 2 QA/review fixes applied: request step output scopes now
  union declared request outputs with `step.extract` (extract override);
  `default: null` inputs normalize to required like the core; engine problems now
  carry a structured `reference` field through core `ManifestProblem` /
  `WorkspaceProblem` / Tauri `WorkflowProblem`, replacing message regex parsing
  and highlighting disabled-service refs too; `filterProblems` keeps neighbour
  cross-service cascade problems that target the edited workflow; workspace
  `save_workflow` rejects local and cross-service cycles and validates the
  local fallback when the service is outside the workspace; invalid JSON drafts
  block visual mutations/Inspector and are never overwritten; indexed scope paths
  (`globals.obj.a[1]`) wrap correctly. Review refactors: shared Tauri
  `service.rs` path/conflict/parts helpers used by request + workflow backends;
  single grouped picker builder and shared `hueForService`; shared
  `collect_failures` validation collector + `WorkspaceProblem::from_manifest`;
  removed dead `Then` select/fallbacks/guard and deduplicated catalog helpers.
  Evidence: root `cargo fmt --all --check` ok, `cargo clippy --workspace
  --all-targets -- -D warnings` ok, `cargo test --workspace` 186 passed (core 75,
  collection 74, cli 37); desktop `pnpm test` 100 passed (9 files), `pnpm build`
  ok, `pnpm lint` only the 2 pre-existing `react(only-export-components)`
  warnings; src-tauri `cargo fmt --check` ok, `cargo clippy --all-targets --
  -D warnings` ok, `cargo test` 28 passed (+12 workflow). No commit per L3 /
  herdr-flow gate; this diff includes the task document update.
- L17 (2026-12-31) T5 round 3 QA/review fixes applied: `filterProblems` keeps
  same-service sibling problems whose structured `reference` targets the edited
  workflow (`name` or `service:name`) plus neighbour breakage, and cycle
  problems now carry a structured reference from core (candidate member when it
  closes the cycle) instead of message parsing; concurrent edits during an
  in-flight save are preserved (`draftSeq`/latest-draft refs), stale save
  responses only refresh workspace metadata, and validation is invalidated and
  relaunched for the kept draft (test with pending save + edit); workflow
  read/validate/save reject names containing `:` and `load_named_dir` checks the
  name before skipping the override; shared `service.rs` now owns workspace
  service lookup used by request + workflow backends, collapsing the duplicate
  local save branches; single `COMMON_HTTP_STATUSES` constant; `.rule-label`
  CSS; minor editor cleanups (method, scope-path regex reuse, `then` const).
  Evidence: root `cargo fmt --all --check` ok, `cargo clippy --workspace
  --all-targets -- -D warnings` ok, `cargo test --workspace` 186 passed (core 75,
  collection 74, cli 37); desktop `pnpm test` 101 passed (9 files), `pnpm build`
  ok, `pnpm lint` only the 2 pre-existing `react(only-export-components)`
  warnings; src-tauri `cargo fmt --check` ok, `cargo clippy --all-targets --
  -D warnings` ok, `cargo test` 29 passed. No commit per L3 / herdr-flow gate;
  this diff includes the task document update.
- L18 (2026-12-31) T5 round 4 QA/review fixes applied: problems now expose a
  structured `kind` (`reference`/`binding`/`duplicate`/`cycle`) plus `cycle`
  members in core/Tauri/frontend; standalone cycle validation returns all cycle
  members (`a -> main -> a` includes `main`), so editing `main` shows the cycle
  and Run blocked (and `save_workflow` detects candidate cycles by kind/members,
  not message prefix); `extractBadReferences` ignores step-less problems;
  `stepProblems` scopes cards to the current service/workflow/step so external
  cascade problems with the same step id no longer mark healthy cards. Evidence:
  root `cargo fmt --all --check` ok, `cargo clippy --workspace --all-targets --
  -D warnings` ok, `cargo test --workspace` 186 passed (core 75, collection 74,
  cli 37); desktop `pnpm test` 103 passed (9 files), `pnpm build` ok, `pnpm lint`
  only the 2 pre-existing `react(only-export-components)` warnings; src-tauri
  `cargo fmt --check` ok, `cargo clippy --all-targets -- -D warnings` ok,
  `cargo test` 30 passed. No commit per L3 / herdr-flow gate; this diff includes
  the task document update.
- Next: T6 — S6 run view (needs structured run events in core).
