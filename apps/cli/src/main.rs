use std::io::{self, BufRead, Write};
use std::process::Command as ProcessCommand;

use anyhow::{Context, Result};
use aurelion_core::{Command, DesktopPlan, ScreenBounds};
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
        Some("mcp") => run_mcp(io::stdin().lock(), io::stdout().lock())?,
        Some(other) => anyhow::bail!("unknown command: {other}"),
    }
    Ok(())
}

fn print_help() {
    println!(
        "Aurelion\n\nUsage:\n  aurelion desktop\n  aurelion parse '<command>'\n  aurelion mcp\n"
    );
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
        assert_eq!(response["result"]["tools"].as_array().unwrap().len(), 2);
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
