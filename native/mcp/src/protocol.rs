//! Minimal MCP server protocol (JSON-RPC 2.0, one message per line). Only what a tool server needs:
//! initialize, ping, tools/list, tools/call. No input or output here, so it can be tested.
use serde_json::{json, Value};

pub const PROTOCOL_VERSION: &str = "2025-06-18";

/// S: what the tools work with.
pub struct Tool<S> {
    pub name: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub input_schema: Value,
    /// Changes something (all others only read).
    pub writes: bool,
    /// The result becomes JSON text. The error is a text for the user and the AI.
    pub run: fn(&mut S, &Value) -> Result<Value, String>,
}

pub struct ServerInfo {
    pub name: &'static str,
    pub version: &'static str,
    pub instructions: Option<&'static str>,
}

/// What to do with one incoming line.
pub enum Reply<'a, S> {
    /// Notifications and responses from the client get no answer.
    Nothing,
    Now(Value),
    /// The tool must run first (see `call`).
    Call { id: Value, tool: &'a Tool<S>, args: Value },
}

fn reply(id: Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn fail(id: Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

fn text_result(text: &str, is_error: bool) -> Value {
    json!({"content": [{"type": "text", "text": text}], "isError": is_error})
}

/// Tool errors go back as a normal result with isError, so the AI can read and explain them.
pub fn tool_error(id: Value, text: &str) -> Value {
    reply(id, text_result(text, true))
}

/// Handles one incoming line. Never fails: broken input gets an error answer.
pub fn handle_message<'a, S>(line: &str, info: &ServerInfo, tools: &'a [Tool<S>]) -> Reply<'a, S> {
    let Ok(msg) = serde_json::from_str::<Value>(line) else {
        return Reply::Now(fail(Value::Null, -32700, "Parse error"));
    };
    if !msg.is_object() {
        return Reply::Now(fail(Value::Null, -32600, "Invalid request"));
    }
    let (Some(id), Some(method)) = (msg.get("id").cloned(), msg["method"].as_str()) else {
        return Reply::Nothing;
    };
    let params = &msg["params"];
    Reply::Now(match method {
        "initialize" => {
            let mut result = json!({
                "protocolVersion": params["protocolVersion"].as_str().unwrap_or(PROTOCOL_VERSION),
                "capabilities": {"tools": {"listChanged": false}},
                "serverInfo": {"name": info.name, "version": info.version},
            });
            if let Some(text) = info.instructions {
                result["instructions"] = text.into();
            }
            reply(id, result)
        }
        "ping" => reply(id, json!({})),
        "tools/list" => reply(id, json!({"tools": tools.iter().map(describe).collect::<Vec<_>>()})),
        "tools/call" => {
            let name = params["name"].as_str().unwrap_or("undefined");
            match tools.iter().find(|t| t.name == name) {
                Some(tool) => return Reply::Call { id, tool, args: params["arguments"].clone() },
                None => fail(id, -32602, &format!("Unknown tool: {name}")),
            }
        }
        _ => fail(id, -32601, &format!("Method not found: {method}")),
    })
}

fn describe<S>(t: &Tool<S>) -> Value {
    let annotations = if t.writes {
        json!({"readOnlyHint": false, "destructiveHint": false, "idempotentHint": true, "openWorldHint": true})
    } else {
        json!({"readOnlyHint": true, "openWorldHint": false})
    };
    json!({"name": t.name, "title": t.title, "description": t.description, "inputSchema": t.input_schema, "annotations": annotations})
}

/// Runs a tool and makes the answer.
pub fn call<S>(id: Value, tool: &Tool<S>, args: &Value, state: &mut S) -> Value {
    let given = |name: &str| args.get(name).is_some_and(|v| !v.is_null() && v.as_str().is_none_or(|s| !s.trim().is_empty()));
    let required = tool.input_schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str);
    let result = match required.into_iter().find(|r| !given(r)) {
        Some(missing) => Err(format!("Missing argument: {missing}")),
        None => (tool.run)(state, args),
    };
    match result {
        Ok(v) => reply(id, text_result(&format!("{v:#}"), false)),
        Err(e) => tool_error(id, &e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INFO: ServerInfo = ServerInfo { name: "poe2-build-companion", version: "1.2.3", instructions: Some("Read-only.") };

    fn tools() -> Vec<Tool<()>> {
        let echo = |name, input_schema, writes, run| Tool { name, title: "Echo", description: "Returns its input", input_schema, writes, run };
        vec![
            echo("echo", json!({"type": "object", "properties": {"text": {"type": "string"}}, "required": ["text"]}), false, |_, args| Ok(json!({"said": args["text"]}))),
            echo("broken", json!({"type": "object", "properties": {}}), true, |_, _| Err("The AI connection is turned off.".into())),
        ]
    }

    fn send(line: &str) -> Option<Value> {
        let tools = tools();
        match handle_message(line, &INFO, &tools) {
            Reply::Nothing => None,
            Reply::Now(v) => Some(v),
            Reply::Call { id, tool, args } => Some(call(id, tool, &args, &mut ())),
        }
    }

    fn ask(mut msg: Value) -> Value {
        msg["jsonrpc"] = "2.0".into();
        send(&msg.to_string()).unwrap()
    }

    #[test]
    fn answers_initialize_with_the_tools_capability_and_instructions() {
        let r = ask(json!({"id": 1, "method": "initialize", "params": {"protocolVersion": "2025-03-26", "capabilities": {}, "clientInfo": {"name": "test"}}}));
        assert_eq!((&r["id"], &r["result"]["protocolVersion"]), (&json!(1), &json!("2025-03-26")));
        assert_eq!(r["result"]["capabilities"], json!({"tools": {"listChanged": false}}));
        assert_eq!(r["result"]["serverInfo"], json!({"name": "poe2-build-companion", "version": "1.2.3"}));
        assert_eq!(r["result"]["instructions"], "Read-only.");
        assert_eq!(ask(json!({"id": 2, "method": "initialize", "params": {}}))["result"]["protocolVersion"], PROTOCOL_VERSION);
    }

    #[test]
    fn ignores_notifications_and_lists_tools() {
        assert_eq!(send(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#), None);
        assert_eq!(send(r#"{"jsonrpc":"2.0","id":4,"result":{}}"#), None);
        let r = ask(json!({"id": "a", "method": "tools/list"}));
        let list = r["result"]["tools"].as_array().unwrap();
        assert_eq!((&list[0]["name"], &list[1]["name"], list.len()), (&json!("echo"), &json!("broken"), 2));
        assert_eq!(list[0]["inputSchema"]["required"], json!(["text"]));
    }

    #[test]
    fn marks_tools_that_change_something() {
        let r = ask(json!({"id": 1, "method": "tools/list"}));
        assert_eq!(r["result"]["tools"][0]["annotations"], json!({"readOnlyHint": true, "openWorldHint": false}));
        let writes = &r["result"]["tools"][1]["annotations"];
        assert_eq!((&writes["readOnlyHint"], &writes["destructiveHint"]), (&json!(false), &json!(false)));
    }

    #[test]
    fn runs_a_tool_and_returns_its_result_as_json_text() {
        let r = ask(json!({"id": 3, "method": "tools/call", "params": {"name": "echo", "arguments": {"text": "hi"}}}));
        assert_eq!(r["result"]["isError"], false);
        let said: Value = serde_json::from_str(r["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(said, json!({"said": "hi"}));
    }

    #[test]
    fn reports_tool_problems_so_the_ai_can_explain_them() {
        let off = ask(json!({"id": 4, "method": "tools/call", "params": {"name": "broken", "arguments": {}}}));
        assert_eq!(off["result"], json!({"content": [{"type": "text", "text": "The AI connection is turned off."}], "isError": true}));
        for params in [json!({"name": "echo", "arguments": {}}), json!({"name": "echo"}), json!({"name": "echo", "arguments": {"text": ""}})] {
            let missing = ask(json!({"id": 5, "method": "tools/call", "params": params}));
            assert_eq!(missing["result"]["content"][0]["text"], "Missing argument: text");
        }
        assert_eq!(ask(json!({"id": 6, "method": "tools/call", "params": {"name": "nope"}}))["error"]["code"], -32602);
    }

    #[test]
    fn rejects_broken_input_and_unknown_methods() {
        assert_eq!(send("{oops").unwrap()["error"]["code"], -32700);
        assert_eq!(send("[]").unwrap()["error"]["code"], -32600);
        assert_eq!(ask(json!({"id": 7, "method": "resources/list"}))["error"]["code"], -32601);
        assert_eq!(ask(json!({"id": 8, "method": "ping"}))["result"], json!({}));
    }
}
