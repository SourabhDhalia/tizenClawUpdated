//! Ollama local LLM backend — uses serde_json + ureq.

#![allow(clippy::all)]

use super::backend::*;
use crate::infra::http_client;
use serde_json::{json, Value};

pub struct OllamaBackend {
    model: String,
    endpoint: String,
    default_max_tokens: Option<u32>,
    num_ctx: Option<u32>,
    think: bool,
}

impl Default for OllamaBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl OllamaBackend {
    pub fn new() -> Self {
        OllamaBackend {
            model: "llama3".into(),
            endpoint: "http://localhost:11434".into(),
            default_max_tokens: Some(4096),
            num_ctx: None,
            think: false,
        }
    }
}

#[async_trait::async_trait]
impl LlmBackend for OllamaBackend {
    fn initialize(&mut self, config: &Value) -> bool {
        if let Some(m) = config["model"].as_str() {
            self.model = m.into();
        }
        if let Some(e) = config["endpoint"].as_str() {
            self.endpoint = e.into();
        }
        if let Some(tokens) = config["max_tokens"].as_u64() {
            self.default_max_tokens = Some(tokens as u32);
        }
        if let Some(ctx) = config["num_ctx"].as_u64() {
            self.num_ctx = Some(ctx as u32);
        }
        if let Some(think) = config["think"].as_bool() {
            self.think = think;
        }
        true
    }

    async fn chat(
        &self,
        messages: &[LlmMessage],
        tools: &[LlmToolDecl],
        _on_chunk: Option<&(dyn Fn(&str) + Send + Sync)>,
        system_prompt: &str,
        max_tokens: Option<u32>,
    ) -> LlmResponse {
        let mut valid_tools = std::collections::HashSet::new();
        for t in tools {
            valid_tools.insert(t.name.as_str());
        }

        let mut msgs = vec![];
        if !system_prompt.is_empty() {
            msgs.push(json!({"role": "system", "content": system_prompt}));
        }
        for msg in messages {
            let text = msg.text.trim().to_string();
            let mut is_downgraded = false;
            if msg.role == "tool" && !valid_tools.contains(msg.tool_name.as_str()) {
                is_downgraded = true;
            }
            if !msg.tool_calls.is_empty()
                && msg
                    .tool_calls
                    .iter()
                    .any(|tc| !valid_tools.contains(tc.name.as_str()))
            {
                is_downgraded = true;
            }

            if is_downgraded {
                if msg.role == "tool" {
                    msgs.push(json!({"role": "user", "content": format!("[Historical Tool Result for '{}']: {}", msg.tool_name, msg.tool_result)}));
                } else if !msg.tool_calls.is_empty() {
                    let calls_text = msg
                        .tool_calls
                        .iter()
                        .map(|tc| format!("Called tool '{}' with args '{}'", tc.name, tc.args))
                        .collect::<Vec<_>>()
                        .join("\n");
                    let full_text = if text.is_empty() {
                        calls_text
                    } else {
                        format!("{}\n\n{}", text, calls_text)
                    };
                    msgs.push(json!({"role": "assistant", "content": full_text}));
                } else if !text.is_empty() {
                    msgs.push(json!({"role": msg.role, "content": text}));
                }
            } else if msg.role == "tool" {
                // Ollama tool result format — no tool_call_id required
                msgs.push(json!({"role": "tool", "content": msg.tool_result.to_string()}));
            } else if !msg.tool_calls.is_empty() {
                // Ollama assistant tool call format — arguments is a JSON object, not a string
                let tcs: Vec<Value> = msg
                    .tool_calls
                    .iter()
                    .map(|tc| {
                        json!({
                            "function": {"name": tc.name, "arguments": tc.args}
                        })
                    })
                    .collect();
                let mut m = json!({"role": "assistant", "tool_calls": tcs});
                if !text.is_empty() {
                    m["content"] = json!(text);
                }
                msgs.push(m);
            } else if !text.is_empty() {
                msgs.push(json!({"role": msg.role, "content": text}));
            }
        }

        let mut req = json!({
            "model": self.model,
            "messages": msgs,
            "stream": false,
            "think": self.think,
            "options": {
                "num_predict": max_tokens.or(self.default_max_tokens).unwrap_or(4096)
            }
        });

        if let Some(num_ctx) = self.num_ctx {
            req["options"]["num_ctx"] = json!(num_ctx);
        }

        if !tools.is_empty() {
            let tool_arr: Vec<Value> = tools
                .iter()
                .map(|t| {
                    json!({
                        "type": "function",
                        "function": {
                            "name": t.name,
                            "description": t.description,
                            "parameters": t.parameters
                        }
                    })
                })
                .collect();
            req["tools"] = Value::Array(tool_arr);
        }

        let url = format!("{}/api/chat", self.endpoint);
        let http_resp = http_client::http_post(&url, &[], &req.to_string(), 1, 120).await;

        let mut resp = LlmResponse::default();
        resp.http_status = http_resp.status_code;
        if !http_resp.success {
            resp.error_message = http_resp.error;
            return resp;
        }

        if let Ok(json) = serde_json::from_str::<Value>(&http_resp.body) {
            if let Some(msg) = json.get("message") {
                resp.text = msg["content"].as_str().unwrap_or("").into();
                // Parse tool calls — Ollama returns arguments as a JSON object (not string)
                if let Some(tcs) = msg["tool_calls"].as_array() {
                    for (i, tc) in tcs.iter().enumerate() {
                        let name = tc["function"]["name"].as_str().unwrap_or("").to_string();
                        let args = tc["function"]["arguments"].clone();
                        resp.tool_calls.push(LlmToolCall {
                            id: format!("call_{}", i),
                            name,
                            args,
                        });
                    }
                }
            }
            if let Some(u) = json.get("usage") {
                resp.prompt_tokens = u["prompt_tokens"].as_i64().unwrap_or(0) as i32;
                resp.completion_tokens = u["completion_tokens"].as_i64().unwrap_or(0) as i32;
                resp.total_tokens = u["total_tokens"].as_i64().unwrap_or(0) as i32;
            }
            resp.success = true;
        }
        resp
    }

    fn get_name(&self) -> &str {
        "ollama"
    }
}
