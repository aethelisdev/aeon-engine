# Aeon Runtime

Standalone, editor-free exported game player executable layered directly on `ae_app` and `ae_ui`.

## Scope
- **In scope**: Runtime window loop, `platform_bridge` (`RuntimePlatformState`, `map_winit_ime`, Android `content_rect()` / soft-keyboard shift, fractional DPI, multi-window HUD registry, XR `WorldSpace` ray projection), `.aepak` / VFS world discovery (`world_loader`), embedded pak execution, and standalone scripting playback.
- **Out of scope**: Editor state (`ae_editor`), IDE UI (`ae_editor_ui`), OS file dialogs (`rfd`), MCP inspection, and duplicated gameplay loops.
