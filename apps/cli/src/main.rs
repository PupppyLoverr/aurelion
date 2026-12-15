use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::process::Command as ProcessCommand;

use anyhow::{Context, Result};
use aurelion_core::{Command, DesktopPlan, ScreenBounds};
use aurelion_integrations::{OpenAiCompatibleConfig, parse_openui_lang};
use aurelion_memory::MemoryStore;
use aurelion_orchestration::{GuestOs, VmManager};
use aurelion_semantic::{SemanticGraph, capture_frontmost, list_cdp_targets, recognize_text_nodes};
use aurelion_voice::{LocalSpeaker, LocalWhisper};
use serde_json::{Value, json};

fn main() -> Result<()> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    match args.first().map(String::as_str) {
        None | Some("help" | "/help" | "--help" | "-h") => print_help(),
        Some("desktop") => launch_desktop()?,
        Some("parse") => {
            let command = args[1..].join(" ");
            let parsed = Command::parse(&command).context("failed to parse command")?;
            println!("{}", serde_json::to_string_pretty(&parsed)?);
        }
        Some("observe") => {
            let max_nodes = args
                .get(1)
                .and_then(|value| value.parse::<usize>().ok())
                .unwrap_or(60);
            let snapshot = capture_frontmost(1, max_nodes)?;
            let graph = SemanticGraph::from_snapshot(snapshot.clone())?;
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "application": snapshot.application,
                    "window": snapshot.window,
                    "node_count": snapshot.nodes.len(),
                    "compact": graph.compact_text(max_nodes),
                }))?
            );
        }
        Some("transcribe") => {
            let audio = args.get(1).context("missing audio path")?;
            let model = args
                .get(2)
                .map(PathBuf::from)
                .unwrap_or_else(default_whisper_model);
            let whisper = LocalWhisper::new("whisper-cli", model);
            println!("{}", whisper.transcribe(audio)?);
        }
        Some("memory") => handle_memory_cli(&args[1..])?,
        Some("ask") => handle_ask_cli(&args[1..])?,
        Some("tabs") => {
            let endpoint = args
                .get(1)
                .map(String::as_str)
                .unwrap_or("http://127.0.0.1:29229");
            let targets = list_cdp_targets(endpoint)?;
            println!("{}", serde_json::to_string_pretty(&targets)?);
        }
        Some("speak") => {
            let text = args[1..].join(" ");
            LocalSpeaker::default().speak(&text)?;
        }
        Some("ocr") => {
            let image = args.get(1).context("missing image path")?;
            let nodes = recognize_text_nodes(image, "ocr-root")?;
            println!("{}", serde_json::to_string_pretty(&nodes)?);
        }
        Some("openui") => {
            let source = args[1..].join(" ");
            let node = parse_openui_lang(&source)?;
            println!("{}", serde_json::to_string_pretty(&node)?);
        }
        Some("vm") => handle_vm_cli(&args[1..])?,
        Some("mcp") => run_mcp(io::stdin().lock(), io::stdout().lock())?,
        Some(other) => anyhow::bail!("unknown command: {other}"),
    }
    Ok(())
}

fn print_help() {
    println!(
        "Aurelion\n\nUsage:\n  aurelion desktop [--settings|--openui|--autocomplete]\n  aurelion parse '<command>'\n  aurelion observe [max_nodes]\n  aurelion ocr <image.png>\n  aurelion openui '<openui-lang-or-json>'\n  aurelion vm <list|preset <name> <omarchy|linux|windows|macos>>\n  aurelion tabs [cdp_endpoint]\n  aurelion transcribe <audio.wav> [model.bin]\n  aurelion speak <text>\n  aurelion memory add <kind> <text>\n  aurelion memory search <query>\n  aurelion ask <prompt>\n  aurelion mcp\n"
    );
}

fn handle_vm_cli(args: &[String]) -> Result<()> {
    let dir = default_data_dir().join("vms");
    let mut mgr = VmManager::open(dir.join("vms.json"))?;
    match args.first().map(String::as_str) {
        Some("list") | None => {
            let items: Vec<Value> = mgr
                .list()
                .into_iter()
                .map(|(cfg, status)| json!({ "config": cfg, "status": status }))
                .collect();
            println!("{}", serde_json::to_string_pretty(&items)?);
        }
        Some("preset") => {
            let name = args.get(1).context("missing vm name")?;
            let guest = match args.get(2).map(String::as_str).unwrap_or("omarchy") {
                "omarchy" => GuestOs::Omarchy,
                "linux" => GuestOs::Linux,
                "windows" => GuestOs::Windows,
                "macos" => GuestOs::MacOs,
                other => anyhow::bail!("unknown guest os: {other}"),
            };
            let cfg = VmManager::preset(name, guest, &dir);
            mgr.register(cfg.clone())?;
            println!("{}", serde_json::to_string_pretty(&cfg)?);
        }
        _ => anyhow::bail!("usage: aurelion vm <list|preset <name> <omarchy|linux|windows|macos>>"),
    }
    Ok(())
}

fn handle_ask_cli(args: &[String]) -> Result<()> {
    let mut harness_override: Option<String> = None;
    let mut prompt_parts = Vec::new();
    let mut idx = 0;
    while idx < args.len() {
        if args[idx] == "--harness" && idx + 1 < args.len() {
            harness_override = Some(args[idx + 1].clone());
            idx += 2;
        } else {
            prompt_parts.push(args[idx].as_str());
            idx += 1;
        }
    }
    let prompt = prompt_parts.join(" ");
    let app_config = aurelion_orchestration::AppConfig::load_or_default(
        &aurelion_orchestration::AppConfig::default_path(),
    );
    let selected = harness_override.unwrap_or(app_config.active_harness);
    if selected != "local-llama"
        && let Some(profile) = app_config.harnesses.iter().find(|h| h.name == selected)
    {
        let res = profile.run(&prompt)?;
        println!("{}", res.text);
        return Ok(());
    }
    let base_url =
        std::env::var("AURELION_BASE_URL").unwrap_or_else(|_| "http://127.0.0.1:18080/v1".into());
    let model = std::env::var("AURELION_MODEL").unwrap_or_else(|_| "qwen2.5-0.5b".into());
    let api_key = std::env::var("AURELION_API_KEY").ok();
    let mut config = OpenAiCompatibleConfig::local_llama(base_url, model);
    config.api_key = api_key;
    config.system_prompt =
        Some("You are Aurelion, a concise desktop agent. Respond briefly and clearly.".into());
    println!("{}", config.chat(&prompt)?);
    Ok(())
}

fn default_data_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".aurelion")
}

fn default_whisper_model() -> PathBuf {
    default_data_dir()
        .join("models")
        .join("ggml-tiny.en-q5_1.bin")
}

fn open_default_memory() -> Result<MemoryStore> {
    let dir = default_data_dir();
    std::fs::create_dir_all(&dir)?;
    Ok(MemoryStore::open(dir.join("memory.db"))?)
}

fn handle_memory_cli(args: &[String]) -> Result<()> {
    let store = open_default_memory()?;
    match args.first().map(String::as_str) {
        Some("add") => {
            let kind = args.get(1).context("missing memory kind")?;
            let content = args.get(2..).context("missing memory content")?.join(" ");
            let id = store.remember(kind, &content, 70)?;
            println!("{}", json!({ "id": id, "kind": kind, "content": content }));
        }
        Some("search") => {
            let query = args.get(1..).context("missing search query")?.join(" ");
            let hits = store.search(&query, 10)?;
            let out: Vec<Value> = hits
                .into_iter()
                .map(|m| {
                    json!({
                        "id": m.id,
                        "kind": m.kind,
                        "content": m.content,
                        "importance": m.importance,
                    })
                })
                .collect();
            println!("{}", serde_json::to_string_pretty(&out)?);
        }
        _ => anyhow::bail!("usage: aurelion memory <add|search> ..."),
    }
    Ok(())
}

fn launch_desktop() -> Result<()> {
    ProcessCommand::new("aurelion-desktop")
        .spawn()
        .context("launch aurelion-desktop from PATH")?;
    Ok(())
}

fn run_mcp<R: BufRead, W: Write>(reader: R, mut writer: W) -> Result<()> {
    for line in reader.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let request: Value = match serde_json::from_str(&line) {
            Ok(request) => request,
            Err(error) => {
                writeln!(
                    writer,
                    "{}",
                    json_rpc_error(Value::Null, -32700, &error.to_string())
                )?;
                writer.flush()?;
                continue;
            }
        };
        if let Some(response) = handle_mcp_request(&request) {
            writeln!(writer, "{}", serde_json::to_string(&response)?)?;
            writer.flush()?;
        }
    }
    Ok(())
}

fn handle_mcp_request(request: &Value) -> Option<Value> {
    let id = request.get("id").cloned();
    let method = request.get("method").and_then(Value::as_str)?;
    if method == "notifications/initialized" || id.is_none() {
        return None;
    }
    let id = id.unwrap_or(Value::Null);
    let params = request.get("params").cloned().unwrap_or(Value::Null);
    Some(match method {
        "initialize" => json_rpc_result(
            id,
            json!({
                "protocolVersion": "2025-06-18",
                "capabilities": { "tools": { "listChanged": false } },
                "serverInfo": { "name": "aurelion", "version": env!("CARGO_PKG_VERSION") }
            }),
        ),
        "ping" => json_rpc_result(id, json!({})),
        "tools/list" => json_rpc_result(id, tools_list()),
        "tools/call" => match call_tool(&params) {
            Ok(result) => json_rpc_result(id, result),
            Err(error) => json_rpc_error(id, -32602, &error),
        },
        _ => json_rpc_error(id, -32601, "method not found"),
    })
}

fn tools_list() -> Value {
    json!({
        "tools": [
            {
                "name": "parse_command",
                "description": "Parse Aurelion slash commands, teammate targets, and context references.",
                "inputSchema": {
                    "type": "object",
                    "properties": { "input": { "type": "string" } },
                    "required": ["input"],
                    "additionalProperties": false
                }
            },
            {
                "name": "validate_desktop_plan",
                "description": "Validate a proposed desktop action plan without executing it.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "plan": { "type": "object" },
                        "width": { "type": "integer", "minimum": 1 },
                        "height": { "type": "integer", "minimum": 1 }
                    },
                    "required": ["plan", "width", "height"],
                    "additionalProperties": false
                }
            },
            {
                "name": "observe_frontmost",
                "description": "Capture the frontmost window as a compact Semantic Screen Graph without vision.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "max_nodes": { "type": "integer", "minimum": 1, "maximum": 500 }
                    },
                    "additionalProperties": false
                }
            },
            {
                "name": "memory_search",
                "description": "Search Aurelion's persistent local FTS5 memory store.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "query": { "type": "string" },
                        "limit": { "type": "integer", "minimum": 1, "maximum": 50 }
                    },
                    "required": ["query"],
                    "additionalProperties": false
                }
            }
        ]
    })
}

fn call_tool(params: &Value) -> Result<Value, String> {
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| "missing tool name".to_string())?;
    let arguments = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let data = match name {
        "parse_command" => {
            let input = arguments
                .get("input")
                .and_then(Value::as_str)
                .ok_or_else(|| "input must be a string".to_string())?;
            serde_json::to_value(Command::parse(input).map_err(|error| error.to_string())?)
                .map_err(|error| error.to_string())?
        }
        "validate_desktop_plan" => {
            let plan: DesktopPlan = serde_json::from_value(
                arguments
                    .get("plan")
                    .cloned()
                    .ok_or_else(|| "missing plan".to_string())?,
            )
            .map_err(|error| error.to_string())?;
            let width = read_u32(&arguments, "width")?;
            let height = read_u32(&arguments, "height")?;
            plan.validate(ScreenBounds { width, height })
                .map_err(|error| error.to_string())?;
            json!({ "valid": true })
        }
        "observe_frontmost" => {
            let max_nodes = arguments
                .get("max_nodes")
                .and_then(Value::as_u64)
                .and_then(|value| usize::try_from(value).ok())
                .unwrap_or(60);
            let snapshot = capture_frontmost(1, max_nodes).map_err(|error| error.to_string())?;
            let graph = SemanticGraph::from_snapshot(snapshot.clone())
                .map_err(|error| error.to_string())?;
            json!({
                "application": snapshot.application,
                "window": snapshot.window,
                "node_count": snapshot.nodes.len(),
                "compact": graph.compact_text(max_nodes),
            })
        }
        "memory_search" => {
            let query = arguments
                .get("query")
                .and_then(Value::as_str)
                .ok_or_else(|| "query must be a string".to_string())?;
            let limit = arguments
                .get("limit")
                .and_then(Value::as_u64)
                .and_then(|value| usize::try_from(value).ok())
                .unwrap_or(10);
            let store = open_default_memory().map_err(|error| error.to_string())?;
            let hits = store
                .search(query, limit)
                .map_err(|error| error.to_string())?;
            json!({
                "results": hits.into_iter().map(|m| json!({
                    "id": m.id,
                    "kind": m.kind,
                    "content": m.content,
                    "importance": m.importance,
                })).collect::<Vec<_>>()
            })
        }
        _ => return Err(format!("unknown tool: {name}")),
    };
    Ok(json!({
        "content": [{ "type": "text", "text": serde_json::to_string(&data).unwrap_or_default() }],
        "structuredContent": data,
        "isError": false
    }))
}

fn read_u32(value: &Value, key: &str) -> Result<u32, String> {
    value
        .get(key)
        .and_then(Value::as_u64)
        .and_then(|number| u32::try_from(number).ok())
        .filter(|number| *number > 0)
        .ok_or_else(|| format!("{key} must be a positive 32-bit integer"))
}

fn json_rpc_result(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn json_rpc_error(id: Value, code: i32, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_mcp_tools() {
        let response = handle_mcp_request(&json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/list"
        }))
        .unwrap();
        assert_eq!(response["result"]["tools"].as_array().unwrap().len(), 4);
    }

    #[test]
    fn parses_command_through_mcp() {
        let response = handle_mcp_request(&json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "parse_command",
                "arguments": { "input": "/swarm @nova ship #github" }
            }
        }))
        .unwrap();
        assert_eq!(
            response["result"]["structuredContent"]["kind"],
            Value::String("swarm".into())
        );
    }
}
