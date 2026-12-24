# ae-ui-platform-a11y

Desktop OS accessibility bridge isolating `accesskit_winit` and `tts` from the headless `ae_ui` crate stack.

## Responsibilities

- **`OsScreenReaderAdapter`**: Wraps `accesskit_winit::Adapter` using zero `unsafe` code, forwarding window events, publishing incremental `TreeUpdate` payloads, and buffering incoming `ActionRequest` commands via `drain_actions()`.
- **`OsTtsBackend`**: Implements `ae_ui_core::UiTtsBackend` for desktop live-region speech announcements.
- **Android targets**: Compiles to harmless no-op stubs without pulling desktop windowing or speech dependencies.

## Features

### `linux-speechd` (opt-in on Linux)

- On **Windows** and **macOS**, `tts` is enabled automatically with default platform backends.
- On **Linux**, `tts` via `speech-dispatcher` is gated behind the opt-in feature:

```toml
ae-ui-platform-a11y = { workspace = true, features = ["linux-speechd"] }
```

- **Why opt-in?** `speech-dispatcher-sys` invokes `bindgen` at build time and requires host `libclang` plus `speech-dispatcher` development headers.
- When `linux-speechd` is disabled on Linux, `OsTtsBackend` operates cleanly as a non-panicking no-op sink so builds and CI succeed without extra system packages.
