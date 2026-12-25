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

`ae_mcp_server` exposes **33 MCP tools** (**3 local/direct** + **30 HTTP-bridged**) over stdio JSON-RPC 2.0 to control a running `ae_editor_app` instance started with `--inspect <HOST:PORT>`.

This file is the single source of truth for `ae_mcp`: it is registered via `.agents/skills.json`, embedded into `ae_mcp_server` (`MCP_SKILL_MARKDOWN`), served via `resources/read` at `aeon://skills/aeon-mcp`, and printable with `ae_mcp_server --print-skill`.

---

## 1. Environment, Ports, and CLI Entrypoints

### Environment Variables (`ae_mcp_server`)
- `AEON_WORKSPACE`: Workspace root override. When unset, inferred from `target/{debug|release}/ae_mcp_server` (walking up 3 directories) or falls back to the current working directory.
- `AEON_INSPECT_PORT`: Default localhost inspection port (default: `7878`). Every tool except `aeon_stop` accepts an optional `port` integer to override it per call.

### `ae_mcp_server` CLI Modes
- Default (no args): Blocking line-delimited JSON-RPC 2.0 MCP server on `stdin`/`stdout`.
- `--print-skill`: Prints this embedded `SKILL.md` to `stdout` and exits.
- `--call <tool_name> [json_params]`: Executes one tool directly and prints pretty JSON to `stdout` (`json_params` defaults to `"{}"`).

### `ae_editor_app` CLI Flags
- `--project <PATH>` / `-p <PATH>`: Optional project directory or descriptor path.
- `--mode <MODE>` / `-m <MODE>`: `3D` (default) or `2D` (case-insensitive).
- `--inspect <HOST:PORT>`: Enables the localhost HTTP inspection server (e.g. `127.0.0.1:7878`).
- `--live-push <ADDR>`: Optional target `host:port` for TCP/LAN `AETP` live UI push.

### Localhost HTTP Inspect Bridge (`ae_mcp::server::InspectBridge`)
- `GET /health` -> dispatches method `"health"`.
- `POST /rpc` -> expects JSON body `{"method": "<rpc_method>", "params": { ... }}`.
- Response envelope: `{"ok": true, "result": ...}` (HTTP `200`) or `{"ok": false, "error": "..."}` (HTTP `422` for command errors, `400` malformed request/JSON, `404` unknown route, `503` host shutdown, `504` timeout).
- Limits & timeouts: max HTTP request body `4 MiB`; server socket read/write timeout `20s`; host frame execution wait timeout `18s`; client `POST /rpc` timeout `20s`; client `GET /health` timeout `2s`.

---

## 2. Recommended Live Verification Workflow

1. **Launch or check health**: Call `aeon_health` first to see if an instance is already listening. If not, call `aeon_launch` (`build: false` when `target/debug/ae_editor_app` is already built).
2. **Keep UI dumps compact**: Start with `aeon_ui_dump` using `summary: true` or tight filters (`name_filter`, `tag`, `only_popups: true`, `interactive_only: true`, `max_depth`, `max_nodes`). Only pass `full: true` when you specifically need the uncapped tree and `tag_rects`.
3. **Prefer semantic targets over guessed coordinates**: Click using `tag` (decimal or `0x` hex **without underscores**) or `name` (+ optional `index`) rather than hardcoded `[x, y]` pixels.
4. **Respect multi-frame locks**: `aeon_ui_drag`, `aeon_ui_key`, and `aeon_ui_type` execute across multiple host frames. Do not issue overlapping drags or overlapping keyboard calls; wait for each response before sending the next.
5. **Verify visually and via logs**: Follow state-changing actions with `aeon_screenshot` (inline PNG/JPEG) and `aeon_engine_logs` (`level: "ERROR"` or `"WARN"`).
6. **Clean up**: Call `aeon_stop` when finished to terminate the spawned child process and remove `target/aeon_inspect.pid`.

---

## 3. Target Resolution & Parsing Rules

- **`parse_u64_json_value`** accepts a JSON unsigned integer, a decimal string (e.g. `"42"`), or a hex string prefixed with `0x`/`0X` **without underscores** (e.g. `"0xDA000001"` succeeds; `"0xDA00_0001"` returns `None`).
- **`aeon_ui_click`** (`resolve_click_target`):
  - Precedence: `target` -> `point` -> `tag` -> `name` (+ `index`, default `0`).
  - `target` may be `[x, y]`, a widget `name` string (not parsed as a `0x` hex tag), or `{point, tag, name}` object.
  - Top-level `tag` uses `parse_u64_json_value` and clicks the center of the node's resolved bounding rect.
  - `button`: `"left"` (default), `"right"`, or `"middle"`. Any unrecognized string falls back to `"left"`.
- **`aeon_ui_drag`** (`resolve_point_value` for `from` and `to`):
  - Accepts `[x, y]`, a `{point, tag, name}` object, a `0x`-prefixed hex tag string, or a widget `name` string (index `0`).
- **Entity ID field (`id_bits`) inconsistency to remember**:
  - `aeon_select_entity` and `aeon_inspect_entity` accept `id_bits` only as a JSON integer (`Value::as_u64`).
  - `aeon_set_component`, `aeon_remove_component`, `aeon_despawn_entity`, `aeon_reparent_entity` (`child_id_bits` / `parent_id_bits`), and `aeon_camera_focus` use `parse_u64_json_value` (integer, decimal string, or `0x` hex without underscores).

---

## 4. Complete Tool Reference (33 Tools)

### A. Lifecycle & Health (3 Direct Tools)

| Tool | Route | Parameters (defaults) | Notes |
| :--- | :--- | :--- | :--- |
| `aeon_launch` | local | `port` (`default_port`), `mode` (`"3D"` \| `"2D"`, default `"3D"`), `project_path` (optional string), `build` (`true`), `timeout_secs` (`25.0`, min `1.0`) | When `build: true`, runs `cargo build -p ae_editor_app`. Spawns `target/debug/ae_editor_app`, logs stdout/stderr to `target/aeon_inspect.log`, writes PID to `target/aeon_inspect.pid`, polls `/health` every `200ms`. |
| `aeon_stop` | local | `{}` | Kills tracked child process and any PID in `target/aeon_inspect.pid` (`kill -TERM` on Unix, `taskkill /PID ... /F` on Windows), then deletes PID file. |
| `aeon_health` | `GET /health` | `port` (`default_port`) | Returns `status`, `physical_size`, `logical_size`, `scale_factor`, `mode`, `selected_entity_bits`, `node_count`, `popup_active`, `active_combobox_tag`, `wants_keyboard_input`, `drag_in_progress`, and `camera`. |

### B. UI Inspection & Synthetic Input (7 Remote Tools)

| Tool | RPC Method | Parameters (defaults) | Notes |
| :--- | :--- | :--- | :--- |
| `aeon_ui_dump` | `ui.tree_dump` | `port`, `name_filter`, `only_popups` (`false`), `interactive_only` (`false`), `max_depth` (`>= 0`), `max_nodes` (`>= 1`, default `120` unless `full: true` or `summary: true`), `summary` (`false`), `include_tag_rects` (default `full \|\| tag_filter.is_some()`, always `false` if `summary: true`), `full` (`false`), `tag` | Returns `screen_size`, `active_popup_tags` (`0x` 16-hex strings), `active_combobox_tag`, `floating_windows`, `total_tree_nodes`, `total_matching_nodes`, `max_tree_depth`, `node_count`, `truncated`, plus `nodes` (and optional `tag_rects`) when `summary: false`. |
| `aeon_ui_click` | `ui.click` | `port`, `point` (`[x, y]`), `tag`, `name`, `index` (`0`), `button` (`"left"` \| `"right"` \| `"middle"`, default `"left"`), `double_click` (`false`) | Injects `MouseMove` + `MouseDown` + `MouseUp` (twice on `double_click: true`), records ripple, invalidates UI, returns `clicked_point`, `double_click`, `consumed`, `active_combobox_tag`, `active_popup_tags`. |
| `aeon_ui_drag` | `ui.drag` | `port`, **req** `from`, **req** `to`, `steps` (`12`, clamped `1..=120`), `button` (`"left"`) | Multi-frame drag (1 interpolated step per frame). Fails immediately if another drag is already in progress. |
| `aeon_ui_move` | `ui.mouse_move` | `port`, **req** `x`, **req** `y` | Injects `MouseMove`, updates visual cursor marker, requests redraw. |
| `aeon_ui_scroll` | `ui.scroll` | `port`, **req** `x`, **req** `y`, **req** `delta_y` | Injects `MouseMove` then `MouseScroll` (`delta_x: 0.0`) with scroll ripple. Handler falls back to `0.0` if omitted. |
| `aeon_ui_key` | `ui.key` | `port`, **req** `key`, `ctrl` (`false`), `shift` (`false`) | Multi-frame key press (frame N) + release (frame N+1). Shares a lock with `aeon_ui_type`. When `ctrl: true`, `text` is `None`. When not consumed by UI and mapped to a winit key, forwards via `inject_shortcut_key`. |
| `aeon_ui_type` | `ui.type_text` | `port`, **req** `text`, `submit` (`false`) | Types 1 UTF-8 character per press/release pair across frames (`shift_held = ch.is_uppercase()`). Appends `Enter` press/release when `submit: true`. Empty `text` with `submit: false` returns immediately. Shares lock with `aeon_ui_key`. |

### C. ECS Scene & Persistence (13 Remote Tools)

| Tool | RPC Method | Parameters (defaults) | Notes |
| :--- | :--- | :--- | :--- |
| `aeon_list_entities` | `scene.list_entities` | `port` | Returns `selected_entity_bits` and `entities: [{ id_bits, name }]`. |
| `aeon_select_entity` | `scene.select_entity` | `port`, `name`, `id_bits` (int) | Selects entity and marks Inspector/Hierarchy dirty. |
| `aeon_inspect_entity` | `scene.inspect_entity` | `port`, `name`, `id_bits` (int) | Returns `id_bits`, `component_count`, and dynamic JSON `components`. |
| `aeon_spawn_entity` | `scene.spawn_entity` | `port`, `name`, `position` (`[0, 0, 0]`), `components` (`{}`), `select` (`true`) | Spawns one entity with finite `[x, y, z]` position and dynamic components. |
| `aeon_set_component` | `scene.set_component` | `port`, `id_bits`, `name`, **req** `component`, `fields` (`{}` object or null), `merge` (`true`) | Attaches or merges reflected component fields onto target or selected entity. |
| `aeon_remove_component` | `scene.remove_component` | `port`, `id_bits`, `name`, **req** `component` | Removes registered component by type name. |
| `aeon_despawn_entity` | `scene.despawn_entity` | `port`, `id_bits`, `name` | Despawns target or selected entity and resyncs physics/UI. |
| `aeon_reparent_entity` | `scene.reparent` | `port`, `child_id_bits`, `child_name`, `parent_id_bits`, `parent_name`, `clear_parent` (`false`) | Requires child (`child_id_bits` or `child_name`) and either parent or `clear_parent: true`. |
| `aeon_spawn_asset` | `scene.spawn_asset` | `port`, **req** `path`, `position` (`[x, y, z]`), `name` | Loads and spawns `.glb`, `.gltf`, `.png`, or `.aeprefab`. |
| `aeon_batch_spawn` | `scene.batch_spawn` | `port`, **req** `entities` (non-empty array, max `2048`) | Each entry: `{ name?, position?, components?, select? (default false) }`. Executes in one undo batch. |
| `aeon_save_world` | `scene.save_world` | `port`, `path` (optional; defaults to active scene path) | Saves partitioned binary `.aeworld` archive directory. |
| `aeon_load_world` | `scene.load_world` | `port`, **req** `path` | Loads monolithic or partitioned `.aeworld` and resyncs physics. |
| `aeon_test_save_slot` | `scene.test_save_slot` | `port`, `slot_index` (`0`, `0..=65535`), `label` (`"MCP Verification Save"`) | Captures `.aesave` delta snapshot, writes atomically to `slot_N.aesave`, reloads, and returns `verified`. |

### D. Camera, Viewport & Assets (5 Remote Tools)

| Tool | RPC Method | Parameters (defaults) | Notes |
| :--- | :--- | :--- | :--- |
| `aeon_camera_get` | `camera.get` | `port` | Returns `position`, `target`, `yaw_deg`, `pitch_deg`, `mode`, `fov_y`, `ortho_scale`, `look_active`. |
| `aeon_camera_set` | `camera.set` | `port`, `position`, `target`, `yaw_deg`, `pitch_deg`, `delta_yaw_deg`, `delta_pitch_deg`, `mode` (`"Perspective"` \| `"Orthographic"`), `fov_y`, `ortho_scale` | All numeric fields validated finite. |
| `aeon_camera_focus` | `camera.focus` | `port`, `id_bits`, `name`, `point` (`[x, y, z]`), `distance` (`5.0`, must be `> 0.05`) | Frames camera on entity (or selected entity) or world point. |
| `aeon_viewport_configure` | `viewport.configure` | `port`, `mode` (`"Select"` \| `"Translate"` \| `"Rotate"` \| `"Scale"`), `space` (`"World"` \| `"Local"`), `show_grid`, `wireframe`, `show_colliders` | Configures Edit gizmo mode/space and overlay toggles. |
| `aeon_list_assets` | `assets.list` | `port`, `kind`, `folder` | Lists indexed project assets from `Content/`/`Worlds/` or `assets/`. |

### E. Mode, Gameplay Input, Export, Logs & Screenshots (5 Remote Tools)

| Tool | RPC Method | Parameters (defaults) | Notes |
| :--- | :--- | :--- | :--- |
| `aeon_set_mode` | `engine.set_mode` | `port`, **req** `mode` (`"Edit"` \| `"Play"`, case-insensitive) | Switches execution mode live. |
| `aeon_game_input` | `input.game` | `port`, `keys_pressed`, `keys_released`, `mouse_buttons_pressed`, `mouse_buttons_released` (`"left"` \| `"right"` \| `"middle"`), `mouse_delta` (`[dx, dy]`), `scroll_delta` (`[dx, dy]`), `clear` (`false`) | Injects directly into `InputManager` for gameplay and free-fly look/movement. |
| `aeon_export_project` | `project.export` | `port`, `project_root` (`"."`), `output_dir` (`"dist_export/mcp"`), `target` (`"linux"` \| `"windows-gnu"` \| `"windows-msvc"` \| `"android"`, default `"linux"`), `compression` (`"lz4"` \| `"raw"`, default `"lz4"`), `build_binary` (`false`), `selected_worlds` (`[]`) | Runs `ae_export` to cook assets and optionally build/stage a standalone package. |
| `aeon_engine_logs` | `engine.logs` | `port`, `limit` (`50`, clamped `1..=200`), `level` (`"ERROR"` \| `"WARN"` \| `"INFO"` \| `"DEBUG"` \| `"TRACE"`) | Reads recent entries from the editor logger ring buffer. |
| `aeon_screenshot` | `render.screenshot` | `port`, `path`, `inline` (`true`), `max_width` (positive int; stdio wrapper defaults to `1280` when `inline: true` and omitted), `format` (`"png"` \| `"jpeg"` \| `"jpg"`, default `"png"`), `quality` (`85`, clamped `1..=100`, ignored for PNG) | When `inline: true`, `ae_mcp_server` sets `return_base64: true`, stays purely in memory if `path` is omitted, emits an MCP `image` block, and strips `data_base64` from the JSON text block. When `inline: false` and `path` is omitted, writes to `target/aeon_inspect_shot.png`. |

---

## 5. Supported Key Names

### `aeon_ui_key` (`parse_key_spec`)
- Named keys: `Escape` / `Esc`, `Enter` / `Return`, `Tab`, `Backspace`, `Delete` / `Del`, `Space` / `" "`, `ArrowLeft` / `Left`, `ArrowRight` / `Right`, `ArrowUp` / `Up`, `ArrowDown` / `Down`, `Home`, `End`, `F5`, `F2`.
- Single characters: any 1-character UTF-8 string (mapped to winit key codes for ASCII `a-z`/`A-Z` and `0-9`). Multi-character strings outside the named list fail with `"Unsupported key name"`.

### `aeon_game_input` (`parse_winit_key_code`)
- Everything supported by `parse_key_spec` that maps to a `WinitKeyCode`, plus:
  - `KeyA`–`KeyZ` (prefix `Key` + 1 ASCII letter)
  - `Digit0`–`Digit9` (prefix `Digit` + 1 ASCII digit)
  - `Shift` / `ShiftLeft`, `ShiftRight`, `Ctrl` / `Control` / `ControlLeft`, `ControlRight`, `Alt` / `AltLeft`, `AltRight`.

---

## 6. MCP Server Resources

- `initialize` returns `capabilities: { "tools": {}, "resources": {} }` and a short `instructions` string pointing clients to this resource.
- `resources/list` advertises `aeon://skills/aeon-mcp` (`mimeType: "text/markdown"`).
- `resources/read` with `params.uri == "aeon://skills/aeon-mcp"` returns this full embedded document. Any other URI returns JSON-RPC error `-32002`.

---

## 7. Common Pitfalls & Troubleshooting

- **`aeon_launch` timeout**: Inspect `target/aeon_inspect.log` and ensure no stale instance is already holding port `7878` (run `aeon_stop` or pass a distinct `port`).
- **Underscore in hex tag returns not found**: Pass `"0xDA000001"`, not `"0xDA00_0001"`.
- **`"Another inspect drag gesture is already in progress"` / `"Another keyboard injection sequence is already in progress"`**: Wait for the prior `aeon_ui_drag`, `aeon_ui_key`, or `aeon_ui_type` call to finish before sending another.
- **Oversized UI dump**: Always try `summary: true`, `only_popups: true`, `interactive_only: true`, `name_filter`, or `max_depth` before `full: true`.
- **Click target has no resolved rect**: Call `aeon_ui_dump` with `name_filter` or `tag` first; hidden/collapsed nodes or nodes in another tab/window may have zero rect or live in a floating window.
