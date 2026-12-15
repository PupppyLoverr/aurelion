use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::process::Command;
use std::thread;

use anyhow::Result;
use aurelion_control::GhostController;
use aurelion_core::DesktopPlan;
use aurelion_semantic::{SemanticGraph, capture_frontmost};
use serde_json::{Value, json};

fn main() -> Result<()> {
    let bind = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "127.0.0.1:7842".into());
    let listener = TcpListener::bind(&bind)?;
    eprintln!("aurelion-daemon listening on {bind}");
    for incoming in listener.incoming() {
        match incoming {
            Ok(stream) => {
                thread::spawn(move || {
                    let _ = handle_client(stream);
                });
            }
            Err(err) => eprintln!("accept error: {err}"),
        }
    }
    Ok(())
}

fn handle_client(stream: TcpStream) -> Result<()> {
    let mut writer = stream.try_clone()?;
    let reader = BufReader::new(stream);
    for line in reader.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let response = match serde_json::from_str::<Value>(&line) {
            Ok(req) => handle_rpc(&req),
            Err(err) => json!({
                "jsonrpc": "2.0",
                "id": null,
                "error": { "code": -32700, "message": err.to_string() }
            }),
        };
        writeln!(writer, "{}", serde_json::to_string(&response)?)?;
        writer.flush()?;
    }
    Ok(())
}

pub fn handle_rpc(request: &Value) -> Value {
    let id = request.get("id").cloned().unwrap_or(Value::Null);
    let method = request
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let params = request.get("params").cloned().unwrap_or_else(|| json!({}));

    let result: Result<Value, String> = match method {
        "health" => Ok(json!({
            "status": "ok",
            "version": env!("CARGO_PKG_VERSION"),
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
        })),
        "observe_frontmost" => {
            let max_nodes = params
                .get("max_nodes")
                .and_then(Value::as_u64)
                .and_then(|v| usize::try_from(v).ok())
                .unwrap_or(60);
            capture_frontmost(1, max_nodes)
                .map_err(|e| e.to_string())
                .and_then(|snap| {
                    let graph =
                        SemanticGraph::from_snapshot(snap.clone()).map_err(|e| e.to_string())?;
                    Ok(json!({
                        "application": snap.application,
                        "window": snap.window,
                        "node_count": snap.nodes.len(),
                        "compact": graph.compact_text(max_nodes),
                    }))
                })
        }
        "execute_ghost" => {
            let plan: Result<DesktopPlan, _> =
                serde_json::from_value(params.get("plan").cloned().unwrap_or(Value::Null));
            match plan {
                Ok(plan) => capture_frontmost(1, 100)
                    .map_err(|e| e.to_string())
                    .and_then(|snap| SemanticGraph::from_snapshot(snap).map_err(|e| e.to_string()))
                    .and_then(|graph| {
                        GhostController
                            .execute_plan(&plan, &graph)
                            .map_err(|e| e.to_string())
                    })
                    .map(|()| json!({ "executed": true })),
                Err(err) => Err(err.to_string()),
            }
        }
        "shell" => {
            let cmd = params
                .get("command")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if cmd.trim().is_empty() {
                Err("command cannot be empty".into())
            } else {
                #[cfg(target_os = "windows")]
                let output = Command::new("cmd").args(["/C", cmd]).output();
                #[cfg(not(target_os = "windows"))]
                let output = Command::new("sh").args(["-c", cmd]).output();
                match output {
                    Ok(out) => Ok(json!({
                        "code": out.status.code(),
                        "stdout": String::from_utf8_lossy(&out.stdout),
                        "stderr": String::from_utf8_lossy(&out.stderr),
                    })),
                    Err(err) => Err(err.to_string()),
                }
            }
        }
        _ => Err(format!("unknown method: {method}")),
    };

    match result {
        Ok(res) => json!({ "jsonrpc": "2.0", "id": id, "result": res }),
        Err(msg) => json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": -32000, "message": msg }
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn responds_to_health_and_shell_rpc() {
        let health = handle_rpc(&json!({"jsonrpc":"2.0","id":1,"method":"health"}));
        assert_eq!(health["result"]["status"], "ok");

        let sh = handle_rpc(&json!({
            "jsonrpc":"2.0",
            "id":2,
            "method":"shell",
            "params":{"command":"printf aurelion-daemon"}
        }));
        assert_eq!(sh["result"]["stdout"], "aurelion-daemon");
    }
}
