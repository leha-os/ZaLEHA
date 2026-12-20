//! Khách hàng MCP (HTTP JSON-RPC 2.0) và gọi OpenAI `/chat/completions` có `tools`.
use std::{collections::HashSet, time::Instant};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use crate::net_guard;
use super::{
    AiCallError, MAX_BODY_BYTES, MAX_TOKENS_CAP, error_contains_blocked, sanitize_untrusted_text,
};

pub const DEFAULT_MCP_TIMEOUT_S: u64 = 15_u64;
pub const MAX_MCP_TIMEOUT_S: u64 = 60_u64;
pub const MAX_MCP_TOOLS: usize = 64_usize;
pub const MAX_TOOL_RESULT_CHARS: usize = 6_000_usize;
pub const MAX_TOOL_ROUNDS: usize = 4_usize;
pub const MAX_TOOL_CALL_ROUNDS: usize = MAX_TOOL_ROUNDS - 1_usize;
pub const MAX_TOOL_CALLS_PER_ROUND: usize = 8_usize;
const MAX_MODEL_ID_CHARS: usize = 200_usize;
const MAX_MCP_INSTRUCTIONS_CHARS: usize = 300_usize;
const MAX_PROMPT_TOOLS_GUIDE_CHARS: usize = 4_000_usize;
const MAX_PROMPT_TOOL_DESC_CHARS: usize = 240_usize;
const MAX_PROMPT_TOOL_SCHEMA_CHARS: usize = 400_usize;
const TRUNC_SUFFIX: &str = "\n… (đã cắt gọn)";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ToolDef {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ListToolsResult {
    pub tools: Vec<ToolDef>,
    pub instructions: Option<String>,
}

pub fn truncate_tool_result(raw: &str, max_chars: usize) -> String {
    let cleaned = sanitize_untrusted_text(raw.trim());
    if cleaned.chars().count() <= max_chars {
        return cleaned;
    }
    if max_chars < 20_usize {
        return cleaned.chars().take(max_chars).collect();
    }
    let keep = max_chars.saturating_sub(TRUNC_SUFFIX.chars().count());
    let mut out: String = cleaned.chars().take(keep).collect();
    out.push_str(TRUNC_SUFFIX);
    out
}

fn sanitize_mcp_instructions(raw: Option<&str>) -> Option<String> {
    let s = raw?.trim();
    if s.is_empty() {
        return None;
    }
    let normalized = s.replace("\r\n", "\n").replace('\r', "\n");
    let cleaned: String = sanitize_untrusted_text(normalized.trim())
        .chars()
        .take(MAX_MCP_INSTRUCTIONS_CHARS)
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpError {
    pub code: &'static str,
    pub http_status: Option<u16>,
}

impl McpError {
    pub fn new(code: &'static str) -> Self {
        Self {
            code,
            http_status: None,
        }
    }

    pub fn with_status(code: &'static str, http_status: Option<u16>) -> Self {
        Self { code, http_status }
    }
}

#[derive(Debug, Clone)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments_raw: String,
    pub arguments: Value,
}

#[derive(Debug, Clone)]
pub struct ToolChatTurn {
    pub text: Option<String>,
    pub tool_calls: Vec<ToolCall>,
    pub raw_assistant_content: Value,
    pub model: String,
    pub latency_ms: u64,
    pub http_status: u16,
}

pub fn valid_tool_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128_usize
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'.')
}

async fn post_jsonrpc(
    url_raw: &str,
    auth: Option<&str>,
    allow_private: bool,
    ralo_port: u16,
    timeout_s: u64,
    method: &str,
    params: Value,
) -> Result<Value, McpError> {
    let url_trimmed = url_raw.trim();
    let clamped_timeout = timeout_s.clamp(1_u64, MAX_MCP_TIMEOUT_S);
    let url = net_guard::validate_mcp_url(url_trimmed, ralo_port, allow_private)
        .map_err(McpError::new)?;
    let client = net_guard::build_mcp_client(&url, ralo_port, allow_private, clamped_timeout)
        .map_err(McpError::new)?;

    let payload = json!({
        "jsonrpc": "2.0",
        "id": 1_u64,
        "method": method,
        "params": params,
    });
    let raw = serde_json::to_vec(&payload).unwrap();
    let mut req = client
        .post(url)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json")
        .body(raw);
    if let Some(token) = auth.map(str::trim).filter(|t| !t.is_empty()) {
        req = req.header("Authorization", format!("Bearer {token}"));
    }

    let (code, body) = match tokio::time::timeout(
        std::time::Duration::from_secs(clamped_timeout),
        async {
            let resp = match req.send().await {
                Ok(r) => r,
                Err(e) => {
                    let err_code = if e.is_timeout() {
                        "mcp_het_gio"
                    } else if error_contains_blocked(&e) {
                        "ai_dich_bi_chan"
                    } else {
                        "mcp_ket_noi_loi"
                    };
                    return Err(McpError::new(err_code));
                }
            };

            let status = resp.status();
            let code = status.as_u16();
            if status.is_redirection() {
                return Err(McpError::new("ai_chuyen_huong_bi_chan"));
            }
            if code == 401_u16 || code == 403_u16 {
                return Err(McpError::with_status("mcp_xac_thuc_that_bai", Some(code)));
            }
            if !status.is_success() {
                return Err(McpError::with_status("mcp_loi_http", Some(code)));
            }

            let body = net_guard::read_response_capped(resp, MAX_BODY_BYTES)
                .await
                .map_err(|err_code| {
                    let mapped = match err_code {
                        "ai_het_gio" => "mcp_het_gio",
                        "ai_than_qua_lon" => "mcp_than_qua_lon",
                        _ => "mcp_doc_than_loi",
                    };
                    McpError::with_status(mapped, Some(code))
                })?;

            Ok::<(u16, Vec<u8>), McpError>((code, body))
        },
    )
    .await
    {
        Ok(Ok(pair)) => pair,
        Ok(Err(err)) => return Err(err),
        Err(_elapsed) => return Err(McpError::new("mcp_het_gio")),
    };

    let parsed: Value = serde_json::from_slice(&body)
        .map_err(|_| McpError::with_status("mcp_phan_hoi_khong_hop_le", Some(code)))?;
    if parsed.get("error").is_some_and(|e| !e.is_null()) {
        return Err(McpError::with_status("mcp_loi_rpc", Some(code)));
    }

    Ok(parsed.get("result").cloned().unwrap_or(parsed))
}

pub async fn list_tools_with_meta(
    url: &str,
    auth: Option<&str>,
    allow_private: bool,
    ralo_port: u16,
    timeout_s: u64,
) -> Result<ListToolsResult, McpError> {
    let result = post_jsonrpc(
        url,
        auth,
        allow_private,
        ralo_port,
        timeout_s,
        "tools/list",
        json!({}),
    )
    .await?;

    let Some(arr) = result.get("tools").and_then(Value::as_array) else {
        return Err(McpError::new("mcp_phan_hoi_khong_hop_le"));
    };

    let instructions = sanitize_mcp_instructions(result.get("instructions").and_then(Value::as_str));

    let mut seen: HashSet<String> = HashSet::new();
    let mut tools: Vec<ToolDef> = Vec::new();
    for item in arr {
        if tools.len() >= MAX_MCP_TOOLS {
            break;
        }
        let Some(raw_name) = item.get("name").and_then(Value::as_str) else {
            continue;
        };
        let name = raw_name.trim();
        if !valid_tool_name(name) || !seen.insert(name.to_owned()) {
            continue;
        }
        let raw_desc = item
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let description: String = sanitize_untrusted_text(raw_desc)
            .chars()
            .take(500_usize)
            .collect();
        let input_schema = item
            .get("inputSchema")
            .or_else(|| item.get("input_schema"))
            .filter(|v| v.is_object())
            .cloned()
            .unwrap_or_else(|| json!({ "type": "object", "properties": {} }));
        tools.push(ToolDef {
            name: name.to_owned(),
            description,
            input_schema,
        });
    }

    Ok(ListToolsResult {
        tools,
        instructions,
    })
}

pub async fn list_tools(
    url: &str,
    auth: Option<&str>,
    allow_private: bool,
    ralo_port: u16,
    timeout_s: u64,
) -> Result<Vec<ToolDef>, McpError> {
    list_tools_with_meta(url, auth, allow_private, ralo_port, timeout_s)
        .await
        .map(|r| r.tools)
}

pub async fn try_initialize_instructions(
    url: &str,
    auth: Option<&str>,
    allow_private: bool,
    ralo_port: u16,
    timeout_s: u64,
) -> Option<String> {
    let init_timeout = timeout_s.min(5_u64).max(1_u64);
    let result = post_jsonrpc(
        url,
        auth,
        allow_private,
        ralo_port,
        init_timeout,
        "initialize",
        json!({
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": {
                "name": "ralo",
                "version": "1.0",
            }
        }),
    )
    .await
    .ok()?;
    sanitize_mcp_instructions(result.get("instructions").and_then(Value::as_str))
}

pub async fn call_tool(
    url: &str,
    auth: Option<&str>,
    allow_private: bool,
    name: &str,
    args_json: Value,
    ralo_port: u16,
    timeout_s: u64,
) -> Result<String, McpError> {
    let trimmed_name = name.trim();
    if !valid_tool_name(trimmed_name) {
        return Err(McpError::new("mcp_ten_cong_cu_khong_hop_le"));
    }
    let arguments = if args_json.is_object() {
        args_json
    } else {
        json!({})
    };

    let result = post_jsonrpc(
        url,
        auth,
        allow_private,
        ralo_port,
        timeout_s,
        "tools/call",
        json!({
            "name": trimmed_name,
            "arguments": arguments,
        }),
    )
    .await?;

    if result.get("isError").and_then(Value::as_bool) == Some(true) {
        return Err(McpError::new("mcp_loi_cong_cu"));
    }

    let mut out = String::new();
    if let Some(content) = result.get("content").and_then(Value::as_array) {
        for item in content {
            let is_text = match item.get("type").and_then(Value::as_str) {
                None => true,
                Some(t) => t == "text",
            };
            if is_text && let Some(txt) = item.get("text").and_then(Value::as_str) {
                if !out.is_empty() {
                    out.push('\n');
                }
                out.push_str(txt);
            }
        }
    }
    if out.is_empty()
        && let Some(txt) = result.get("text").and_then(Value::as_str)
    {
        out.push_str(txt);
    }

    Ok(truncate_tool_result(&out, MAX_TOOL_RESULT_CHARS))
}

pub fn tools_to_openai_json(tools: &[ToolDef]) -> Vec<Value> {
    tools
        .iter()
        .map(|t| {
            json!({
                "type": "function",
                "function": {
                    "name": t.name,
                    "description": t.description,
                    "parameters": t.input_schema,
                }
            })
        })
        .collect()
}

fn extract_message_text(content: &Value) -> Option<String> {
    if let Some(s) = content.as_str() {
        let trimmed = s.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_owned());
        }
        return None;
    }
    if let Some(parts) = content.as_array() {
        let mut out = String::new();
        for p in parts {
            if let Some(t) = p.get("text").and_then(Value::as_str) {
                out.push_str(t);
            }
        }
        let trimmed = out.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_owned());
        }
    }
    None
}

/// Mô hình dừng vì hết `max_tokens` (finish_reason=length) ⇒ lỗi `phan_hoi_bi_cat`, không bao giờ gửi câu cụt
/// (19/12 thật: tự trả lời dừng giữa chữ «**Thi»). Người dùng tăng «Giới hạn token» của nguồn AI, như LLM trên HA.
pub async fn chat_with_tools(
    base_url: &str,
    api_key: Option<&str>,
    model: &str,
    messages: &[Value],
    tools: &[Value],
    max_tokens: u32,
    ralo_port: u16,
    timeout_s: u64,
) -> Result<ToolChatTurn, AiCallError> {
    let base_trimmed = base_url.trim().trim_end_matches('/');
    let url = net_guard::validate_ai_url(base_trimmed, ralo_port).map_err(AiCallError::connect)?;
    let client = net_guard::build_ai_client(&url, ralo_port, timeout_s)
        .map_err(AiCallError::connect)?;
    let endpoint = format!("{base_trimmed}/chat/completions");

    let mut payload = json!({
        "model": model,
        "messages": messages,
        "temperature": 0.2_f64,
        "stream": false
    });
    if max_tokens > 0 {
        payload["max_tokens"] = json!(max_tokens.min(MAX_TOKENS_CAP));
    }
    if !tools.is_empty()
        && let Some(obj) = payload.as_object_mut()
    {
        obj.insert("tools".to_owned(), Value::Array(tools.to_vec()));
        obj.insert("tool_choice".to_owned(), json!("auto"));
    }

    let raw = serde_json::to_vec(&payload).unwrap();
    let started = Instant::now();
    let mut req = client
        .post(&endpoint)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json")
        .body(raw);
    if let Some(key) = api_key.map(str::trim).filter(|k| !k.is_empty()) {
        req = req.header("Authorization", format!("Bearer {key}"));
    }

    let resp = match req.send().await {
        Ok(r) => r,
        Err(e) => {
            if e.is_timeout() {
                return Err(AiCallError::at(
                    "chat",
                    "ai_het_gio",
                    false,
                    None,
                    Some(started.elapsed().as_millis() as u64),
                ));
            }
            let code = if error_contains_blocked(&e) {
                "ai_dich_bi_chan"
            } else {
                "ai_ket_noi_loi"
            };
            return Err(AiCallError::connect(code));
        }
    };

    let status = resp.status();
    let code = status.as_u16();
    let latency_ms = started.elapsed().as_millis() as u64;
    if status.is_redirection() {
        return Err(AiCallError::connect("ai_chuyen_huong_bi_chan"));
    }
    if code == 401_u16 || code == 403_u16 {
        return Err(AiCallError::auth("xac_thuc_that_bai"));
    }
    if !status.is_success() {
        return Err(AiCallError::at(
            "chat",
            "nguon_ai_loi",
            true,
            Some(code),
            Some(latency_ms),
        ));
    }

    let body = net_guard::read_response_capped(resp, MAX_BODY_BYTES)
        .await
        .map_err(|err_code| {
            AiCallError::at("chat", err_code, true, Some(code), Some(latency_ms))
        })?;
    let parsed: Value = serde_json::from_slice(&body).map_err(|_| {
        AiCallError::at(
            "chat",
            "phan_hoi_khong_hop_le",
            true,
            Some(code),
            Some(latency_ms),
        )
    })?;

    let Some(msg) = parsed
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|c| c.get("message"))
    else {
        return Err(AiCallError::at(
            "chat",
            "phan_hoi_khong_hop_le",
            true,
            Some(code),
            Some(latency_ms),
        ));
    };

    if parsed
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|c| c.get("finish_reason"))
        .and_then(Value::as_str)
        == Some("length")
    {
        return Err(AiCallError::at("chat", "phan_hoi_bi_cat", true, Some(code), Some(latency_ms)));
    }
    let raw_assistant_content = msg.get("content").cloned().unwrap_or(Value::Null);
    let text = extract_message_text(&raw_assistant_content);

    let mut tool_calls: Vec<ToolCall> = Vec::new();
    if let Some(arr) = msg.get("tool_calls").and_then(Value::as_array) {
        for (idx, item) in arr.iter().take(MAX_TOOL_CALLS_PER_ROUND).enumerate() {
            let Some(func) = item.get("function") else {
                continue;
            };
            let Some(raw_name) = func.get("name").and_then(Value::as_str) else {
                continue;
            };
            let tool_name = raw_name.trim();
            if !valid_tool_name(tool_name) {
                continue;
            }
            let id = item
                .get("id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| format!("call_{idx}"));
            let (arguments_raw, arguments) = match func.get("arguments") {
                Some(Value::String(s)) => {
                    let val = serde_json::from_str::<Value>(s).unwrap_or_else(|_| json!({}));
                    (s.clone(), val)
                }
                Some(val @ Value::Object(_)) => (val.to_string(), val.clone()),
                _ => ("{}".to_owned(), json!({})),
            };
            tool_calls.push(ToolCall {
                id,
                name: tool_name.to_owned(),
                arguments_raw,
                arguments,
            });
        }
    }

    if tool_calls.is_empty() && text.is_none() {
        return Err(AiCallError::at(
            "chat",
            "phan_hoi_rong",
            true,
            Some(code),
            Some(latency_ms),
        ));
    }

    let reply_model = parsed
        .get("model")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.chars().count() <= MAX_MODEL_ID_CHARS)
        .unwrap_or(model)
        .to_owned();

    Ok(ToolChatTurn {
        text,
        tool_calls,
        raw_assistant_content,
        model: reply_model,
        latency_ms: started.elapsed().as_millis() as u64,
        http_status: code,
    })
}

fn neutralize_tool_call_tags(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut pos: usize = 0_usize;
    while let Some(rel_lt) = lower[pos..].find('<') {
        let lt_idx = pos + rel_lt;
        let rest = &lower[lt_idx..];
        if rest.starts_with("<tool_call") || rest.starts_with("</tool_call") {
            out.push_str(&text[pos..lt_idx]);
            out.push_str("&lt;");
            pos = lt_idx + 1_usize;
        } else {
            out.push_str(&text[pos..=lt_idx]);
            pos = lt_idx + 1_usize;
        }
    }
    out.push_str(&text[pos..]);
    out
}

pub fn build_prompt_tools_guide(tools: &[ToolDef]) -> String {
    if tools.is_empty() {
        return String::new();
    }
    let header = concat!(
        "Danh sách công cụ bạn có thể gọi:\n",
        "Khi cần gọi công cụ, CHỈ trả về duy nhất một đối tượng JSON (không kèm giải thích thêm):\n",
        "{\"tool_call\":{\"name\":\"<ten_cong_cu>\",\"arguments\":{...}}}\n",
        "Sau khi nhận kết quả công cụ hoặc nếu không cần gọi công cụ, hãy trả lời tự nhiên bằng tiếng Việt (KHÔNG bọc trong JSON).\n\n",
        "Công cụ khả dụng:"
    );
    let mut out = String::from(header);
    let mut used_chars: usize = out.chars().count();
    if used_chars > MAX_PROMPT_TOOLS_GUIDE_CHARS {
        return out.chars().take(MAX_PROMPT_TOOLS_GUIDE_CHARS).collect();
    }

    for tool in tools {
        let raw_name = tool.name.trim();
        if !valid_tool_name(raw_name) {
            continue;
        }
        let name = sanitize_untrusted_text(raw_name);
        let desc_clean =
            neutralize_tool_call_tags(&sanitize_untrusted_text(tool.description.trim()));
        let desc: String = desc_clean
            .chars()
            .take(MAX_PROMPT_TOOL_DESC_CHARS)
            .collect();
        let schema_raw =
            serde_json::to_string(&tool.input_schema).unwrap_or_else(|_| "{}".to_owned());
        let schema_neutral = neutralize_tool_call_tags(&sanitize_untrusted_text(&schema_raw));
        let schema_clean: String = if schema_neutral.chars().count() > MAX_PROMPT_TOOL_SCHEMA_CHARS
        {
            let mut s: String = schema_neutral
                .chars()
                .take(MAX_PROMPT_TOOL_SCHEMA_CHARS.saturating_sub(1_usize))
                .collect();
            s.push('…');
            s
        } else {
            schema_neutral
        };
        let entry = format!("\n- {name}: {desc}\n  Tham số JSON Schema: {schema_clean}");
        let entry_chars = entry.chars().count();
        if used_chars + entry_chars > MAX_PROMPT_TOOLS_GUIDE_CHARS {
            break;
        }
        out.push_str(&entry);
        used_chars += entry_chars;
    }

    out
}

fn extract_xml_tool_call_blocks(text: &str) -> Vec<&str> {
    const OPEN: &str = "<tool_call>";
    const CLOSE: &str = "</tool_call>";
    let lower = text.to_ascii_lowercase();
    let mut blocks: Vec<&str> = Vec::new();
    let mut pos: usize = 0_usize;
    while let Some(rel_start) = lower[pos..].find(OPEN) {
        let content_start = pos + rel_start + OPEN.len();
        let Some(rel_end) = lower[content_start..].find(CLOSE) else {
            break;
        };
        let content_end = content_start + rel_end;
        let inner = text[content_start..content_end].trim();
        if !inner.is_empty() {
            blocks.push(inner);
        }
        pos = content_end + CLOSE.len();
    }
    blocks
}

fn extract_fenced_code_blocks(text: &str) -> Vec<&str> {
    let mut blocks: Vec<&str> = Vec::new();
    let mut pos: usize = 0_usize;
    while let Some(rel_open) = text[pos..].find("```") {
        let after_ticks = pos + rel_open + 3_usize;
        let Some(rel_nl) = text[after_ticks..].find('\n') else {
            break;
        };
        let info = text[after_ticks..after_ticks + rel_nl].trim();
        let content_start = after_ticks + rel_nl + 1_usize;
        let Some(rel_close) = text[content_start..].find("```") else {
            break;
        };
        let content_end = content_start + rel_close;
        if info.is_empty() || info.eq_ignore_ascii_case("json") {
            let inner = text[content_start..content_end].trim();
            if !inner.is_empty() {
                blocks.push(inner);
            }
        }
        pos = content_end + 3_usize;
    }
    blocks
}

fn parse_json_candidate(candidate: &str) -> Option<Value> {
    let trimmed = candidate.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(val) = serde_json::from_str::<Value>(trimmed)
        && val.is_object()
    {
        return Some(val);
    }
    let start = trimmed.find('{')?;
    let end = trimmed.rfind('}')?;
    if end <= start {
        return None;
    }
    let slice = &trimmed[start..=end];
    serde_json::from_str::<Value>(slice)
        .ok()
        .filter(Value::is_object)
}

fn parse_tool_arguments(raw_val: Option<&Value>) -> Option<(String, Value)> {
    match raw_val {
        Some(val @ Value::Object(_)) => Some((val.to_string(), val.clone())),
        Some(Value::String(s)) => {
            if s.trim().is_empty() {
                Some(("{}".to_owned(), json!({})))
            } else {
                match serde_json::from_str::<Value>(s) {
                    Ok(v @ Value::Object(_)) => Some((s.clone(), v)),
                    _ => None,
                }
            }
        }
        None | Some(Value::Null) => Some(("{}".to_owned(), json!({}))),
        _ => None,
    }
}

fn parse_tool_call_item(
    item: &Value,
    allowed_names: &HashSet<String>,
    allow_function_wrapper: bool,
    require_args_key: bool,
    idx: usize,
) -> Option<ToolCall> {
    let target_obj = if allow_function_wrapper
        && let Some(func) = item.get("function").and_then(Value::as_object)
    {
        func
    } else {
        item.as_object()?
    };
    if require_args_key
        && !target_obj.contains_key("arguments")
        && !target_obj.contains_key("parameters")
    {
        return None;
    }
    let raw_name = target_obj.get("name").and_then(Value::as_str)?;
    let name = raw_name.trim();
    if !valid_tool_name(name) || !allowed_names.contains(name) {
        return None;
    }
    let (arguments_raw, arguments) =
        parse_tool_arguments(target_obj.get("arguments").or_else(|| target_obj.get("parameters")))?;
    Some(ToolCall {
        id: format!("prompt_call_{idx}"),
        name: name.to_owned(),
        arguments_raw,
        arguments,
    })
}

fn extract_calls_from_value(
    val: &Value,
    allowed_names: &HashSet<String>,
    out: &mut Vec<ToolCall>,
) {
    let Some(obj) = val.as_object() else {
        return;
    };
    if let Some(single) = obj.get("tool_call") {
        if out.len() < MAX_TOOL_CALLS_PER_ROUND
            && let Some(call) =
                parse_tool_call_item(single, allowed_names, true, false, out.len())
        {
            out.push(call);
        }
        return;
    }
    if let Some(arr) = obj.get("tool_calls").and_then(Value::as_array) {
        for item in arr {
            if out.len() >= MAX_TOOL_CALLS_PER_ROUND {
                break;
            }
            if let Some(call) =
                parse_tool_call_item(item, allowed_names, true, false, out.len())
            {
                out.push(call);
            }
        }
        return;
    }
    if out.len() < MAX_TOOL_CALLS_PER_ROUND
        && let Some(call) = parse_tool_call_item(val, allowed_names, false, true, out.len())
    {
        out.push(call);
    }
}

pub fn parse_prompt_tool_calls(text: &str, allowed_names: &HashSet<String>) -> Vec<ToolCall> {
    let trimmed = text.trim();
    if trimmed.is_empty() || allowed_names.is_empty() {
        return Vec::new();
    }

    let xml_blocks = extract_xml_tool_call_blocks(trimmed);
    if !xml_blocks.is_empty() {
        let mut out: Vec<ToolCall> = Vec::new();
        for block in xml_blocks {
            if out.len() >= MAX_TOOL_CALLS_PER_ROUND {
                break;
            }
            if let Some(val) = parse_json_candidate(block) {
                extract_calls_from_value(&val, allowed_names, &mut out);
            }
        }
        if !out.is_empty() {
            return out;
        }
    }

    let fenced_blocks = extract_fenced_code_blocks(trimmed);
    if !fenced_blocks.is_empty() {
        let mut out: Vec<ToolCall> = Vec::new();
        for block in fenced_blocks {
            if out.len() >= MAX_TOOL_CALLS_PER_ROUND {
                break;
            }
            if let Some(val) = parse_json_candidate(block) {
                extract_calls_from_value(&val, allowed_names, &mut out);
            }
        }
        if !out.is_empty() {
            return out;
        }
    }

    let mut out: Vec<ToolCall> = Vec::new();
    if let Some(val) = parse_json_candidate(trimmed) {
        extract_calls_from_value(&val, allowed_names, &mut out);
    }
    out
}

#[cfg(test)]
mod prompt_tool_fallback_tests {
    use super::*;

    fn allowed(names: &[&str]) -> HashSet<String> {
        names.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn build_guide_empty_returns_empty() {
        assert_eq!(build_prompt_tools_guide(&[]), "");
    }

    #[test]
    fn build_guide_includes_fields_and_instruction() {
        let tools = vec![ToolDef {
            name: "tra_cuu_gia".to_owned(),
            description: "Tìm giá sản phẩm theo mã".to_owned(),
            input_schema: json!({
                "type": "object",
                "properties": { "ma": { "type": "string" } },
                "required": ["ma"]
            }),
        }];
        let guide = build_prompt_tools_guide(&tools);
        assert!(guide.contains("tra_cuu_gia"));
        assert!(guide.contains("Tìm giá sản phẩm theo mã"));
        assert!(guide.contains("\"ma\""));
        assert!(guide.contains("{\"tool_call\":{\"name\":\"<ten_cong_cu>\",\"arguments\":{...}}}"));
        assert!(guide.chars().count() <= MAX_PROMPT_TOOLS_GUIDE_CHARS);
    }

    #[test]
    fn build_guide_caps_total_length_at_4000_chars() {
        let long_desc = "Mô tả rất dài ".repeat(40_usize);
        let long_schema = json!({
            "type": "object",
            "properties": {
                "a": { "type": "string", "description": "x".repeat(500_usize) }
            }
        });
        let tools: Vec<ToolDef> = (0_usize..20_usize)
            .map(|i| ToolDef {
                name: format!("tool_{i}"),
                description: long_desc.clone(),
                input_schema: long_schema.clone(),
            })
            .collect();
        let guide = build_prompt_tools_guide(&tools);
        assert!(!guide.is_empty());
        assert!(guide.chars().count() <= 4_000_usize);
    }

    #[test]
    fn parse_raw_tool_call_and_parameters_alias() {
        let allow = allowed(&["tra_cuu_don"]);
        let raw = r#"{"tool_call":{"name":"tra_cuu_don","arguments":{"ma":"DH123"}}}"#;
        let calls = parse_prompt_tool_calls(raw, &allow);
        assert_eq!(calls.len(), 1_usize);
        assert_eq!(calls[0].id, "prompt_call_0");
        assert_eq!(calls[0].name, "tra_cuu_don");
        assert_eq!(calls[0].arguments, json!({ "ma": "DH123" }));
        assert_eq!(calls[0].arguments_raw, r#"{"ma":"DH123"}"#);

        let raw_params = r#"{"tool_call":{"name":"tra_cuu_don","parameters":{"ma":"DH456"}}}"#;
        let calls_p = parse_prompt_tool_calls(raw_params, &allow);
        assert_eq!(calls_p.len(), 1_usize);
        assert_eq!(calls_p[0].arguments, json!({ "ma": "DH456" }));
    }

    #[test]
    fn parse_fenced_json_block() {
        let allow = allowed(&["kiem_tra_kho"]);
        let text = "Mình sẽ kiểm tra:\n```json\n{\"tool_call\":{\"name\":\"kiem_tra_kho\",\"arguments\":{\"sku\":\"A1\"}}}\n```";
        let calls = parse_prompt_tool_calls(text, &allow);
        assert_eq!(calls.len(), 1_usize);
        assert_eq!(calls[0].name, "kiem_tra_kho");
        assert_eq!(calls[0].arguments, json!({ "sku": "A1" }));
    }

    #[test]
    fn parse_xml_tool_call_case_insensitive_with_unicode() {
        let allow = allowed(&["tim_kb"]);
        let text = "İ để tôi gọi công cụ <TOOL_CALL>\n{\"tool_call\":{\"name\":\"tim_kb\",\"arguments\":{\"q\":\"bảo hành\"}}}\n</TOOL_CALL>";
        let calls = parse_prompt_tool_calls(text, &allow);
        assert_eq!(calls.len(), 1_usize);
        assert_eq!(calls[0].name, "tim_kb");
        assert_eq!(calls[0].arguments, json!({ "q": "bảo hành" }));
    }

    #[test]
    fn parse_tool_calls_array_with_string_and_object_args() {
        let allow = allowed(&["doc_a", "doc_b", "doc_c"]);
        let text = r#"{
            "tool_calls": [
                { "name": "doc_a", "arguments": "{\"id\":1}" },
                { "name": "doc_b", "arguments": { "id": 2 } },
                { "function": { "name": "doc_c", "arguments": "{\"id\":3}" } }
            ]
        }"#;
        let calls = parse_prompt_tool_calls(text, &allow);
        assert_eq!(calls.len(), 3_usize);
        assert_eq!(calls[0].id, "prompt_call_0");
        assert_eq!(calls[0].name, "doc_a");
        assert_eq!(calls[0].arguments, json!({ "id": 1 }));
        assert_eq!(calls[0].arguments_raw, r#"{"id":1}"#);
        assert_eq!(calls[1].id, "prompt_call_1");
        assert_eq!(calls[1].name, "doc_b");
        assert_eq!(calls[1].arguments, json!({ "id": 2 }));
        assert_eq!(calls[2].id, "prompt_call_2");
        assert_eq!(calls[2].name, "doc_c");
        assert_eq!(calls[2].arguments, json!({ "id": 3 }));
    }

    #[test]
    fn parse_flat_tool_call_requires_args_key_and_allowed_name() {
        let allow = allowed(&["tra_cuu_gia"]);
        let flat = r#"{"name":"tra_cuu_gia","arguments":{"sp":"áo"}}"#;
        let calls = parse_prompt_tool_calls(flat, &allow);
        assert_eq!(calls.len(), 1_usize);
        assert_eq!(calls[0].name, "tra_cuu_gia");
        assert_eq!(calls[0].arguments, json!({ "sp": "áo" }));

        let no_args = r#"{"name":"tra_cuu_gia","description":"không phải gọi công cụ"}"#;
        assert!(parse_prompt_tool_calls(no_args, &allow).is_empty());
    }

    #[test]
    fn parse_unknown_tool_and_plain_vietnamese_return_empty() {
        let allow = allowed(&["tra_cuu_gia"]);
        let unknown = r#"{"tool_call":{"name":"xoa_du_lieu","arguments":{}}}"#;
        assert!(parse_prompt_tool_calls(unknown, &allow).is_empty());

        let plain = "Dạ sản phẩm này hiện còn hàng và giá là 250.000đ ạ.";
        assert!(parse_prompt_tool_calls(plain, &allow).is_empty());
    }

    #[test]
    fn parse_rejects_malformed_and_array_arguments() {
        let allow = allowed(&["tra_cuu_gia"]);
        let malformed = r#"{"tool_call":{"name":"tra_cuu_gia","arguments":"{\"ma\":"}}"#;
        assert!(parse_prompt_tool_calls(malformed, &allow).is_empty());

        let array_str = r#"{"tool_call":{"name":"tra_cuu_gia","arguments":"[1,2]"}}"#;
        assert!(parse_prompt_tool_calls(array_str, &allow).is_empty());

        let array_val = r#"{"tool_call":{"name":"tra_cuu_gia","arguments":[1,2]}}"#;
        assert!(parse_prompt_tool_calls(array_val, &allow).is_empty());

        let bool_val = r#"{"tool_call":{"name":"tra_cuu_gia","arguments":true}}"#;
        assert!(parse_prompt_tool_calls(bool_val, &allow).is_empty());

        let empty_str = r#"{"tool_call":{"name":"tra_cuu_gia","arguments":"   "}}"#;
        let calls = parse_prompt_tool_calls(empty_str, &allow);
        assert_eq!(calls.len(), 1_usize);
        assert_eq!(calls[0].arguments, json!({}));
        assert_eq!(calls[0].arguments_raw, "{}");
    }

    #[test]
    fn build_guide_skips_invalid_names_neutralizes_tags_and_marks_truncated_schema() {
        let long_schema = json!({
            "type": "object",
            "properties": {
                "a": { "type": "string", "description": "x".repeat(500_usize) }
            }
        });
        let tools = vec![
            ToolDef {
                name: "bad name!".to_owned(),
                description: "should be skipped".to_owned(),
                input_schema: json!({ "type": "object" }),
            },
            ToolDef {
                name: "ok_tool".to_owned(),
                description: "İ <TOOL_CALL>hi</tool_call>".to_owned(),
                input_schema: long_schema,
            },
        ];
        let guide = build_prompt_tools_guide(&tools);
        assert!(!guide.contains("bad name!"));
        assert!(guide.contains("ok_tool"));
        assert!(!guide.to_ascii_lowercase().contains("<tool_call"));
        assert!(!guide.to_ascii_lowercase().contains("</tool_call"));
        assert!(guide.contains('…'));
    }
}
