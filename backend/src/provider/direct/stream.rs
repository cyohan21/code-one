use code_one_protocol::response_usage::ResponseUsage;
use serde_json::Value;
use std::{
    io::{BufRead, BufReader, Read},
    sync::atomic::{AtomicBool, Ordering},
};

/// Read bounded NDJSON (Ollama) or SSE events. A closed socket without a terminal provider event is an error.
pub(super) fn read(
    id: &str,
    body: impl Read,
    stop: &AtomicBool,
    mut emit: impl FnMut(String) -> bool,
) -> Result<ResponseUsage, String> {
    let mut usage = ResponseUsage::default();
    let mut reader = BufReader::new(body);
    let mut line = String::new();
    let mut event = String::new();
    let mut had_text = false;
    // Gemini can send a final usage-only event after the candidate's finish reason.
    let mut google_finished = false;
    loop {
        if stop.load(Ordering::Acquire) {
            return Ok(usage);
        }
        line.clear();
        let size = (&mut reader)
            .take(2 * 1024 * 1024)
            .read_line(&mut line)
            .map_err(|_| "Could not read the provider stream.")?;
        if size == 0 {
            if google_finished {
                return complete(had_text).map(|()| usage);
            }
            return Err("Provider disconnected before completing the response.".into());
        }
        if !line.ends_with('\n') {
            return Err("Incomplete or oversized provider frame.".into());
        }
        let row = line.trim_end_matches(['\r', '\n']);
        let payload = if id == "ollama" {
            row
        } else {
            if !row.is_empty() {
                if let Some(data) = row.strip_prefix("data:") {
                    if !event.is_empty() {
                        event.push('\n');
                    }
                    event.push_str(data.strip_prefix(' ').unwrap_or(data));
                    if event.len() > 2 * 1024 * 1024 {
                        return Err("Oversized provider event.".into());
                    }
                }
                continue;
            }
            if event.is_empty() {
                continue;
            }
            event.as_str()
        };
        if payload == "[DONE]" {
            return complete(had_text).map(|()| usage);
        }
        let data: Value =
            serde_json::from_str(payload).map_err(|_| "Invalid provider stream frame.")?;
        if data.get("error").is_some() || data["type"] == "error" {
            return Err("The provider reported an error during generation.".into());
        }
        super::super::receipt::observe(id, &data, &mut usage);
        let mut fragments = Vec::new();
        let finished = match id {
            "ollama" => {
                if let Some(text) = data["message"]["content"].as_str() {
                    fragments.push(text);
                }
                if data["message"]
                    .get("tool_calls")
                    .is_some_and(|v| v.as_array().is_some_and(|a| !a.is_empty()))
                {
                    return Err("The provider requested an unsupported tool.".into());
                }
                data["done"] == true
            }
            "anthropic" => {
                if data["type"] == "content_block_start"
                    && data["content_block"]["type"] == "tool_use"
                {
                    return Err("The provider requested an unsupported tool.".into());
                }
                if data["delta"]["type"] == "text_delta"
                    && let Some(text) = data["delta"]["text"].as_str()
                {
                    fragments.push(text);
                }
                data["type"] == "message_stop"
            }
            "openai-api" => match data["type"].as_str() {
                Some("response.output_text.delta" | "response.refusal.delta") => {
                    if let Some(t) = data["delta"].as_str() {
                        fragments.push(t);
                    }
                    false
                }
                Some("response.failed" | "response.incomplete") => {
                    return Err("OpenAI could not complete this response.".into());
                }
                Some("response.output_item.added") if data["item"]["type"] == "function_call" => {
                    return Err("OpenAI requested an unsupported tool.".into());
                }
                Some("response.completed") => true,
                _ => false,
            },
            "google" => {
                let candidate = &data["candidates"][0];
                for part in candidate["content"]["parts"]
                    .as_array()
                    .into_iter()
                    .flatten()
                {
                    if part.get("functionCall").is_some() {
                        return Err("The provider requested an unsupported tool.".into());
                    }
                    if part["thought"] != true
                        && let Some(text) = part["text"].as_str()
                    {
                        fragments.push(text);
                    }
                }
                if let Some(reason) = candidate["finishReason"].as_str()
                    && !matches!(reason, "STOP" | "MAX_TOKENS")
                {
                    return Err("The provider stopped before completing the response.".into());
                }
                google_finished |= candidate["finishReason"].is_string();
                false
            }
            _ => {
                let choice = &data["choices"][0];
                if choice["delta"].get("tool_calls").is_some() {
                    return Err("The provider requested an unsupported tool.".into());
                }
                if let Some(text) = choice["delta"]["content"].as_str() {
                    fragments.push(text);
                }
                false
            }
        };
        for text in fragments.into_iter().filter(|s| !s.is_empty()) {
            had_text = true;
            if !emit(text.to_owned()) {
                return Ok(usage);
            }
        }
        if finished {
            return complete(had_text).map(|()| usage);
        }
        event.clear();
    }
}
fn complete(text: bool) -> Result<(), String> {
    if text {
        Ok(())
    } else {
        Err("The provider completed without text.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn read_sse(id: &str, events: &[Value], done: bool) -> ResponseUsage {
        let mut input = String::new();
        for event in events {
            input.push_str(&format!("data: {event}\n\n"));
        }
        if done {
            input.push_str("data: [DONE]\n\n");
        }
        read(id, input.as_bytes(), &AtomicBool::new(false), |_| true).unwrap()
    }

    #[test]
    fn receipts_use_terminal_counts_and_keep_missing_fields_unknown() {
        let xai = read_sse(
            "xai",
            &[
                json!({"model":"grok-4","choices":[{"delta":{"content":"x"}}],"usage":{"cost_in_usd_ticks":9}}),
                json!({"choices":[],"usage":{"prompt_tokens":8,"completion_tokens":2,"total_tokens":10,"cost_in_usd_ticks":11,"prompt_tokens_details":{"cached_tokens":3}}}),
            ],
            true,
        );
        assert_eq!(
            (xai.cached_input, xai.total, xai.usd_ticks),
            (Some(3), Some(10), Some(11))
        );
        let openai = read_sse(
            "openai-api",
            &[
                json!({"type":"response.output_text.delta","delta":"x"}),
                json!({"type":"response.completed","response":{"model":"gpt-4.1","usage":{"input_tokens":8,"output_tokens":2,"total_tokens":10}}}),
            ],
            false,
        );
        assert_eq!(
            (
                openai.input,
                openai.output,
                openai.cached_input,
                openai.usd_ticks
            ),
            (Some(8), Some(2), None, None)
        );
        let google = read_sse(
            "google",
            &[
                json!({"candidates":[{"content":{"parts":[{"text":"x"}]},"finishReason":"STOP"}]}),
                json!({"modelVersion":"gemini-2.5-flash","usageMetadata":{"promptTokenCount":8,"thoughtsTokenCount":1,"candidatesTokenCount":1,"totalTokenCount":10}}),
            ],
            false,
        );
        assert_eq!(
            (google.input, google.output, google.total, google.usd_ticks),
            (Some(8), Some(2), Some(10), None)
        );
        let claude = read_sse(
            "anthropic",
            &[
                json!({"type":"message_start","message":{"model":"claude-sonnet","usage":{"input_tokens":2,"cache_read_input_tokens":3,"cache_creation_input_tokens":3,"output_tokens":1}}}),
                json!({"type":"content_block_delta","delta":{"type":"text_delta","text":"x"}}),
                json!({"type":"message_delta","usage":{"output_tokens":4}}),
                json!({"type":"message_delta","usage":{"output_tokens":5}}),
                json!({"type":"message_stop"}),
            ],
            false,
        );
        assert_eq!(
            (
                claude.input,
                claude.output,
                claude.cached_input,
                claude.total
            ),
            (Some(8), Some(5), Some(3), Some(13))
        );
        let local = read(
            "ollama",
            b"{\"done\":true,\"message\":{\"content\":\"x\"}}\n".as_slice(),
            &AtomicBool::new(false),
            |_| true,
        )
        .unwrap();
        assert_eq!(local, ResponseUsage::default());
        let sampled = super::super::super::receipt::sample(
            &json!({"inputTokens":8,"outputTokens":2,"cachedInputTokens":3,"responseId":"private"}),
        );
        assert_eq!(
            (sampled.total, sampled.cached_input, sampled.usd_ticks),
            (Some(10), Some(3), None)
        );
    }
}
