# Aeon MCP

Live UI inspection server, visual feedback overlay, and host trait (`McpHost`, `McpSession`) for headless inspection and UI diagnostics.

## Scope
- **In scope**: Stdio MCP server/client bridge (`ae_mcp_server`), localhost HTTP JSON-RPC inspection server (`InspectBridge`), node tree queries, synthetic pointer/key event injection, screenshot readback, and the embedded English skill guide (`skills/aeon-mcp/SKILL.md`, served at MCP resource `aeon://skills/aeon-mcp`, printable via `ae_mcp_server --print-skill`, and registered for agent discovery via `.agents/skills.json`).
- **Out of scope**: Direct ECS/renderer ownership (accessed strictly through the `McpHost` contract).
