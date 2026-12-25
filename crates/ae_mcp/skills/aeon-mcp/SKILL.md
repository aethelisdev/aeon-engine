---
name: aeon-mcp
description: >-
  Complete reference and operational workflow for driving Aeon Engine live via
  the ae_mcp_server MCP tools and localhost HTTP JSON-RPC inspection bridge.
  Use whenever launching, inspecting, clicking, dragging, typing into,
  modifying scenes/ECS components, controlling the camera, switching Edit/Play
  mode, reading logs, exporting, or taking screenshots of Aeon Engine.
---

# Aeon Engine MCP Live Inspection & Automation Guide

`ae_mcp_server` exposes **33 MCP tools** (**2 local** + **31 HTTP-bridged**: 1 `GET /health` + 30 `POST /rpc`) over stdio JSON-RPC 2.0 to control a running `ae_editor_app` instance started with `--inspect <HOST:PORT>`.

This file is the single source of truth for `ae_mcp`: it is registered via `.agents/skills.json`, embedded in `ae_mcp::stdio_rpc::MCP_SKILL_MARKDOWN`, served via `resources/read` at `aeon://skills/aeon-mcp`, and printable with `ae_mcp_server --print-skill`.

---

## 1. Environment, Ports, and CLI Entrypoints

### Environment Variables (`ae_mcp_server`)
- `AEON_WORKSPACE`: Workspace root override (`""` is treated as set, not unset). When unset, inferred by checking whether the binary's grandparent directory is named `target` (matching `target/<profile>/ae_mcp_server`; breaks under `--target <triple>`) and otherwise falls back to `current_dir()` (or `"."`).
- `AEON_INSPECT_PORT`: Default localhost inspection port (default: `7878`; unparseable values silently fall back to `7878`). Every tool except `aeon_stop` accepts an optional `port` integer (`u16`, `0` accepted; invalid/out-of-range/non-integer values silently fall back to `default_port`).

### `ae_mcp_server` CLI Modes
- Default (no args, or any unrecognized arg pattern such as `--help` or `--call` missing `<tool_name>`): Enters blocking line-delimited JSON-RPC 2.0 MCP server on `stdin`/`stdout`.
- `--print-skill` (exact 1 arg): Prints this embedded `SKILL.md` to `stdout` and exits.
- `--call <tool_name> [json_params]`: Executes one tool directly, prints raw pretty JSON to `stdout` (extra positional args ignored; invalid `json_params` silently defaults to `{}`), and always exits `0` even when `"ok": false`. For `aeon_screenshot`, `--call` prints raw `execute_tool` JSON (including `data_base64`) rather than MCP `content` blocks.

### `ae_editor_app` CLI Flags
Only space-separated `--flag value` pairs are parsed (`--flag=value`, trailing flags missing a value, and unknown flags are silently ignored):
- `--project <PATH>` / `-p <PATH>`: Optional project directory or descriptor path (not trimmed).
- `--mode <MODE>` / `-m <MODE>`: `3D` (default) or `2D` (trimmed, case-insensitive; invalid values silently ignored).
- `--inspect <HOST:PORT>`: Binds `InspectBridge` via `TcpListener::bind` (trimmed; any bind address works on the server, **but `ae_mcp_server` hardcodes `127.0.0.1:{port}`** so non-`127.0.0.1` binds such as LAN IPs or `[::1]` are unreachable from `ae_mcp_server`).
- `--live-push <ADDR>`: Optional target `host:port` for TCP/LAN `AETP` live UI push (trimmed).

### HTTP Inspect Bridge (`ae_mcp::server::InspectBridge`)
- Exact route matching (query strings and trailing slashes return `404`):
  - `GET /health` -> dispatches method `"health"`.
  - `POST /rpc` -> expects JSON body `{"method": "<rpc_method>", "params": ...}` (`params` is optional via `#[serde(default)]`, defaults to `null`).
- Response envelope: `{"ok": true, "result": ...}` (`200`) or `{"ok": false, "error": "..."}` (`422` command error, `400` malformed request/JSON or body `> 4 MiB`, `404` unknown route, `503` host shutdown, `504` wait timeout or channel disconnect).
- Limits & timeouts: max body `4 MiB` (returns `400`, not `413`); invalid `Content-Length` defaults to `0`; `Transfer-Encoding: chunked` unsupported; server socket r/w timeout `20s`; host frame execution wait `18s`; client `POST /rpc` timeout `20s`; client `GET /health` timeout `2s`. `http_exchange` ignores the HTTP status line and parses only the JSON body after `\r\n\r\n`.
- Per-frame `McpSession::tick` order: `pending_key_release` -> `active_typing` -> `active_drag` -> drain queued HTTP requests.

---

## 2. Recommended Live Verification Workflow

1. **Check health or launch**: Call `aeon_health` first. If nothing responds, call `aeon_launch` (`build: false` when `target/debug/ae_editor_app` is already compiled).
2. **Keep UI dumps compact**: Start with `aeon_ui_dump` using `summary: true` or tight filters (`name_filter`, `tag`, `only_popups: true`, `interactive_only: true`, `max_depth`, `max_nodes`). Only pass `full: true` when you need the uncapped tree and `tag_rects`.
3. **Prefer semantic targets**: Click using `tag` (integer, decimal string, or `0x` hex **without underscores**) or `name` (+ optional `index`) rather than guessed `[x, y]` pixels.
4. **Respect multi-frame locks**: `aeon_ui_drag`, `aeon_ui_key`, and `aeon_ui_type` execute across multiple host frames. Wait for each response before issuing the next drag or keyboard call.
5. **Verify visually and via logs**: Follow state changes with `aeon_screenshot` (inline PNG/JPEG) and `aeon_engine_logs` (note: `level` is exact match, so query `"ERROR"` and `"WARN"` separately).
6. **Clean up**: Call `aeon_stop` when finished to stop the process and remove `target/aeon_inspect.pid`.

---

## 3. Target & Entity Resolution Rules

- **`parse_u64_json_value`**: Accepts a JSON unsigned integer, a trimmed decimal string (e.g. `"42"`), or a trimmed `0x`/`0X`-prefixed hex string **without underscores** (`"0xDA000001"` succeeds; `"0xDA00_0001"` and `"1_000"` return `None`).
- **`aeon_ui_click`** (`resolve_click_target`):
  - Precedence: `target` -> `point` -> `tag` -> `name` (+ `index`, default `0`).
  - `target` accepts `[x, y]` (`len >= 2`), a widget `name` string (not parsed as a `0x` hex tag), or `{point, tag, name}` object. Outer `index` applies only when `target` is a string name (for object `target`, put `index` inside the object). Unrecognized `target` or invalid `tag` silently falls through.
  - `button`: case-sensitive `"left"` (default), `"right"`, `"middle"` (anything else falls back to `"left"`).
- **`aeon_ui_drag`** (`resolve_point_value` for `from` and `to`):
  - Accepts `[x, y]` (`len >= 2`), `{point, tag, name}` object, **case-sensitive `"0x"`**-prefixed hex tag string (without underscores; `"0X..."` and plain decimal strings are treated as widget names), or widget `name` string (`index` `0`).
- **Entity lookup (`resolve_ecs_entity`)**:
  - `aeon_select_entity` and `aeon_inspect_entity` parse `id_bits` with `Value::as_u64` only (JSON integer).
  - `aeon_set_component`, `aeon_remove_component`, `aeon_despawn_entity`, `aeon_reparent_entity` (`child_id_bits` / `parent_id_bits`), and `aeon_camera_focus` use `parse_u64_json_value` (though `tools.rs` schemas declare `"type": "integer"`).
  - When both `id_bits` and `name` are supplied, matching is **OR** (first entity in `world.iter()` order matching either). Malformed `id_bits` silently becomes `None`; if `name` is also absent, calls silently target `primary_selected()` (except `aeon_reparent_entity`, which requires an explicit child).

---

## 4. Complete Tool Reference (33 Tools)

### A. Lifecycle & Health (2 Local + 1 HTTP `GET`)

| Tool | Transport | Parameters (defaults) | Behavior & Response |
| :--- | :--- | :--- | :--- |
| `aeon_launch` | local | `port` (`default_port`), `mode` (`"3D"` \| `"2D"`, default `"3D"`, unvalidated), `project_path` (optional), `build` (`true`), `timeout_secs` (`25.0`, `.max(1.0)`; avoid `Infinity`) | Optionally runs `cargo build -p ae_editor_app`, spawns `target/debug/ae_editor_app` (omits `.exe` on Windows), truncates `target/aeon_inspect.log`, writes `target/aeon_inspect.pid`, polls `/health` every `200ms`. Returns `{ ok, pid, health }`. Keeps `self.child` on timeout so `aeon_stop` can kill it. Calling twice without `aeon_stop` overwrites `self.child`. |
| `aeon_stop` | local | `{}` | Calls `child.kill()` (**SIGKILL** on Unix) + `wait()` on tracked child; for any *other* PID in `target/aeon_inspect.pid`, calls `kill -TERM` (Unix) or `taskkill /PID ... /F` (Windows). Always deletes PID file (ignoring errors). Returns `{ ok: true, stopped_pids }`. |
| `aeon_health` | `GET /health` | `port` (`default_port`) | Returns `status`, `physical_size`, `logical_size`, `scale_factor`, `mode`, `selected_entity_bits`, `node_count`, `popup_active`, `active_combobox_tag` (`0x{:016x}` or `null`), `wants_keyboard_input`, `drag_in_progress`, and `camera`. |

### B. UI Inspection & Synthetic Input (7 HTTP `POST /rpc` Tools)

| Tool | RPC Method | Parameters (defaults) | Behavior & Response |
| :--- | :--- | :--- | :--- |
| `aeon_ui_dump` | `ui.tree_dump` | `port`, `name_filter`, `only_popups` (`false`), `interactive_only` (`false`), `max_depth` (`>= 0`), `max_nodes` (`>= 1`, default `120` unless `full` or `summary`; validated even when `summary: true` and still enforced when combined with `full: true`), `summary` (`false`), `include_tag_rects` (handler defaults to `full \|\| tag_filter.is_some()`, forced `false` if `summary: true`; schema says `false`), `full` (`false`), `tag` (unparseable silently ignored) | Returns `screen_size` (`[w,h]` or `null`), `active_popup_tags` (`0x{:016x}` strings), `active_combobox_tag`, `floating_windows: [{ id, title, rect, content_rect }]`, `total_tree_nodes`, `total_matching_nodes`, `max_tree_depth`, `node_count`, `truncated`. When `summary: false`, adds `nodes` (`id`, `depth`, `role`, `layer`, `computed_rect: { x, y, width, height, right, bottom }`, `position`, `interactive`; optional when set: `name`, `parent_name`, `tag`, `tag_hex`, `inset_left`, `inset_top`, `text`) and optional `tag_rects: [{ tag, tag_hex, rect }]`. |
| `aeon_ui_click` | `ui.click` | `port`, `target`, `point` (`[x, y]`), `tag`, `name`, `index` (`0`), `button` (`"left"` \| `"right"` \| `"middle"`, default `"left"`), `double_click` (`false`) | Injects `MouseMove` + `MouseDown` + `MouseUp` (twice on `double_click: true`), records ripple, invalidates UI. Returns `{ clicked_point, double_click, consumed: { move, down, up }, active_combobox_tag, active_popup_tags }`. |
| `aeon_ui_drag` | `ui.drag` | `port`, **req** `from`, **req** `to`, `steps` (`12`, clamped `1..=120`), `button` (`"left"`) | Multi-frame drag (1 interpolated step per frame). Fails immediately if another drag is in progress. Returns `{ from, to, steps }`. |
| `aeon_ui_move` | `ui.mouse_move` | `port`, **req** `x`, **req** `y` | Injects `MouseMove`, updates cursor marker, requests redraw. Returns `{ point, consumed }`. |
| `aeon_ui_scroll` | `ui.scroll` | `port`, **req** `x`, **req** `y`, **req** `delta_y` (all three silently default to `0.0` in handler if omitted/non-numeric) | Injects `MouseMove` then `MouseScroll` (`delta_x: 0.0`) with ripple. Returns `{ point, delta_y, consumed }`. |
| `aeon_ui_key` | `ui.key` | `port`, **req** `key`, `ctrl` (`false`), `shift` (`false`) | Multi-frame key press (frame N) + release (frame N+1); shares lock with `aeon_ui_type`. When `ctrl: true`, `text` is `None`. To send Ctrl+Z, pass `key: "z"` with `ctrl: true` (not `"Ctrl+Z"`). When unconsumed and mapped to a `WinitKeyCode`, wraps with `ControlLeft`/`ShiftLeft` via `inject_shortcut_key`. Returns `{ key, ctrl, shift, ui_consumed }`. |
| `aeon_ui_type` | `ui.type_text` | `port`, **req** `text`, `submit` (`false`) | Types 1 UTF-8 char per press/release pair across frames (`shift_held = ch.is_uppercase()`). Appends `Enter` press/release when `submit: true`. Empty `text` with `submit: false` returns immediately. Shares lock with `aeon_ui_key`. Returns `{ chars_typed, submitted, has_text_input_focus }`. |

### C. ECS Scene & Persistence (13 HTTP `POST /rpc` Tools)

| Tool | RPC Method | Parameters (defaults) | Behavior & Response |
| :--- | :--- | :--- | :--- |
| `aeon_list_entities` | `scene.list_entities` | `port` | Raw `world.iter()` order. Returns `{ selected_entity_bits, entities: [{ id_bits, name }] }` (`name` may be `null`). |
| `aeon_select_entity` | `scene.select_entity` | `port`, `name`, `id_bits` (int) | Selects entity and marks Inspector/Hierarchy dirty. Returns `{ selected_entity_bits }`. |
| `aeon_inspect_entity` | `scene.inspect_entity` | `port`, `name`, `id_bits` (int) | Serializes components registered in `ae_scene::scene_component_registry()` where `capture_debug_json` returns `Some`. Returns `{ id_bits, component_count, components }`. |
| `aeon_spawn_entity` | `scene.spawn_entity` | `port`, `name` (trimmed; empty -> `None`), `position` (`[0,0,0]`; rejects `null`), `components` (`{}`; rejects `null`), `select` (`true`) | Attaches fresh `EntityGuid`, `Position`, `TransformDirty`. Merges `components`; auto-attaches `Rotation::identity()` if `Rotator`/`Shape`/`Light` present without `Rotation`. Despawns on component error. Returns `{ id_bits, name, attached_components }`. |
| `aeon_set_component` | `scene.set_component` | `port`, `id_bits`, `name`, **req** `component` (case-insensitive), `fields` (`{}` or `null`), `merge` (`true`) | `merge: true` calls `add_default` if absent and performs a **shallow top-level key merge** (nested objects replaced wholesale). `merge: false` or `fields: null` replaces directly without `add_default`. Inserts `(TransformDirty, VisualDirty)`. No undo recorded. Returns `{ entity_id_bits, component, value }`. |
| `aeon_remove_component` | `scene.remove_component` | `port`, `id_bits`, `name`, **req** `component` (case-insensitive) | No undo recorded; `removed: false` without error if absent. Returns `{ entity_id_bits, component, removed }`. |
| `aeon_despawn_entity` | `scene.despawn_entity` | `port`, `id_bits`, `name` | Undoable via `delete_selected`; preserves other multi-selected entities. Returns `{ despawned_entity_bits }`. |
| `aeon_reparent_entity` | `scene.reparent` | `port`, `child_id_bits`, `child_name`, `parent_id_bits`, `parent_name`, `clear_parent` (`false`) | Rejects self-parenting, missing entity, or cycles; ignores parent params when `clear_parent: true`. Does not fall back to `primary_selected()`. No undo. Returns `{ child_id_bits, parent_id_bits, detached }`. |
| `aeon_spawn_asset` | `scene.spawn_asset` | `port`, **req** `path` (`is_file()` relative to editor CWD), `position` (`[0,0,0]`, accepts `null`), `name` | Supports `.gltf`, `.glb`, `.aeprefab`, and all `Texture` extensions (`.png`, `.jpg`, `.jpeg`, `.tga`, `.bmp`). Always records undo and selects entity. `attached_components` lists all registered components present. Returns `{ id_bits, name, attached_components }`. |
| `aeon_batch_spawn` | `scene.batch_spawn` | `port`, **req** `entities` (non-empty array, max `2048`) | Entry: `{ name?, position?, components?, select? (default false) }`. **Records N separate undo entries** (one `record_spawn` per entity), though rollback on error is atomic (previously spawned entities are despawned). Only the last `select: true` entry stays selected. Returns `{ spawned_count, entities: [{ id_bits, name, attached_components }] }`. |
| `aeon_save_world` | `scene.save_world` | `port`, `path` (optional) | Fallback path chain: `pending_save_path` -> `active_scene_path` -> `"Worlds/MainWorld/world.aeworld"`. Saves partitioned `.aeworld`. Returns `{ manifest_path, saved_world_dir, world_guid, cell_count }`. |
| `aeon_load_world` | `scene.load_world` | `port`, **req** `path` | Blocks synchronously on load channel, enforces 2D/3D match, clears physics/selection/undo/redo/retained UI trees. Returns `{ loaded_path, world_guid, entities_loaded, streaming_active }`. |
| `aeon_test_save_slot` | `scene.test_save_slot` | `port`, `slot_index` (`0`, `0..=65535`; non-u64 silently defaults to `0`), `label` (`"MCP Verification Save"`) | Always uses CWD `savegames_dir()/slot_<n>.aesave` (ignores `--project`). **Mutates the live world** on reload. `verified` checks only `entities_before == entities_after_reload && slot_path.is_file()`. Returns `{ slot_index, saved_path, entities_captured, entities_after_reload, verified }`. |

### D. Camera, Viewport & Assets (5 HTTP `POST /rpc` Tools)

| Tool | RPC Method | Parameters (defaults) | Behavior & Response |
| :--- | :--- | :--- | :--- |
| `aeon_camera_get` | `camera.get` | `port` | Returns `{ position, target, yaw_deg, pitch_deg, mode, fov_y, ortho_scale, look_active }`. |
| `aeon_camera_set` | `camera.set` | `port`, `position`, `target`, `yaw_deg`, `pitch_deg`, `delta_yaw_deg`, `delta_pitch_deg`, `mode` (`"Perspective"` \| `"Orthographic"`, case-insensitive), `fov_y` (`[1.0, 175.0]`), `ortho_scale` (`> 0.05`) | Finite numeric validation (`null` treated as omitted; non-string/blank `mode` ignored). If `target` is given, yaw/pitch/delta are ignored (`dir.y` clamped `[-0.999, 0.999]`). Otherwise pitch clamps `[-89°, 89°]` and `target` projects forward by `max(prev_dist, 5.0)`. |
| `aeon_camera_focus` | `camera.focus` | `port`, `id_bits`, `name`, `point` (`[x,y,z]`), `distance` (`5.0`, must be `> 0.05`; clamped `.max(0.1)` internally) | Entity lookup runs even if `point` is also given (bad entity errors first). Orthographic mode snaps only `x,y` and ignores `distance`/`z`. |
| `aeon_viewport_configure` | `viewport.configure` | `port`, `mode` (`"Select"` \| `"Translate"` \| `"Rotate"` \| `"Scale"` \| `"Pan"` \| `"Hand"`, case-insensitive), `space` (`"World"` \| `"Local"`, case-insensitive), `show_grid`, `wireframe`, `show_colliders` | Non-bool toggles and non-string/blank `mode`/`space` silently ignored. Returns `{ gizmo_mode, gizmo_space, show_grid, wireframe, show_all_colliders, mode (EngineMode!), is_2d }` (`is_2d` is always `false` in `Play`). |
| `aeon_list_assets` | `assets.list` | `port`, `kind` (case-insensitive `AssetCategory` or `ImportAssetKind` debug name), `folder` (case-insensitive substring of full `path`) | Indexes `Content/`, `Worlds/`, `Scripts/`, or `assets/` plus in-memory assets. When cache is empty, fallback scan may create empty `assets/{models,textures,shaders,scenes}` dirs under CWD if `Content/` is missing. Returns `{ count, assets: [{ name, path, relative_path, category, source }] }`. |

### E. Mode, Gameplay Input, Export, Logs & Screenshots (5 HTTP `POST /rpc` Tools)

| Tool | RPC Method | Parameters (defaults) | Behavior & Response |
| :--- | :--- | :--- | :--- |
| `aeon_set_mode` | `engine.set_mode` | `port`, **req** `mode` (`"Edit"` \| `"Play"`, case-insensitive) | No-op if already in target mode. Returns `{ mode }`. |
| `aeon_game_input` | `input.game` | `port`, `keys_pressed`, `keys_released`, `mouse_buttons_pressed`, `mouse_buttons_released` (`"left"`/`"mouseleft"`, `"right"`/`"mouseright"`, `"middle"`/`"mousemiddle"`, case-insensitive), `mouse_delta` (`[dx,dy]` or `null`), `scroll_delta` (`[dx,dy]` or `null`), `clear` (`false`) | `clear: true` clears keys, buttons, touches, deltas, and sets `look_active = false`. Holding `"right"` in `Edit` enables look mode so `mouse_delta` rotates/pans the Edit camera. Returns `{ keys_pressed_applied, keys_released_applied, mouse_buttons_pressed_applied, mouse_buttons_released_applied, look_active, mouse_delta, scroll_delta, move_forward, move_right }`. |
| `aeon_export_project` | `project.export` | `port`, `project_root` (`"."`), `output_dir` (`"dist_export/mcp"`), `target` (`"linux"`, `"windows-gnu"`/`"windows"`, `"windows-msvc"`, `"android"`/`"android-arm64"`), `compression` (`"lz4"`/`"fast"`, `"raw"`/`"none"`), `build_binary` (`false`), `selected_worlds` (`[]`; empty auto-resolves active/saved world) | Runs **synchronously** on the host frame thread (risk of 18s timeout when `build_binary: true`). Hardcodes `Release`, `clean_before_build: false`, default metadata/signing. Returns `{ output_dir, pak_path, executable_path, worlds_packed, total_assets, cache_hits, cooked_fresh, pak_bytes, warnings }`. |
| `aeon_engine_logs` | `engine.logs` | `port`, `limit` (`50`, clamped `1..=200`; non-u64 defaults to `50`), `level` (`"ERROR"` \| `"WARN"` \| `"INFO"` \| `"DEBUG"` \| `"TRACE"`) | **`level` is EXACT match (case-insensitive), NOT minimum severity** (`"WARN"` excludes `"ERROR"`; unknown strings return empty `logs`). Ring buffer cap is `1000`. Uses `try_lock()`. Returns `{ total_log_count (monotonic), returned, logs: [{ timestamp, level, target, message }] }` oldest-to-newest. |
| `aeon_screenshot` | `render.screenshot` | `port`, `path` (whitespace-only treated as omitted), `inline` (`true`), `max_width` (positive int; stdio adds `1280` when `inline: true` and key absent — explicit `null` keeps native size), `format` (`"png"` \| `"jpeg"` \| `"jpg"`, trimmed case-insensitive; non-string defaults to `"png"`), `quality` (`85`; `u8::try_from` then clamped `1..=100`, so `256+` silently reverts to `85`) | Via `ae_mcp_server`, `inline: true` sets `return_base64: true`, keeps encoding in memory if `path` omitted, emits an MCP `image` block (falling back to reading `result.path` from disk if `data_base64` absent), and strips `data_base64` from text JSON (`{ width, height, mime_type, byte_len, path? }`). With `inline: false` and `path` omitted, defaults to `target/aeon_inspect_shot.png` **even for JPEG**. Raw `POST /rpc` defaults `return_base64: false` and does not accept `inline` or auto-add `max_width: 1280`. |

---

## 5. Supported Key Names

### `aeon_ui_key` (`parse_key_spec`, case-sensitive)
- Named keys: `Escape` / `Esc`, `Enter` / `Return`, `Tab`, `Backspace`, `Delete` / `Del`, `Space` / `" "`, `ArrowLeft` / `Left`, `ArrowRight` / `Right`, `ArrowUp` / `Up`, `ArrowDown` / `Down`, `Home`, `End`, `F5` (`KeyCode::Other` in Iris), `F2` (`KeyCode::Other` in Iris).
- Single characters: any 1-character UTF-8 string (only ASCII `a-z`/`A-Z` and `0-9` map to a `WinitKeyCode`). Multi-character strings outside the named list fail with `"Unsupported key name: '<key>'"`.

### `aeon_game_input` (`parse_winit_key_code`)
- Everything in `parse_key_spec` that maps to a `WinitKeyCode`, plus:
  - `KeyA`–`KeyZ` (case-sensitive `"Key"` prefix; trailing ASCII letter is case-insensitive, e.g. `"Keya"` works)
  - `Digit0`–`Digit9` (case-sensitive `"Digit"` prefix)
  - Case-sensitive modifiers: `Shift` / `ShiftLeft`, `ShiftRight`, `Ctrl` / `Control` / `ControlLeft`, `ControlRight`, `Alt` / `AltLeft`, `AltRight`.

---

## 6. MCP Server JSON-RPC Protocol & Resources

- `initialize`: Echoes `params.protocolVersion` (default `"2024-11-05"`), returns `capabilities: { "tools": {}, "resources": {} }`, `serverInfo: { "name": "ae-mcp-server", "version": "<crate version>" }`, and concise `instructions`.
- `notifications/initialized`: No response emitted (even if `id` is present).
- `ping`: Returns `{}`.
- `tools/list` / `tools/call`: Lists all 33 tools and executes them. Note: `inline` is stripped from `params` before forwarding on all remote tools.
- `resources/list`: Advertises `{ uri: "aeon://skills/aeon-mcp", name: "aeon-mcp", description, mimeType: "text/markdown" }`.
- `resources/read`: Returns this embedded Markdown for `aeon://skills/aeon-mcp`; unknown URIs return JSON-RPC error `-32002`.
- Unknown methods return JSON-RPC error `-32601` (`"Method not found: <method>"`). Invalid JSON lines on `stdin` are silently skipped; missing `id` on error/unknown method drops the reply, whereas other methods reply with `"id": null`.

---

## 7. Common Pitfalls & Troubleshooting

- **Stale instance on port `7878` during `aeon_launch`**: Because `launch_engine` does not pre-check the port before spawning and polls `GET /health`, an already-running instance causes `aeon_launch` to return a false `ok: true` with the stale instance's health payload. Call `aeon_stop` first or choose a free `port`.
- **Hex tag formatting**: Pass `"0xDA000001"` (no underscores, lowercase `"0x"` for `aeon_ui_drag` string targets). Underscores cause `aeon_ui_click` to fail with `"Target requires ..."`, `aeon_ui_drag` to fall back to widget-name lookup, and `aeon_ui_dump` to silently return an unfiltered dump.
- **Overlapping multi-frame inputs**: `"Another inspect drag gesture is already in progress"` or `"Another keyboard injection sequence is already in progress"` — wait for the active call to finish.
- **Sending `"Ctrl+Z"` to `aeon_ui_key` fails**: Use `key: "z"` with `ctrl: true`.
- **Missing errors in `aeon_engine_logs`**: `level` is exact match; `"WARN"` does not return `"ERROR"` entries.
- **Oversized UI dump**: Prefer `summary: true`, `only_popups: true`, `interactive_only: true`, `name_filter`, or `max_depth` before `full: true`.
- **Click target has no resolved rect**: Confirm the widget is visible/expanded and not hidden in another tab or floating window via `aeon_ui_dump`.
