# Swiggy Instamart MCP with TizenClaw

## What is MCP?

MCP (Model Context Protocol) lets TizenClaw talk to external services as tools. The Swiggy Instamart MCP server exposes grocery shopping as 13 callable tools — the AI agent can search products, manage a cart, place orders, and track delivery automatically when you ask it to.

---

## Architecture

```
User (web dashboard)
       │
       ▼
TizenClaw Agent (gemma4:e4b via Ollama)
       │  tool call: mcp_swiggy_instamart_search_products
       ▼
mcp_http_bridge.py          ← stdio bridge (spawned as child process)
       │  HTTP POST JSON-RPC
       ▼
https://mcp.swiggy.com/im   ← Swiggy MCP HTTP server
       │
       ▼
  Swiggy Instamart API
```

**Why a bridge?** TizenClaw's MCP client speaks stdio (stdin/stdout JSON-RPC). Swiggy's MCP server is HTTP. The bridge translates between the two.

---

## Setup

### 1. Token

Your Swiggy auth token is stored at:
```
/root/.tizenclaw/secrets/swiggy_food_token
```

The bridge reads it automatically. To refresh it (if it expires), replace the file contents with your new JWT token from Swiggy.

> **Note:** The env var the bridge reads is `SWIGGY_MCP_TOKEN` — not `SWIGGY_TOKEN`. The file fallback means you don't need any env var set.

### 2. Config

`/root/.tizenclaw/config/mcp_servers.json`:
```json
{
  "servers": [
    {
      "name": "swiggy_instamart",
      "command": "python3",
      "args": [
        "/root/.tizenclaw/bin/mcp_http_bridge.py",
        "https://mcp.swiggy.com/im"
      ],
      "timeout_ms": 30000
    }
  ]
}
```

No changes needed here unless the endpoint changes.

---

## Available Tools (13 total)

All tools are prefixed `mcp_swiggy_instamart_` when called by the agent.

| Tool | What it does |
|---|---|
| `get_addresses` | List your saved delivery addresses |
| `create_address` | Add a new delivery address |
| `delete_address` | Remove a saved address |
| `search_products` | Search for grocery products at your address |
| `your_go_to_items` | Fetch your frequently/recently ordered items |
| `get_cart` | See current cart contents |
| `update_cart` | Add/remove items from cart |
| `clear_cart` | Empty the cart |
| `checkout` | Place and confirm an order |
| `get_orders` | Fetch order history |
| `get_order_details` | Details for a specific order by ID |
| `track_order` | Real-time order tracking |
| `report_error` | Report MCP issues to Swiggy team |

---

## Testing on the Web Dashboard

Open `http://<device-ip>:9091` in your browser.

### Step 1 — Verify tools are loaded

```
what swiggy tools do you have?
```
Expected: model lists the 13 `mcp_swiggy_instamart_*` tools.

### Step 2 — Search for a product

```
search for milk on swiggy instamart
```
or
```
find bread on instamart
```
Expected: model calls `mcp_swiggy_instamart_search_products` and returns results.

### Step 3 — Full shopping flow

```
show my saved addresses
```
```
search for eggs and add 1 dozen to cart
```
```
show my cart
```
```
what were my last orders?
```

### If the model ignores tools (acts like it doesn't know Swiggy)

Force it explicitly:
```
use the mcp_swiggy_instamart_search_products tool to search for "tomato"
```
This bypasses any ambiguity in tool selection.

---

## Debugging Commands

### Check if tizenclaw is running
```bash
pgrep -a tizenclaw
```

### Check MCP startup in logs
```bash
strings /tmp/tizenclaw.log | grep -i "mcp\|swiggy"
```
Expected output:
```
MCP Client: 'swiggy_instamart' connected (13 tools)
MCP: 13 tool(s) loaded
```

### Check how many tools are being sent to the model per request
```bash
strings /tmp/tizenclaw.log | grep "tool_schema_chars" | tail -5
```
Look for `tools=20` (7 built-in + 13 MCP = ~20 total). If still showing `tools=7`, MCP isn't being injected.

### Test the bridge manually
```bash
echo '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"test","version":"1.0"}}}' \
  | python3 /root/.tizenclaw/bin/mcp_http_bridge.py https://mcp.swiggy.com/im
```
Expected: JSON response with `serverInfo.name = "swiggy-instamart-mcp-server"`

### List all Swiggy tools via bridge
```bash
echo '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"test","version":"1.0"}}}
{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}' \
  | python3 /root/.tizenclaw/bin/mcp_http_bridge.py https://mcp.swiggy.com/im
```

### Test token validity
```bash
TOKEN=$(cat /root/.tizenclaw/secrets/swiggy_food_token)
curl -s https://mcp.swiggy.com/im \
  -X POST \
  -H "Content-Type: application/json" \
  -H "Accept: application/json, text/event-stream" \
  -H "Authorization: Bearer $TOKEN" \
  -d '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"test","version":"1.0"}}}'
```
- If you get `serverInfo` back → token is valid
- If you get `invalid_token` → token has expired, get a new one from Swiggy

### Tail live logs
```bash
tail -f /tmp/tizenclaw.log | strings | grep -E "mcp|MCP|tool|swiggy"
```

### Check which model is active
```bash
cat /root/.tizenclaw/config/llm_config.json | python3 -c "import sys,json; c=json.load(sys.stdin); print(c['backends']['ollama']['model'])"
```

### Restart tizenclaw
```bash
pkill -9 -f "/root/.tizenclaw/bin/tizenclaw$"
sleep 1
nohup /root/.tizenclaw/bin/tizenclaw > /tmp/tizenclaw.log 2>&1 &
sleep 5
strings /tmp/tizenclaw.log | grep -E "MCP|ready"
```

---

## Common Issues & Fixes

### "I don't have information about Swiggy"

**Cause:** MCP tools not being injected into the LLM context.

**Check:** `strings /tmp/tizenclaw.log | grep "tool_schema_chars"` — if `tools=7` (not ~33), the fix in `agent_core.rs` didn't apply.

**Fix:** Rebuild and redeploy (see [`./TIZENCLAW_CHANGES.md`](./TIZENCLAW_CHANGES.md)).

---

### Model calls wrong tool name (e.g. `get_user_addresses` instead of `mcp_swiggy_instamart_get_addresses`)

**Cause:** `gemma4:e4b` sometimes hallucinates shorter tool names.

**Already handled:** Fuzzy matching in `McpClientManager.call_tool_fuzzy()` resolves these automatically using word overlap (≥2 matching words). You'll see this in logs:
```
MCP fuzzy: 'get_user_addresses' → 'mcp_swiggy_instamart_get_addresses'
```
If fuzzy matching also fails, the system prompt now lists all 13 exact tool names to guide the model.

---

### Token expired

**Symptom:** Bridge returns `invalid_token` error.

**Fix:** Get a fresh JWT from Swiggy (log into Swiggy app/web, extract token from network requests or re-authenticate via MCP OAuth flow), then:
```bash
echo "your_new_token_here" > /root/.tizenclaw/secrets/swiggy_food_token
# Restart tizenclaw to reconnect
pkill -9 -f "/root/.tizenclaw/bin/tizenclaw$"
nohup /root/.tizenclaw/bin/tizenclaw > /tmp/tizenclaw.log 2>&1 &
```

---

### Bridge not starting / "EOF" error

**Symptom:** Log shows `MCP Client: Init error for 'swiggy_instamart': EOF`

**Check:**
```bash
python3 /root/.tizenclaw/bin/mcp_http_bridge.py https://mcp.swiggy.com/im <<< '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"test","version":"1.0"}}}'
```

**Likely causes:**
- No internet connectivity
- Token expired
- Swiggy endpoint changed

---

### Model not calling tools (just answering from memory)

**Symptom:** You ask "search for eggs on swiggy" and get a generic text response.

**Why:** `gemma4:e4b` uses MoE inference — sometimes it chooses to answer without tools if the prompt is ambiguous.

**Fix:** Be explicit:
```
use swiggy instamart tools to search for "eggs"
```
Or add a stronger instruction to the system prompt:
```bash
echo "You have access to Swiggy Instamart MCP tools (prefixed mcp_swiggy_instamart_). Always use these tools when the user asks about groceries, shopping, orders, or delivery." >> /root/.tizenclaw/config/system_prompt.txt
```
Then restart tizenclaw.

---

## Rebuild After Code Changes

```bash
cd /root/.local/src/tizenclaw/src/tizenclaw
cargo build --release

pkill -9 -f "/root/.tizenclaw/bin/tizenclaw$"
sleep 1
cp target/release/tizenclaw /root/.tizenclaw/bin/tizenclaw
nohup /root/.tizenclaw/bin/tizenclaw > /tmp/tizenclaw.log 2>&1 &

sleep 5
strings /tmp/tizenclaw.log | grep -E "MCP|swiggy|ready"
```

---

## Key File Locations

| File | Purpose |
|---|---|
| `/root/.tizenclaw/bin/mcp_http_bridge.py` | stdio↔HTTP bridge script |
| `/root/.tizenclaw/config/mcp_servers.json` | MCP server config |
| `/root/.tizenclaw/secrets/swiggy_food_token` | Swiggy auth JWT |
| `/root/.tizenclaw/config/llm_config.json` | Active model config |
| `/root/.tizenclaw/config/system_prompt.txt` | Agent system prompt |
| `/tmp/tizenclaw.log` | Live daemon log |
| `src/tizenclaw/src/llm/ollama.rs` | Ollama backend (tool calling fix) |
| `src/tizenclaw/src/core/agent_core.rs` | Agent core (MCP wiring) |
| `src/tizenclaw/src/channel/mcp_client.rs` | MCP stdio client |
