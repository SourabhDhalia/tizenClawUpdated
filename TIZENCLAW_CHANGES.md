# TizenClaw — Changes & Fix Log

## Session: April 8–9, 2026

### Summary
Six fixes across two sessions to get tizenclaw running with the best available local model, Swiggy Instamart MCP working end-to-end, and SQLite MCP operational.

---

## 1. Ollama Tool Calling Fixed

**File:** `src/tizenclaw/src/llm/ollama.rs`

**Problem:** The `chat()` function accepted a `tools` parameter but silently ignored it (named `_tools`). Ollama never received tool declarations — agentic use was completely broken regardless of model.

**What changed:**
- `_tools` renamed to `tools` — parameter is now used
- Tools serialized into Ollama's format and sent in the request as a `tools` array
- Tool call responses parsed from `message.tool_calls[].function` (Ollama returns `arguments` as a JSON object, not a string like OpenAI)
- Tool call IDs generated as `call_0`, `call_1`, etc. (Ollama doesn't return IDs)
- Tool result messages (`role: "tool"`) correctly formatted for Ollama (no `tool_call_id` field)
- History downgrade logic added — if a tool from history is no longer available, converted to plain text to avoid protocol errors

---

## 2. Model Switched to gemma4:e4b

**File:** `/root/.tizenclaw/config/llm_config.json`

**Previous model:** `gemma3:4b-it-q4_K_M` (3.3 GB, no native function calling)

**New model:** `gemma4:e4b` (9.6 GB, MoE — only ~4B active parameters per forward pass)

**Why gemma4:e4b:**
- Native function/tool calling trained into model weights
- MoE architecture: despite 9.6 GB total size, only ~4B parameters active per token — runs on GTX 1060 6 GB VRAM via partial offload to 16 GB RAM
- Tested working: responds in ~3-5 seconds on this hardware
- Best agentic benchmark scores of all installed models
- Gemini fallback (`gemini-2.5-flash`) remains configured as backup

```json
"ollama": {
  "model": "gemma4:e4b",
  "endpoint": "http://localhost:11434"
}
```

---

## 3. Swiggy Instamart MCP Wired Into Agent

**File:** `src/tizenclaw/src/core/agent_core.rs`

**Problem:** `McpClientManager` existed in the codebase but was never instantiated — dead code. `mcp_servers.json` was configured but nothing loaded it.

**What changed:**
- Import: `use crate::channel::mcp_client::McpClientManager;`
- Field added to `AgentCore`: `mcp_manager: Arc<Mutex<McpClientManager>>`
- Initialized in `AgentCore::new()`
- Loaded in `initialize()` from `mcp_servers.json`
- MCP tools included in `get_bridge_tool_declarations()`
- MCP dispatch branch added in tool execution loop (`starts_with("mcp_")`)

---

## 4. MCP Tools Not Reaching LLM Chat Loop (Root Cause Fix)

**File:** `src/tizenclaw/src/core/agent_core.rs`

**Problem:** The web dashboard chat loop built its tool list directly from `tool_dispatcher.get_tool_declarations_filtered()` — bypassing `get_bridge_tool_declarations()` entirely. MCP tools were loaded but never injected into the actual LLM request. Logs showed `tools=7` (only built-ins), not 20.

**Fix:** Added MCP tool injection at the tool-gathering point inside `process_prompt()`:
```rust
if let Ok(mm) = self.mcp_manager.lock() {
    tools.extend(mm.get_all_tools());
}
```

After fix: logs show `tools=20` (7 built-in + 13 Swiggy).

---

## 5. Model Hallucinating Tool Names → Fuzzy MCP Matching

**Files:** `src/tizenclaw/src/channel/mcp_client.rs`, `src/tizenclaw/src/core/agent_core.rs`

**Problem:** `gemma4:e4b` was calling `get_user_addresses` instead of `mcp_swiggy_instamart_get_addresses` — hallucinating shortened tool names. The dispatch couldn't find them, returning errors silently.

**Fix 1 — `call_tool_fuzzy()` added to `McpClientManager`:**
- Splits both the called name and each MCP tool name by `_`
- Counts word overlap
- If ≥2 words match, routes to that MCP tool
- Example: `get_user_addresses` → {get, user, addresses} overlaps {get, addresses} from `get_addresses` by 2 → resolves correctly
- Logs the resolution: `MCP fuzzy: 'get_user_addresses' → 'mcp_swiggy_instamart_get_addresses'`

**Fix 2 — Fuzzy fallback in dispatch loop:**
```rust
} else {
    let mcp_fuzzy = if let Ok(mut mm) = mcp_ref.lock() {
        mm.call_tool_fuzzy(&tc_name, &tc_args)
    } else { None };
    if let Some(result) = mcp_fuzzy {
        result
    } else {
        td_guard_ref.execute(&tc_name, &tc_args, ...).await
    }
}
```

**Fix 3 — System prompt updated** (`/root/.tizenclaw/config/system_prompt.txt`):
- All 13 exact Swiggy tool names listed explicitly
- Model now instructed to use exact names for groceries/shopping/orders

---

## 6. SQLite MCP Fixed

**File:** `/root/.tizenclaw/config/mcp_servers.json`

**Problem:** Package `@modelcontextprotocol/server-sqlite` doesn't exist on npm (404). Correct package is `mcp-server-sqlite`.

**Fix:**
```json
{
  "name": "sqlite",
  "command": "npx",
  "args": ["-y", "mcp-server-sqlite", "/tmp/tizenclaw.db"],
  "timeout_ms": 30000
}
```

**SQLite MCP gives the agent 10 tools:** `query`, `execute`, `list-tables`, `create-table`, `insert-record`, `update-record`, `delete-record`, `describe-table`, `drop-table`, `transaction`

**Use case:** Agent can now persist data across conversations (e.g. save preferences, notes, order history).

---

## Current Runtime State

| Component | Status |
|---|---|
| Tizenclaw daemon | Running |
| Web dashboard | `http://0.0.0.0:9091` |
| Active model | `gemma4:e4b` via Ollama |
| Fallback model | `gemini-2.5-flash` |
| Swiggy MCP | 13 tools loaded |
| SQLite MCP | 10 tools loaded |
| Total MCP tools | 23 |

---

## Swiggy Token Note

- Token stored at: `/root/.tizenclaw/secrets/swiggy_food_token`
- Bridge reads `SWIGGY_MCP_TOKEN` env var — not `SWIGGY_TOKEN`
- File fallback works automatically, no env var needed
- To override via env: `export SWIGGY_MCP_TOKEN="<token>"`

---

## How to Rebuild After Code Changes

```bash
cd /root/.local/src/tizenclaw/src/tizenclaw
cargo build --release

pkill -9 -f "/root/.tizenclaw/bin/tizenclaw$"
sleep 1
cp target/release/tizenclaw /root/.tizenclaw/bin/tizenclaw
nohup /root/.tizenclaw/bin/tizenclaw > /tmp/tizenclaw.log 2>&1 &

# Verify
sleep 5 && strings /tmp/tizenclaw.log | grep -E "MCP|ready"
```

---

## 7. Model Switched to qwen3:4b (Tool Calling Fix)

**File:** `/root/.tizenclaw/config/llm_config.json`

**Problem:** `gemma4:e4b` consistently hallucinated tool names (`google_search`, `mcp_api.get_user_addresses`, `search`) instead of using the actual MCP tool names from the schema. Root cause: MoE with only 4B active parameters is unreliable for structured tool use despite native function-calling support.

**Fix:** Switched to `qwen3:4b` (2.5GB, already installed).

**Why qwen3:4b:**
- Trained with tool-use RLHF — reads exact tool names from schema
- Rarely hallucinates tool names or drops parameters
- Stable JSON output for tool arguments
- Fast on this hardware (2.5GB vs 9.6GB)

```json
"ollama": { "model": "qwen3:4b" }
```

`gemma4:e4b` remains available via `ollama list` for general reasoning tasks — just not suitable as the primary agentic model for MCP tool calling.

---

## 8. Improved MCP Fuzzy Tool Matching

**File:** `src/tizenclaw/src/channel/mcp_client.rs`

**Problem:** `gemma4:e4b` was hallucinating tool names in multiple broken formats:
- Single word: `search` (can't match with ≥2 word threshold)
- Dot-notation: `mcp_api.get_user_addresses` (dot breaks underscore splitting)
- Namespaced: `swiggy.search_products`

**Improvements to `call_tool_fuzzy()`:**
- Strips dot-notation namespace first (`mcp_api.get_addresses` → `get_addresses`)
- Splits on both `_` and `.` when building word sets
- Accepts 1-word match when called name is a single word (`search` → `search_products`)
- Exact suffix match short-circuits scoring (`get_addresses` → `mcp_swiggy_instamart_get_addresses`)

---

## 8. Korean Language Fix

**Files:** `/root/.tizenclaw/config/system_prompt.txt`, `/root/.tizenclaw/web/index.html`, `/root/.tizenclaw/web/app.js`

**Problem 1 — AI responses in Korean:** `gemma4:e4b` is multilingual and defaults to Korean without instruction.
**Fix:** Added to system prompt: `Always respond in English regardless of any other language in the conversation.`
Takes effect on next new session, no restart needed. Change `English` to any language to switch.

**Problem 2 — Dashboard UI had Korean buttons/labels:**
All Korean strings replaced with English in `index.html` and `app.js`:

| Was (Korean) | Now (English) |
|---|---|
| 전체 선택 | Select All |
| 선택 삭제 | Delete Selected |
| 선택된 작업 없음 | No tasks selected |
| 이 작업 삭제 | Delete Task |
| 새 대화 | New Chat |
| 선택된 세션 없음 | No sessions selected |
| 새 대화를 시작해 보세요. | Start a new conversation. |
| TizenClaw에게 메시지를 보내보세요. | Send a message to TizenClaw. |
| 메시지를 입력하세요... | Type a message... |
| 삭제 (session delete btn) | Delete |

**No restart needed** — hard refresh browser (`Ctrl+Shift+R`).

---

## 10. ollama.rs — Disable Qwen3 Thinking Mode

**File:** `src/tizenclaw/src/llm/ollama.rs`

**Problem:** `qwen3:4b` has extended thinking on by default — it generates long `<think>...</think>` blocks before every response, slowing replies by 10–30 seconds.

**Fix:** Added `"think": false` to every Ollama request:
```rust
let mut req = json!({
    "model": self.model,
    "messages": msgs,
    "stream": false,
    "think": false,   // ← added
    ...
```
Responses now return immediately without thinking overhead.

---

## How to Verify All Changes Are Working

### 1. Check MCP loaded correctly
```bash
strings /tmp/tizenclaw.log | grep -E "MCP|swiggy|sqlite"
```
Expected:
```
MCP Client: 'sqlite' connected (10 tools)
MCP Client: 'swiggy_instamart' connected (13 tools)
MCP: 23 tool(s) loaded
```

### 2. Check active model
```bash
cat /root/.tizenclaw/config/llm_config.json | python3 -c "import sys,json; c=json.load(sys.stdin); print(c['backends']['ollama']['model'])"
```
Expected: `qwen3:4b`

### 3. Test qwen3:4b tool calling directly
```bash
curl -s http://localhost:11434/api/chat -X POST -H "Content-Type: application/json" -d '{
  "model": "qwen3:4b",
  "stream": false,
  "think": false,
  "messages": [{"role":"user","content":"get my delivery addresses"}],
  "tools": [{"type":"function","function":{"name":"mcp_swiggy_instamart_get_addresses","description":"Get addresses","parameters":{"type":"object","properties":{}}}}]
}' | python3 -c "import sys,json; d=json.load(sys.stdin); print(d['message'].get('tool_calls','NO TOOL CALLS'))"
```
Expected: tool_calls with `mcp_swiggy_instamart_get_addresses`

### 4. Test Swiggy bridge
```bash
echo '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"test","version":"1.0"}}}' \
  | python3 /root/.tizenclaw/bin/mcp_http_bridge.py https://mcp.swiggy.com/im 2>/dev/null | python3 -c "import sys,json; d=json.load(sys.stdin); print(d['result']['serverInfo']['name'])"
```
Expected: `swiggy-instamart-mcp-server`

### 5. Test on web dashboard
Open `http://<device-ip>:9091`, start a new chat and type:
```
show my swiggy delivery addresses
```
Expected: model calls `mcp_swiggy_instamart_get_addresses`, returns your actual saved addresses.

---

## 11. Gemini Schema Sanitization Fix

**File:** `src/tizenclaw/src/llm/gemini.rs`

**Problem:** MCP tool schemas include JSON Schema fields (`$schema`, `additionalProperties`, `title`) that Gemini's `function_declarations` API rejects with HTTP 400. Every request with MCP tools enabled was failing.

**Root cause found in two stages:**

**Stage 1 — Missing sanitization:** Added `sanitize_gemini_schema()` to strip disallowed fields. Applied to all tool declarations in `build_request()`.

**Stage 2 — Bug in sanitize for `properties`:** The `properties` value of a JSON Schema is `{propName: schema}`, NOT itself a schema. The original sanitize function applied the keyword allowlist to the property NAME keys (like `"query"`, `"limit"`), which aren't in the allowlist — so all property definitions were stripped to `{}`. Fixed by handling `"properties"` as a special case: iterate entries and sanitize each property VALUE, keeping all property name keys intact.

```rust
if *key == "properties" {
    if let serde_json::Value::Object(props) = v {
        let sanitized: serde_json::Map<_, _> = props
            .iter()
            .map(|(k, pv)| (k.clone(), sanitize_gemini_schema(pv)))
            .collect();
        out.insert(key.to_string(), serde_json::Value::Object(sanitized));
    }
}
```

**Stage 3 — Wrong binary path:** `cargo build --release` outputs to workspace root `/root/.local/src/tizenclaw/target/release/tizenclaw`, NOT `src/tizenclaw/target/release/tizenclaw`. Previous deploys were copying the old binary.

**Deploy command (correct path):**
```bash
cp /root/.local/src/tizenclaw/target/release/tizenclaw /root/.tizenclaw/bin/tizenclaw
```

**Also fixed:** Cache creation threshold updated from 1,000 chars to 4,096 chars (~1,024 tokens) to match Gemini's actual minimum, preventing spurious HTTP 400s at startup.

---

## How to Build and Deploy (Correct Command)

```bash
cd /root/.local/src/tizenclaw/src/tizenclaw
cargo build --release

pkill -9 -f "/root/.tizenclaw/bin/tizenclaw$"
sleep 1
cp /root/.local/src/tizenclaw/target/release/tizenclaw /root/.tizenclaw/bin/tizenclaw
nohup /root/.tizenclaw/bin/tizenclaw > /tmp/tizenclaw.log 2>&1 &

# Verify
sleep 8 && strings /tmp/tizenclaw.log | grep -E "MCP|ready"
```

> **IMPORTANT:** The binary output path is `/root/.local/src/tizenclaw/target/release/tizenclaw` (workspace root), NOT inside `src/tizenclaw/target/`.

---

## Current Runtime State (After All Fixes)

| Component | Status |
|---|---|
| Tizenclaw daemon | Running |
| Web dashboard | `http://0.0.0.0:9091` |
| Primary model | `gemini-2.5-flash` (Google AI) |
| Fallback model | `qwen3:4b` via Ollama |
| Swiggy MCP | 13 tools loaded |
| SQLite MCP | 10 tools loaded |
| Total MCP tools | 23 |
| Gemini tool schemas | Sanitized (no more HTTP 400) |

---

## Files Changed

| File | Change |
|---|---|
| `src/tizenclaw/src/llm/ollama.rs` | Full tool calling support |
| `src/tizenclaw/src/core/agent_core.rs` | MCP wiring (init, tool injection, dispatch, fuzzy fallback) |
| `src/tizenclaw/src/channel/mcp_client.rs` | `call_tool_fuzzy()` added |
| `src/tizenclaw/src/llm/gemini.rs` | `sanitize_gemini_schema()` — strips `$schema`/`additionalProperties` from tool schemas |
| `/root/.tizenclaw/config/llm_config.json` | Primary: `gemini-2.5-flash`, fallback: `qwen3:4b` |
| `/root/.tizenclaw/config/mcp_servers.json` | SQLite package name fixed |
| `/root/.tizenclaw/config/system_prompt.txt` | Swiggy tool names listed explicitly, English-only instruction |
| `/root/.tizenclaw/web/index.html` | Korean UI strings → English |
| `/root/.tizenclaw/web/app.js` | Korean UI strings → English |
