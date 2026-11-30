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
) -> Result<(), String> {
    let mut reader = BufReader::new(body);
    let mut line = String::new();
    let mut event = String::new();
    let mut had_text = false;
    loop {
        if stop.load(Ordering::Acquire) {
            return Ok(());
        }
        line.clear();
        let size = (&mut reader)
            .take(2 * 1024 * 1024)
            .read_line(&mut line)
            .map_err(|_| "Could not read the provider stream.")?;
        if size == 0 {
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
            return complete(had_text);
        }
        let data: Value =
            serde_json::from_str(payload).map_err(|_| "Invalid provider stream frame.")?;
        if data.get("error").is_some() || data["type"] == "error" {
            return Err("The provider reported an error during generation.".into());
        }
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
                candidate["finishReason"].is_string()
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
                return Ok(());
            }
        }
        if finished {
            return complete(had_text);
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
