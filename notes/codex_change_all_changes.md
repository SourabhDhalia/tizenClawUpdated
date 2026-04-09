# Codex Change Log - 2026-04-09

## Goal

Stabilize TizenClaw for Swiggy Instamart MCP usage with a local Ollama model, then verify the flow through both:

- `tizenclaw-cli`
- Web dashboard channel at `http://192.168.29.201:9091`

## Changes Made

### 1. Switched primary LLM backend to local Ollama

Updated [`/root/.tizenclaw/config/llm_config.json`](/root/.tizenclaw/config/llm_config.json):

- `active_backend`: `ollama`
- `fallback_backends`: `["gemini"]`

This avoids the previous primary-path failure where Gemini was returning HTTP `429`.

### 2. Set the local model to `qwen3.5:4b`

Updated Ollama settings in [`/root/.tizenclaw/config/llm_config.json`](/root/.tizenclaw/config/llm_config.json):

```json
"ollama": {
  "model": "qwen3.5:4b",
  "endpoint": "http://localhost:11434",
  "max_tokens": 4096,
  "num_ctx": 32768,
  "think": false
}
```

Reason for this choice:

- already installed locally
- better tool-call behavior than `qwen3:4b` in direct local tests
- still small enough for this machine
- suitable for local TizenClaw MCP use

### 3. Patched TizenClaw Ollama backend to honor config settings

Updated [`/root/.local/src/tizenclaw/src/tizenclaw/src/llm/ollama.rs`](/root/.local/src/tizenclaw/src/tizenclaw/src/llm/ollama.rs):

- added `default_max_tokens`
- added `num_ctx`
- added `think`
- read `max_tokens`, `num_ctx`, and `think` from config during backend initialization
- send `"think": self.think` in Ollama chat requests
- send `options.num_ctx` when configured
- use configured `max_tokens` instead of hardcoded output limits

This means the live Ollama requests now explicitly request:

- larger context window
- no reasoning / think output
- stable output token cap

## Rebuild and Deploy

Rebuilt from:

```bash
cd /root/.local/src/tizenclaw/src/tizenclaw
cargo build --release
```

Verified correct build output path:

```bash
/root/.local/src/tizenclaw/target/release/tizenclaw
```

Redeployed to:

```bash
/root/.tizenclaw/bin/tizenclaw
```

## Runtime State Verified

Verified live processes:

- `ollama serve`
- `tizenclaw`
- `tizenclaw-web-dashboard`
- `mcp_http_bridge.py`
- `mcp-server-sqlite`

Verified listening services:

- dashboard on `0.0.0.0:9091`
- Ollama on `:11434`

Verified daemon startup:

- primary backend initialized as `ollama`
- Swiggy MCP connected with `13 tools`
- SQLite MCP connected with `10 tools`
- total MCP tools loaded: `23`

## End-to-End Tests

### Test 1: CLI address lookup

Command used:

```bash
/root/.tizenclaw/bin/tizenclaw-cli --no-stream 'show my swiggy delivery addresses'
```

Result:

- success
- TizenClaw called `mcp_swiggy_instamart_get_addresses`
- returned 1 saved address

Observed response:

```text
I found your Swiggy delivery address:

1. Address ID: d735a6gh3ho6ttksclb0
   - Full address: Samsung R&d 126 Sector, HCL Technologies Limited, Noida-Greater Noida Expy, Sector 126, Noida, Uttar Pradesh 201303, India
   - Phone: ****0444
```

### Test 2: Web dashboard channel address lookup

HTTP endpoint used:

```bash
POST http://192.168.29.201:9091/api/chat
```

Prompt tested:

```text
show my swiggy delivery addresses
```

Verified through dashboard session API:

- session id: `web_1775698844009_2`
- session stored successfully
- assistant response generated successfully through the `web` channel

Session result:

```text
You have 1 saved delivery address:

1. Samsung R&d 126 Sector, HCL Technologies Limited, Noida-Greater Noida Expy, Sector 126, Noida, Uttar Pradesh 201303, India
```

Conclusion:

- yes, it works through the web dashboard channel too

### Test 3: CLI product search

Command used:

```bash
/root/.tizenclaw/bin/tizenclaw-cli --no-stream 'search for milk on swiggy instamart'
```

Final session result:

```text
I found milk products at Swiggy Instamart. Here are the available options:

Amul Taaza Tetra (200ml) - Available in stock
```

Important behavior observed in logs:

- the model did not take the cleanest path every time
- during the search flow it first called `mcp_swiggy_instamart_get_addresses`
- later it did call `mcp_swiggy_instamart_search_products`
- the final user-facing answer was correct

## Current Known Limitation

Address lookup is reliable.

Product search works, but tool selection is not perfectly deterministic for natural-language shopping prompts. With `qwen3.5:4b`, TizenClaw can still take an indirect path, such as:

- first calling `get_addresses`
- then calling `search_products`

For the most reliable product-search behavior, an explicit prompt still works best:

```text
use the mcp_swiggy_instamart_search_products tool to search for "milk"
```

## Current Effective Settings

### Active TizenClaw backend

- `ollama`

### Fallback backend

- `gemini`

### Active local model

- `qwen3.5:4b`

### Ollama endpoint

- `http://localhost:11434`

### Ollama request settings

- `max_tokens = 4096`
- `num_ctx = 32768`
- `think = false`

## Files Changed

- [`/root/.local/src/tizenclaw/src/tizenclaw/src/llm/ollama.rs`](/root/.local/src/tizenclaw/src/tizenclaw/src/llm/ollama.rs)
- [`/root/.tizenclaw/config/llm_config.json`](/root/.tizenclaw/config/llm_config.json)

## Useful Verification Commands

### Check daemon and dashboard

```bash
pgrep -fa 'tizenclaw|ollama'
ss -ltnp | rg ':9091|:11434'
```

### Check MCP connections

```bash
strings /tmp/tizenclaw.log | grep -E 'MCP|ready|ollama|qwen'
```

### CLI address test

```bash
/root/.tizenclaw/bin/tizenclaw-cli --no-stream 'show my swiggy delivery addresses'
```

### Dashboard API address test

```bash
curl -s http://192.168.29.201:9091/api/chat \
  -H 'Content-Type: application/json' \
  -d '{"prompt":"show my swiggy delivery addresses"}'
```

### Dashboard session verification

```bash
curl -s 'http://192.168.29.201:9091/api/sessions?date=2026-04-09'
curl -s 'http://192.168.29.201:9091/api/sessions/web_1775698844009_2'
```
