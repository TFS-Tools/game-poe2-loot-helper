//! The real server loop with the real Path of Building, over in-memory pipes. One test, because loading PoB
//! takes a few seconds. No network, and a data folder of its own.
use engine::store::{store_file, Stored};
use serde_json::{json, Value};
use std::{
    fs,
    io::{pipe, BufRead, BufReader, PipeReader, PipeWriter, Write},
    thread,
};

struct Client {
    to: PipeWriter,
    from: BufReader<PipeReader>,
    id: u64,
}

impl Client {
    fn send(&mut self, method: &str, params: Value) -> u64 {
        self.id += 1;
        writeln!(self.to, "{}", json!({"jsonrpc": "2.0", "id": self.id, "method": method, "params": params})).unwrap();
        self.id
    }

    fn receive(&mut self) -> Value {
        let mut line = String::new();
        self.from.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }

    /// Calls a tool: its JSON answer, or its error text.
    fn tool(&mut self, name: &str, args: Value) -> Result<Value, String> {
        let id = self.send("tools/call", json!({"name": name, "arguments": args}));
        let res = self.receive();
        assert_eq!(res["id"], id);
        let text = res["result"]["content"][0]["text"].as_str().unwrap();
        if res["result"]["isError"] == true {
            Err(text.into())
        } else {
            Ok(serde_json::from_str(text).unwrap())
        }
    }
}

#[test]
fn an_ai_program_reads_and_changes_the_build() {
    let dir = std::env::temp_dir().join(format!("companion-test-mcp-loop-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    std::env::set_var("COMPANION_DATA", &dir);
    let code = include_str!("../../../test/fixtures/deadeye.code").trim();
    let state = |mcp: bool| json!({"build": {"code": code, "source": {"kind": "paste"}, "importedAt": "t"}, "settings": {"mcp": mcp, "hotkey": "Ctrl+Shift+F7"}});
    fs::write(store_file(), state(false).to_string()).unwrap();

    let (input, to) = pipe().unwrap();
    let (from, output) = pipe().unwrap();
    let server = thread::spawn(move || mcp::serve(BufReader::new(input), output));
    let mut c = Client { to, from: BufReader::new(from), id: 0 };

    c.send("initialize", json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "test", "version": "1"}}));
    assert_eq!(c.receive()["result"]["serverInfo"]["name"], "poe2-build-companion");
    writeln!(c.to, "{}\n", json!({"jsonrpc": "2.0", "method": "notifications/initialized"})).unwrap();
    c.send("tools/list", json!({}));
    assert_eq!(c.receive()["result"]["tools"].as_array().unwrap().len(), 14);

    // The setting is read again at each call.
    assert!(c.tool("get_stats", json!({})).unwrap_err().contains("turned off"));
    fs::write(store_file(), state(true).to_string()).unwrap();

    // "ping" is answered while Path of Building still loads.
    let call = c.send("tools/call", json!({"name": "get_stats"}));
    let ping = c.send("ping", json!({}));
    assert_eq!(c.receive()["id"], ping);
    let res = c.receive();
    assert_eq!(res["id"], call);
    let stats: Value = serde_json::from_str(res["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!((&stats["stats"]["Life"], &stats["stats"]["TotalEHP"], &stats["stats"]["CombinedDPS"]), (&json!(1607), &json!(5071), &json!(84828)));
    let main = stats["skills"].as_array().unwrap().iter().find(|s| s["main"] == true).unwrap();
    let (basic, advanced) = (main["basicDamage"].as_i64().unwrap(), main["advancedDamage"].as_i64().unwrap());
    assert!(basic > 0 && basic <= main["dps"].as_i64().unwrap() && advanced >= main["dps"].as_i64().unwrap());

    let character = c.tool("get_character", json!({})).unwrap();
    assert_eq!((&character["ascendancy"], &character["source"]), (&json!("Deadeye"), &json!("pasted build code")));
    let details = c.tool("get_skill_details", json!({})).unwrap();
    assert_eq!((&details["name"], &details["main"]), (&character["mainSkill"], &json!(true)));
    assert_eq!(c.tool("get_defence_details", json!({})).unwrap()["stats"]["Life"], 1607);

    let ring = "Item Class: Rings\nRarity: Rare\nTest Ring\nTopaz Ring\n--------\nItem Level: 80\n--------\n+100 to maximum Life\n+40% to Chaos Resistance";
    let compared = c.tool("evaluate_item", json!({"item_text": ring})).unwrap();
    let slot = compared["slots"].as_array().unwrap().iter().find(|s| s["slot"] == "Ring 2").unwrap();
    for reading in ["basicDamage", "advancedDamage"] {
        assert!(slot[reading]["before"].is_i64() && slot[reading]["after"].is_i64(), "{slot}");
    }
    assert_eq!((&slot["basicDamage"]["before"], &slot["advancedDamage"]["before"]), (&main["basicDamage"], &main["advancedDamage"]));

    let what = c.tool("what_if", json!({"mods": ["+100 to maximum Life", "makes tea"]})).unwrap();
    assert!(what["changes"]["Life"]["after"].as_i64().unwrap() > 1607);
    assert_eq!(what["notUnderstood"], json!(["makes tea"]));

    let equipped = c.tool("equip_item", json!({"item_text": ring, "slot": "Ring 2"})).unwrap();
    assert_eq!((&equipped["equipped"], &equipped["ehpChangePct"]), (&json!("Test Ring"), &slot["ehpChangePct"]));
    let now = c.tool("get_character", json!({})).unwrap();
    assert_eq!(now["gear"].as_array().unwrap().iter().find(|g| g["slot"] == "Ring 2").unwrap()["name"], "Test Ring");
    assert_eq!(c.tool("get_stats", json!({})).unwrap()["stats"]["TotalEHP"], equipped["changes"]["TotalEHP"]["after"]);

    c.tool("set_target_build", json!({"code_or_link": code, "name": "Guide"})).unwrap();
    let target = c.tool("get_target", json!({})).unwrap();
    assert_eq!(target["target"]["name"], "Guide");
    let row = target["slots"].as_array().unwrap().iter().find(|s| s["slot"] == "Ring 2").unwrap();
    assert_eq!(row["worn"], "Test Ring");

    let saved = Stored::parse(&fs::read_to_string(store_file()).unwrap(), |_| true).unwrap();
    assert_eq!((saved.settings.hotkey.as_str(), saved.build.unwrap().equips.len(), saved.target.unwrap().name.as_str()), ("Ctrl+Shift+F7", 1, "Guide"));

    // The server ends with its input.
    drop(c);
    server.join().unwrap();
    fs::remove_dir_all(dir).unwrap();
}
