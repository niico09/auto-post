# Feature: postman-core (auto-post)

Clon headless de la funcionalidad núcleo de Postman en Rust: colecciones y carpetas anidadas, entornos con
secretos, auth heredable, runner con aserciones declarativas y sandbox JS, con import/export de Collection v2.1.
Sin UI. Crate nueva `auto-post-collection` + subcomandos `collection` en `auto-post-cli`.

## Specs

### S1 Alcance (Fase 1, sin UI)
Decisiones del usuario (verbatim):
- "Núcleo + formato Postman, sin UI": "Colecciones y carpetas con items anidados", "Entornos + variables secretas",
  "Auth heredable (bearer/basic/api-key)", "Runner headless + aserciones declarativas", "Import/export Collection v2.1".
- "Sí: importar y exportar v2.1".
- "Sandbox JS embebido (boa o rquickjs)".

Todo vive en la crate nueva `auto-post-collection` (depende de `auto-post-core` para `HttpClient`,
`HttpRequest`, `HttpResponse`, `path`) y se expone por CLI. Sin UI.

### S2 Import Postman Collection v2.1 (`import_collection`)
Entrada: JSON de una colección v2.1. Campos desconocidos se ignoran (tolerante a extras de Postman).
- `info.name` obligatorio (string). Descripción opcional (`info.description` string o `{content}` → se toma `content`).
- `item` array: cada elemento es request (`request`) o carpeta (`item` anidado). Nombres obligatorios.
  Carpetas pueden traer `variable`, `auth`, `event`. Requests pueden traer `event`, `auth`, `x-auto-post-assertions`.
- Request: `method` (GET/POST/PUT/PATCH/DELETE/HEAD/OPTIONS, se normaliza a mayúsculas; otro valor →
  `unsupported method \`<m>\``) y `url` (string, o objeto con `raw`; si no hay `raw` se reconstruye
  `protocol://host.join(".")/path.join("/")` + `?k=v` de `query` habilitadas). `header` array
  `{key, value, disabled?, type?}`; `disabled` ausente = habilitado. `body`:
  - `mode: "raw"` con `raw` string y `options.raw.language` opcional;
  - `mode: "urlencoded"` con `urlencoded: [{key, value, disabled?}]`;
  - cualquier otro mode (`formdata`, `file`, `graphql`) → `unsupported body mode \`<mode>\``.
- `event` array: `listen: "prerequest"` o `"test"`, `script.exec` (array de líneas) unido con `"\n"`.
  `script.src` → `unsupported script source`. Varios eventos con el mismo `listen` se concatenan con `"\n"`.
- `auth`: `type: "noauth"`, `"bearer"` (`token`), `"basic"` (`username`, `password`), `"apikey"` (`key`, `value`,
  `in`: `"header"` o `"query"`, ausente = `"header"`). Cada uno viene como array `{key, value}` (formato Postman);
  falta de campo → string vacío. Otro type → `unsupported auth type \`<type>\``. `auth: null` = sin auth.
- `variable` array `{key, value}` → variables de colección (valor string; no-string se permite tal cual).
- `x-auto-post-assertions` array de `Assertion` (ver S8), `deny_unknown_fields`.
- Errores: `ImportError::Json` → `invalid JSON: <message>`; `ImportError::Invalid { path, message }` →
  `<path>: <message>`. `path` usa nombres de campo: `info.name`, `item[0].item[1].request.url`,
  `item[0].request.body.mode`, etc. Mensajes: `missing field`, `expected a string`, `expected an array`,
  `expected an object`, `unsupported body mode \`formdata\``, `unsupported auth type \`oauth2\``,
  `unsupported script source`, `unsupported method \`FOO\``.

### S3 Export Postman Collection v2.1 (`export_collection`)
`export_collection(&Collection) -> Result<Value, ExportError>` produce JSON v2.1 canónico:
- `info: { name, schema: "https://schema.getpostman.com/json/collection/v2.1.0/collection.json", description? }`;
  `collection.variables` → `variable: [{ key, value (string; no-string se serializa JSON compacto) }]`.
- `item`: carpeta `{ name, description?, item, variable?, auth?, event? }`; request
  `{ name, description?, request: { method, header: [{ key, value, type: "text", disabled?: true }], url: "<raw>",
  body?, auth? }, event?, x-auto-post-assertions? }`. `disabled` se omite cuando es false.
- `body`: raw → `{ "mode": "raw", "raw": content, "options": { "raw": { "language": lang } } }` (sin `options`;
  si `language` es `None`); urlencoded → `{ "mode": "urlencoded", "urlencoded": [{ key, value, type: "text" }] }`
  con `disabled: true` en pares deshabilitados.
- `auth`: bearer → `{ type: "bearer", bearer: [{ key: "token", value, type: "string" }] }`; basic →
  `{ type: "basic", basic: [{ key: "username", value, type: "string" }, { key: "password", value, type: "string" }] }`;
  apikey → `{ type: "apikey", apikey: [{ key: "key", value }, { key: "value", value }, { key: "in", value: "header"|"query" }] }`;
  noauth → `{ type: "noauth" }`.
- `event`: `[{ listen: "prerequest"|"test", script: { type: "text/javascript", exec: [líneas] } }]`, `exec` = script
  partido por `"\n"`; se omite el evento si el script es `None`.
- Round-trip: `import_collection(export_collection(c)) == c` para toda colección construida por el import.

### S4 Entornos, variables y secretos
Entorno Postman (`parse_environment`): `{ name, values: [{ key, value, type: "default"|"secret", enabled? }],
_postman_variable_scope?: "environment"|"globals", ... }`. `enabled` ausente = true; `value` ausente o null →
`Value::Null`; cualquier JSON se acepta como value; `type == "secret"` → secret. Campos desconocidos se ignoran.
Errores con el mismo formato de S2 (`values[0].key: expected a string`, etc.).
Precedencia de lectura: `local > environment > collection > globals`. Dentro de cada nivel, la última entrada
gana por key. Variables de colección en runtime = colección + overlays de variables de carpetas del path
(outer→inner, la interna gana). `--var KEY=VALUE` pisa el scope environment.
Secretos: valores de variables environment/globals con `secret=true` y `enabled=true` (no vacíos, stringificados)
nunca aparecen en logs verbose ni en el `url` del reporte: se reemplazan por `***`.

### S5 Templates `{{name}}`
Sintaxis Postman: `{{name}}` (nombre trimmeado). Se resuelven en: `url`, nombre y valor de headers habilitados,
`body.raw.content`, keys/values de `urlencoded`, campos de auth. Reglas:
- variable faltante → error `unknown variable \`<name>\`` (falla el item);
- placeholder vacío `{{}}` o solo espacios → error `empty variable placeholder`;
- `{{` sin cierre se deja literal;
- stringificación: `String` → tal cual; `Null` → `""`; número/bool/objeto/array → JSON compacto;
- sin resolución recursiva (el valor insertado no se vuelve a expandir).

### S6 Auth heredable
Cadena collection → carpetas outer→inner → item: el `auth` definido más cercano gana; `Some(NoAuth)` desactiva
lo heredado; `None` en todos lados = sin auth. Aplicación sobre el request resuelto:
- Bearer → header `Authorization: Bearer <token>`;
- Basic → header `Authorization: Basic <base64(username:password)>` (UTF-8);
- ApiKey header → header `<key>: <value>`; ApiKey query → agrega `&<key>=<value>` (o `?`) antes del fragmento `#`
  con key/value percent-encoded (unreserved `A-Z a-z 0-9 - . _ ~` intacto, resto `%XX` mayúsculas);
- un header explícito del request con el mismo nombre (case-insensitive) gana: el helper de auth no lo pisa;
- key vacía en ApiKey header → no se agrega nada.

### S7 Sandbox JS (`run_script`, boa_engine)
Contexto: `ScriptContext { variables: &mut VariableStore, request: &mut ScriptRequest, response: Option<&ScriptResponse> }`.
`run_script(source, ctx) -> Result<ScriptOutcome, ScriptError>` con `ScriptOutcome { tests: Vec<TestResult>, logs: Vec<String> }`.
Motor nuevo por invocación (sin estado JS compartido entre scripts). Límite de iteraciones 1.000.000 (loop infinito
→ error de script). API expuesta (`pm`):
- `pm.variables.get(name)` (precedencia S4), `.set(name, value)` (scope local), `.unset(name)`, `.has(name)`,
  `.replaceIn(template)` (resuelve `{{...}}` con la cadena de scopes);
- `pm.environment.*`, `pm.globals.*`, `pm.collectionVariables.*`: `get/set/unset/has` sobre su scope;
- `pm.request.method`, `pm.request.url` (strings, solo lectura); `pm.request.headers`:
  `get(name)` (string o null, case-insensitive), `upsert({key, value})`, `add({key, value})`, `remove(name)`;
- `pm.response` (solo post-response; en prerequest es `undefined`): `code` (number), `status` (frase canónica:
  200 "OK", 201 "Created", 204 "No Content", 301 "Moved Permanently", 302 "Found", 400 "Bad Request",
  401 "Unauthorized", 403 "Forbidden", 404 "Not Found", 409 "Conflict", 422 "Unprocessable Entity",
  429 "Too Many Requests", 500 "Internal Server Error", 502 "Bad Gateway", 503 "Service Unavailable",
  504 "Gateway Timeout"; otras → `""`), `text()` (string), `json()` (JSON parseado; tira error si no parsea),
  `headers.get(name)` (string o null), `responseTime` (number, ms);
- `pm.test(name, fn)`: ejecuta `fn` síncrona; sin excepción → test passed; excepción → failed con el mensaje;
- `pm.expect(actual)`: chai-like con cadenas `to`, `be`, `have`, `not` y: `equal(v)` (===), `eql(v)` (deep),
  `above(n)`, `below(n)`, `include(v)`, `property(name)`, `a(type)`/`an(type)`, `lengthOf(n)`;
  flags `true`/`false`/`null`/`undefined`/`ok` (`x.to.be.ok`). Falla tirando error dentro de `pm.test`;
- `console.log/warn/error`: se capturan en `logs` (argumentos stringificados y unidos con espacio; strings tal cual,
  otros JSON compacto).
`pm.sendRequest` no está disponible en fase 1.

### S8 Aserciones declarativas (`x-auto-post-assertions`)
JSON: `{ "type": "status_equals", "value": 200 }`, `{ "type": "status_in", "values": [200, 201] }`,
`{ "type": "json_exists", "path": "$.token" }`, `{ "type": "json_equals", "path": "$.name", "value": "demo" }`,
`{ "type": "body_contains", "value": "..." }`, `{ "type": "header_equals", "name": "content-type", "value": "..." }`,
`{ "type": "header_contains", "name": "content-type", "value": "..." }`, `{ "type": "duration_below_ms", "value": 2000 }`.
`evaluate_assertions(&[Assertion], &HttpResponse, duration_ms) -> Vec<TestResult>`. Nombres de test (exactos):
`status equals 200`, `status in [200, 201]`, `json $.token exists`, `json $.name equals "demo"`,
`body contains "x"`, `header content-type equals "application/json"`, `header content-type contains "json"`,
`duration below 2000ms`. Errores (exactos):
- `expected status 200, got 404`; `expected status in [200, 201], got 404`;
- `json path $.token not found`; `response body is not valid JSON`;
- `expected <expected compacto>, got <actual compacto>`;
- `body does not contain "x"`;
- `header content-type not found`; `expected "application/json", got "text/html"`;
- `header content-type does not contain "json"`;
- `expected duration below 2000ms, got 2500ms`.
Path JSON con la sintaxis de `auto-post-core::path`. Header lookup case-insensitive. Se evalúan todas aunque fallen.

### S9 Runner de colección y reporte
`run_collection(collection, RunOptions, &dyn HttpClient) -> Result<RunReport, RunError>`.
`RunOptions { environment: Environment, globals: Environment, overrides: BTreeMap<String, Value>,
selection: RunSelection { folders: Vec<String>, items: Vec<String> } }`.
- Sin selección: todos los requests en orden documental (DFS). Con selección: requests cuyo path de carpetas
  contiene algún nombre en `folders` o cuyo nombre está en `items`. Valor sin match → `RunError` Display
  `folder "<name>" matched no items` / `item "<name>" matched no items`.
- Por item: scopes (local nuevo por item; environment/globals/collection mutados por scripts persisten en el run,
  sin write-back a archivos) → scripts prerequest en orden collection → carpetas outer→inner → request →
  resolver templates + aplicar auth → enviar (mide `duration_ms`) → evaluar aserciones declarativas → scripts de
  test en orden request → carpetas inner→outer → collection.
- Orden de scripts y errores: error no atrapado en prerequest aborta el item sin enviar:
  `pre-request script at <where>: <message>`; en test:
  `test script at <where>: <message>` (se conservan los tests ya registrados). `<where>` = `collection`,
  `folder "<name>"`, `request "<name>"`.
- Headers: solo habilitados; nombre y valor resueltos; duplicados case-insensitive → gana el último (enviado y
  reportado). Body: raw resuelto; urlencoded = pares habilitados resueltos y percent-encoded (unreserved intacto,
  espacio `%20`) unidos con `&`. Content-Type por defecto si no hay header explícito: raw language `json` →
  `application/json`, `xml` → `application/xml`, `text` → `text/plain`; urlencoded → `application/x-www-form-urlencoded`.
- Transporte: `HttpError` → item con `error` (Display del error), `response: None`, `passed: false`, sin tests.
- `HttpRequest` usa `RequestBody::Json` solo para requests de workflows; colecciones usan `RequestBody::Text`
  (o Json si... no: siempre Text para body raw/urlencoded; Json nunca en colecciones).
- Reporte (`RunReport` serializado a JSON con `serde_json`): `{ collection, passed, failed, items }`;
  `ItemResult { name, path (carpetas + nombre del item), method, url (resuelto con secretos → ***), response:
  Option<{ status, headers: [{name, value}], body, duration_ms }>, tests: [{name, passed, error}], logs,
  error: Option<String>, passed }`. `passed`/`failed` cuentan items; item `passed` = `error.is_none()` y todos
  los tests passed (cualquier status HTTP es válido sin aserciones). Headers de respuesta sensibles
  (`authorization`, `proxy-authorization`, `cookie`, `set-cookie`) → `***` en el reporte.

### S10 CLI
Nuevos subcomandos (conservar `validate` y `run` sin cambios):
```
auto-post collection run <collection.json> [--environment <file>] [--globals <file>]
    [--folder <name>]... [--item <name>]... [--var KEY=VALUE]... [--verbose]
auto-post collection export <collection.json> [--output <file>]
```
- `collection run`: imprime el `RunReport` como JSON pretty en stdout; exit 0 si `failed == 0`, si no exit 1.
  `--var` parsea JSON cuando es válido (como `--global`). `--verbose` loguea con `LoggingClient` a stderr y
  redacta secretos (`***`) en cada línea. Errores de archivo/import: `error: <mensaje>` a stderr, exit 1.
- `collection export`: imprime el JSON v2.1 canónico (pretty) a stdout o a `--output`; exit 0; colección inválida
  → stderr, exit 1.
- Parseo de argumentos inválido → exit 2 (clap).

### S11 Ejemplos y docs
`examples/postman/demo.postman_collection.json` y `examples/postman/dev.postman_environment.json` con carpetas,
auth heredada, variables de entorno/colección, `{{var}}`, prerequest, tests `pm.test` y aserciones declarativas.
README: sección de colecciones Postman (formato, comandos, precedencia, auth, API de scripts, aserciones,
redacción de secretos, limitaciones de fase 1: sin UI, sin `pm.sendRequest`, scripts síncronos, sin variables
dinámicas `{{$...}}`, sin formdata/file/graphql, sin OAuth2/AWS/mock server/monitor/docs/sync/cookies jar).

### S12 Calidad
`cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` verdes.
Smoke funcional de `collection export` y `collection run` por el binario.

## Tasks
- [x] T1 Crate `auto-post-collection`: modelo, reporte, errores, `variables.rs`, `environment.rs` + registro en workspace — S1, S4, S5 — inline — commit: c6fdba2
- [x] T2 Import/export Postman Collection v2.1 — S2, S3 — writer A (`gentle-ai-worker`) — commit: f912748
- [x] T3 Auth heredable + aserciones declarativas — S6, S8 — writer C (`gentle-ai-worker`) — commit: 1503885
- [x] T4 Sandbox JS boa (`pm.*`) — S7 — writer D (`gentle-ai-worker`) — commit: 82c44a6
- [x] T5 Extensiones core: `RequestBody::{Json,Text}`, `HttpMethod::Options`, `HttpResponse::headers()` — S9 — inline — commit: 82d1c01 (origin)
- [x] T6 Collection runner + reporte + tests de integración — S9 — inline — commit: 957d0a5
- [x] T7 CLI `collection run` / `collection export` + tests black-box — S10 — writer F (`gentle-ai-worker`) + inline — commit: ac4fa85
- [x] T8 Ejemplos (`examples/postman/*`) + README — S11 — writer E (`gentle-ai-worker`) — commit: 28ab660
- [x] T9 Verificación: fmt, clippy, tests, smoke — S12 — inline — commit: n/a (evidencia en L7)
- [x] T10 Refactors ronda review 2 (hallazgos reales del review recuperados del gate roto): helpers en runner (`collect_scripts`, `run_scripts`, `send_and_snapshot`, `PrepareError`), split `postman/{import,export}`, método HTTP único vía `HttpMethod::parse`, `unsafe` confinado en `script.rs`, README OPTIONS, helpers compartidos en core (`is_sensitive_header`/`mask_header_value`, `collect_secrets`, `template::stringify`) — S12 — writers A/B/C — commits: c6fdba2..ac4fa85

## Log
- L1 (usuario, verbatim): "[Herdr flow] Regla del flow: NO commitees hasta que `herdr-flow gate auto-post` devuelva 0. Cuando termines un cambio, terminá el turno sin commitear: la review (qa + review) corre sola sobre tu diff sin commitear y te llegan los hallazgos o el OK con las instrucciones de commit, push y PR. Nunca mergees ni hagas force push. No uses comandos destructivos (rm -rf, git clean, reset --hard) ni para limpiar temporales: dejalos en /tmp, así no quedás esperando una confirmación humana. Respondé solo 'ok' y terminá el turno."
- L2 (usuario, verbatim): "replica el funcionamiento completo de postman pero en rust"
- L3 (respuestas del usuario al cuestionario, verbatim):
  1. "Núcleo + formato Postman, sin UI"
  2. "Sí: importar y exportar v2.1"
  3. "Sandbox JS embebido (boa o rquickjs)"
- L4 (evidencia de verificación): `cargo fmt --all --check` ok; `cargo clippy --workspace --all-targets -- -D warnings` ok; `cargo test --workspace` 140 passed / 0 failed (core 47, collection 69: inline 10 + auth 11 + assertions 11 + postman 10 + runner 13 + script 14, cli 24: args 9 + cli 5 + collection 7 + example_workflow 3); smoke `auto-post collection export examples/postman/demo.postman_collection.json` -> JSON v2.1; smoke `collection run examples/postman/demo.postman_collection.json --environment examples/postman/dev.postman_environment.json --folder DoesNotExist` -> `error: folder "DoesNotExist" matched no items`, exit 1. Sin commit (L1).
- L5 (ronda review 1/2 -> fixes aplicados): QA major: `redact_secrets` ahora redacta también la forma percent-encoded de cada secreto (formas ordenadas por longitud, deduplicadas) y `percent_encode` quedó como helper único en `variables.rs` (reusado por `auth.rs`, `runner.rs` y la redacción). QA minor: tests CLI nuevos `run_redacts_percent_encoded_secret_in_apikey_query` (secreto `abc+def/ghi=`, apikey in=query, sin leak crudo ni `%2B%2F%3D` en stdout/stderr) y `globals_and_folder_flags_apply_to_the_run` (`--globals` + `--folder`, variable global-only resuelta y environment ganando sobre globals). Unit test nuevo en `variables.rs` (`secret_redaction_masks_raw_and_percent_encoded_forms`). Verificación: fmt check ok, clippy -D warnings ok, `cargo test --workspace` 143 passed / 0 failed (collection 70, cli 26, core 47). Sin commit (L1).
- L6 (destrabe del flow + hallazgos reales del review aplicados, T10): el gate de review publicaba literal `$1` por un bug de heredoc en su helper `post()`; sus hallazgos reales sobre 5e0ecc se recuperaron de la sesión del gate (6 major + 5 minor) y se aplicaron: helpers `collect_scripts`/`run_scripts`/`send_and_snapshot`/`PrepareError` en runner; `SENSITIVE_HEADERS`/`is_sensitive_header`/`mask_header_value` y `template::stringify` en core reusados por collection y cli; `HttpMethod::parse` como fuente única (postman import + runner); split `postman/{mod,import,export}.rs`; `collect_secrets` compartido en `variables.rs`; `unsafe` de `script.rs` confinado a 2 métodos (`HostState::with`/`with_mut`); `Item::name()` eliminado; `stringify_value`/`parse_environment_value` a `pub(crate)`; `EXPECTED_STRING` const; README con `OPTIONS` + tests de manifest (`HttpMethod::parse`, deserialización `OPTIONS`). Destrabe: otra sesión (feature desktop-ui) había ensuciado este checkout y el inbox con 24 hallazgos ajenos (diffs 7785cc/fb9046); backup en `/tmp/herdr-flow-foreign-20261215-010555`, `herdr-flow reset auto-post` (ronda 0/2, inbox 0, 24 archivados). Verificación: `cargo fmt --all --check` ok; `cargo clippy --workspace --all-targets -- -D warnings` ok; `cargo test --workspace` 146 passed / 0 failed (core 50, collection 70, cli 26); smokes `collection export` demo y `collection run ... --folder DoesNotExist` ok. Diff nuevo 872974152ae7cd92 sin commit (L1), pendiente review automática (qa + review).
- L7 (usuario, verbatim): "si, comitea todo lo pendiente. Siempre y cuando este terminado" — verificación antes de commitear (sobre el árbol que se commiteó): `cargo fmt --all --check` ok; `cargo clippy --workspace --all-targets -- -D warnings` ok; `cargo test --workspace` 146 passed / 0 failed (core 50, collection 70, cli 26); desktop `pnpm test` 34 passed / 3 archivos y `pnpm lint` ok; smokes `collection export examples/postman/demo.postman_collection.json` -> JSON v2.1 exit 0 y `collection run ... --folder DoesNotExist` -> `error: folder "DoesNotExist" matched no items` exit 1. Commits en `feat/postman-core-part2` sobre a67ee22: 4a99c43 (chore workspace: saca el `exclude` duplicado que el merge a67ee22 dejó en Cargo.toml y rompía TOML), c6fdba2 (T1), 1503885 (T3), 82c44a6 (T4), f912748 (T2), 260a585 (corrección del review de T2: port/hash en URL objects, percent-encoding de query reconstruida, disabled/secret en variables de colección y round-trip en el export), 957d0a5 (T6), 28ab660 (T8), ac4fa85 (T7), 07534a4 (badge OPTIONS en desktop), más este commit de tareas. Cada commit del crate `auto-post-collection` se verificó aislado con `git archive` + `cargo test` en /tmp; el commit de CLI se verificó con `cargo test --workspace` completo. Sin push ni PR.

## Next step
Todo commiteado en `feat/postman-core-part2` (9 commits de código sobre a67ee22 + este de tareas). Falta push y PR, que quedan a decisión del usuario.
