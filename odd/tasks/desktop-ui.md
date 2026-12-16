# Feature: desktop-ui (auto-post)

Desktop app for auto-post built from the approved OpenDesign prototype (v3, multi-service workspace).
Branch `feat/desktop-ui`, worktree `~/.herdr/worktrees/auto-post/desktop-ui`. Delivery: ask-on-risk. Runners: `cargo test` (Rust), `pnpm test` (vitest, frontend).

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
Assumption (to confirm before T3): the engine format and resolution rules for workspaces are not designed yet.

### S6 Screens (from the prototype)
Request editor (send, response, click-JSON-to-extractor), workflow builder (visual + JSON), run view (timeline,
recovery, masked secrets, scope inspector), globals & environments, problems (grouped by service, jump to),
service map, first-run.

## Tasks
| ID | Specs | Route | Status | Commit |
|----|-------|-------|--------|--------|
| T1 | S1, S2, S3 | inline | done, pending commit | — |
| T2 | S4 (+S3) | inline | done (no env selector / run history yet: no engine data), pending commit | — |
| T3 | S5 (engine: workspace file + `service:name` refs) | inline | pending — needs design confirmation | — |
| T4 | S6 request editor + send | inline | pending | — |
| T5 | S6 workflow builder | inline | pending | — |
| T6 | S6 run view (needs structured run events in core) | inline | pending | — |
| T7 | S6 globals/envs, problems, service map, first-run | inline | pending | — |

T1: scaffold `apps/desktop` (Vite + React + TS) and `apps/desktop/src-tauri` (Tauri 2), style stack,
design tokens/theming/preferences, bundled fonts, prototype copied to `design/prototype/`.
T2: shell components wired to Tauri commands that open a project through `auto-post-core`.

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
- Next: re-run checks in the worktree, then split into reviewable commits under the herdr flow of this worktree;
  T3 needs workspace-format design confirmation.
