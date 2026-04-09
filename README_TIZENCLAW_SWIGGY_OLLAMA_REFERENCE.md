# TizenClaw + Swiggy Instamart + Ollama Reference

## Purpose

This document explains the exact setup and workflow used to make TizenClaw work with:

- local Ollama as the primary LLM backend
- Swiggy Instamart MCP as a tool provider
- both CLI and web dashboard usage

Use this as a reference for future changes, internal rollout, or adaptation into a company Tizen / Samsung environment.

## What Was Achieved

Working state:

- TizenClaw uses local `ollama` as primary backend
- active model is `qwen3.5:4b`
- Swiggy Instamart MCP connects successfully
- TizenClaw can fetch saved Swiggy delivery addresses
- TizenClaw can search Instamart products
- web dashboard channel also works

Verified working paths:

- `tizenclaw-cli`
- dashboard API at `http://<host>:9091/api/chat`

## High-Level Architecture

```text
User
  -> TizenClaw CLI or Web Dashboard
  -> TizenClaw Agent
  -> Ollama local model
  -> MCP tool call
  -> mcp_http_bridge.py
  -> https://mcp.swiggy.com/im
  -> Swiggy Instamart
```

## Main Problem That Was Fixed

The original failure path was:

1. TizenClaw used `gemini` as primary backend
2. Gemini returned HTTP `429`
3. fallback tried Ollama
4. Ollama path was not the main path, and TizenClaw behavior was not tuned for local tool-calling

The fix was to make local Ollama the main path and configure it specifically for TizenClaw tool use.

## Final Working Settings

### Active LLM backend

- `ollama`

### Fallback backend

- `gemini`

### Active local model

- `qwen3.5:4b`

### Ollama request settings

- `max_tokens = 4096`
- `num_ctx = 32768`
- `think = false`

## Why `qwen3.5:4b`

This was chosen because:

- it was already installed locally
- it produced cleaner tool calls than `qwen3:4b`
- it is small enough for this machine
- it works well enough for MCP tool usage in TizenClaw

Direct local comparison showed:

- `qwen3:4b` often emitted long reasoning text around tool calls
- `qwen3.5:4b` produced cleaner function-call output

## Files That Were Changed

### 1. TizenClaw Ollama backend

File:

- [`/root/.local/src/tizenclaw/src/tizenclaw/src/llm/ollama.rs`](/root/.local/src/tizenclaw/src/tizenclaw/src/llm/ollama.rs)

What changed:

- added support for reading `max_tokens` from config
- added support for reading `num_ctx` from config
- added support for reading `think` from config
- passed `think` into Ollama chat request
- passed `options.num_ctx` into Ollama chat request
- used configured output token limit instead of hardcoded value

Why:

- TizenClaw needed explicit context control for larger prompts and MCP schemas
- Qwen models behave better in this setup with `think = false`

### 2. Live TizenClaw LLM config

File:

- [`/root/.tizenclaw/config/llm_config.json`](/root/.tizenclaw/config/llm_config.json)

Final effective config:

```json
{
  "active_backend": "ollama",
  "fallback_backends": ["gemini"],
  "backends": {
    "ollama": {
      "model": "qwen3.5:4b",
      "endpoint": "http://localhost:11434",
      "max_tokens": 4096,
      "num_ctx": 32768,
      "think": false
    },
    "gemini": {
      "model": "gemini-2.5-flash",
      "api_key": "<keep your own key here>"
    }
  }
}
```

Do not commit real API keys or tokens into company repos.

## Swiggy MCP Requirements

### Swiggy bridge script

Required file:

- `/root/.tizenclaw/bin/mcp_http_bridge.py`

### Swiggy token

Required file:

- `/root/.tizenclaw/secrets/swiggy_food_token`

The bridge reads the token from that file.

### MCP server config

Required file:

- [`/root/.tizenclaw/config/mcp_servers.json`](/root/.tizenclaw/config/mcp_servers.json)

Expected Swiggy section:

```json
{
  "name": "swiggy_instamart",
  "command": "python3",
  "args": [
    "/root/.tizenclaw/bin/mcp_http_bridge.py",
    "https://mcp.swiggy.com/im"
  ],
  "timeout_ms": 30000
}
```

## Build and Deploy Procedure

### Build

```bash
cd /root/.local/src/tizenclaw/src/tizenclaw
cargo build --release
```

Important:

The built binary was produced at:

```bash
/root/.local/src/tizenclaw/target/release/tizenclaw
```

Not at:

```bash
/root/.local/src/tizenclaw/src/tizenclaw/target/release/tizenclaw
```

### Deploy

```bash
cp /root/.local/src/tizenclaw/target/release/tizenclaw /root/.tizenclaw/bin/tizenclaw
```

### Start / restart

```bash
pkill -9 -f "/root/.tizenclaw/bin/tizenclaw$"
sleep 1
nohup /root/.tizenclaw/bin/tizenclaw > /tmp/tizenclaw.log 2>&1 &
```

### Verify startup

```bash
strings /tmp/tizenclaw.log | grep -E "MCP|ready|ollama|qwen"
```

Expected signals:

- primary backend initialized as `ollama`
- `swiggy_instamart` connected
- total MCP tools loaded
- daemon ready

## Live Runtime Checks

### Process checks

```bash
pgrep -fa 'tizenclaw|ollama|mcp_http_bridge.py|mcp-server-sqlite'
```

### Port checks

```bash
ss -ltnp | rg ':9091|:11434'
```

Expected:

- dashboard on `9091`
- Ollama on `11434`

## How I Tested It

### Test 1: CLI address lookup

```bash
/root/.tizenclaw/bin/tizenclaw-cli --no-stream 'show my swiggy delivery addresses'
```

Observed result:

- successful response
- Swiggy saved address returned
- daemon log confirmed `mcp_swiggy_instamart_get_addresses`

### Test 2: Web dashboard channel

Dashboard URL:

```text
http://192.168.29.201:9091
```

Dashboard API path tested:

```bash
curl -s http://192.168.29.201:9091/api/chat \
  -H 'Content-Type: application/json' \
  -d '{"prompt":"show my swiggy delivery addresses"}'
```

The web request was verified through the stored web session:

- `web_1775698844009_2`

Observed result:

- web channel worked
- TizenClaw called Swiggy address tool
- assistant returned the saved address

### Test 3: Product search

```bash
/root/.tizenclaw/bin/tizenclaw-cli --no-stream 'search for milk on swiggy instamart'
```

Observed result:

- search eventually worked
- assistant returned milk product results

Example result:

```text
Amul Taaza Tetra (200ml) - Available in stock
```

## Important Behavior Notes

### 1. Address flow is reliable

The address lookup path is working cleanly.

### 2. Search flow works, but tool routing is not always ideal

Natural-language search prompts can still take an indirect path.

Observed behavior:

- sometimes TizenClaw first calls `mcp_swiggy_instamart_get_addresses`
- then later calls `mcp_swiggy_instamart_search_products`
- final user-visible answer is still correct

This means:

- functionality works
- tool selection is not perfectly deterministic

### 3. Explicit tool instructions are still useful

For more reliable shopping/search behavior, this prompt is better:

```text
use the mcp_swiggy_instamart_search_products tool to search for "milk"
```

## Recommended Internal Usage Pattern

For company use, I would recommend:

1. Keep Ollama as primary for local/offline-capable tool use.
2. Keep Gemini or another hosted model only as fallback.
3. Treat Swiggy token storage as a secret-management problem, not a config problem.
4. Do not hardcode tokens or API keys into tracked files.
5. Keep explicit system prompt guidance for exact MCP tool names.
6. Add prompt-level guidance for shopping flows if product search needs to be more deterministic.

## Suggested Next Improvements

If you want this to be stronger for company / Samsung integration, the next improvements should be:

### A. Improve shopping prompt routing

Current issue:

- a generic search prompt can still route through addresses first

Recommended fix:

- add a stronger routing rule in the system prompt or planner layer:
  - if prompt includes grocery product intent, prefer `mcp_swiggy_instamart_search_products`
  - use `get_addresses` only if address context is missing

### B. Add model-level guardrails for MCP tool choice

Recommended:

- add explicit examples in the system prompt for:
  - address lookup
  - product search
  - cart actions
  - order history

### C. Add a company-safe deployment layout

For a Samsung / company environment, consider:

- moving secrets to a managed secret store
- moving local config paths under a company-owned service directory
- adding supervised service startup via systemd or company runtime manager
- adding health checks for Ollama and MCP bridge

### D. Add regression tests

Recommended automated tests:

- address lookup prompt -> calls `mcp_swiggy_instamart_get_addresses`
- product search prompt -> calls `mcp_swiggy_instamart_search_products`
- dashboard `/api/chat` request -> creates `web_*` session and returns assistant text

## Minimal Reference Commands

### Confirm model config

```bash
cat /root/.tizenclaw/config/llm_config.json
```

### Confirm Ollama model is installed

```bash
ollama list
```

### Confirm MCP startup

```bash
strings /tmp/tizenclaw.log | grep -E 'MCP|ready|ollama|qwen'
```

### CLI test

```bash
/root/.tizenclaw/bin/tizenclaw-cli --no-stream 'show my swiggy delivery addresses'
```

### Dashboard API test

```bash
curl -s http://192.168.29.201:9091/api/chat \
  -H 'Content-Type: application/json' \
  -d '{"prompt":"show my swiggy delivery addresses"}'
```

### Inspect saved sessions

```bash
curl -s 'http://192.168.29.201:9091/api/sessions?date=2026-04-09'
```

## Related Files

- [`/root/claudeCodeTest/codex_change_all_changes.md`](/root/claudeCodeTest/codex_change_all_changes.md)
- [`/root/claudeCodeTest/SWIGGY_MCP_README.md`](/root/claudeCodeTest/SWIGGY_MCP_README.md)
- [`/root/claudeCodeTest/TIZENCLAW_CHANGES.md`](/root/claudeCodeTest/TIZENCLAW_CHANGES.md)

## Final Conclusion

Current state is usable.

The dashboard path works.
The CLI path works.
Swiggy address lookup works.
Swiggy product search works.

The main remaining quality issue is not connectivity anymore. It is routing quality for some natural-language shopping prompts.
