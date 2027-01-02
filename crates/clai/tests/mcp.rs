//! Tests of the MCP server. They talk to the finished program like a real client.

mod common;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use common::{Directory, write_photo};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

struct Client {
    process: Child,
    input: Option<ChildStdin>,
    replies: Receiver<Value>,
    last_id: u64,
    /// The answer to the opening handshake.
    greeting: Value,
}

impl Client {
    fn start(directory: &Path) -> Self {
        Self::start_with(directory, |_| {})
    }

    fn start_with(directory: &Path, change: impl FnOnce(&mut Command)) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_clai"));
        command.args(["mcp", "--time-limit", "20"]);
        change(&mut command);
        let mut process = command
            .current_dir(directory)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let output = BufReader::new(process.stdout.take().unwrap());
        let (sender, replies) = channel();
        std::thread::spawn(move || {
            for line in output.lines().map_while(Result::ok) {
                // Anything that is not a message would confuse a client
                let message = serde_json::from_str(&line)
                    .unwrap_or_else(|_| panic!("unexpected output: {line}"));
                if sender.send(message).is_err() {
                    break;
                }
            }
        });
        let mut client = Self {
            input: process.stdin.take(),
            process,
            replies,
            last_id: 0,
            greeting: Value::Null,
        };
        client.greeting = client.request(
            "initialize",
            json!({
                "protocolVersion": "2025-11-25",
                "capabilities": {},
                "clientInfo": {"name": "test", "version": "1"}
            }),
        );
        client.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        client
    }

    fn send(&mut self, message: &Value) {
        let input = self.input.as_mut().unwrap();
        writeln!(input, "{message}").unwrap();
    }

    fn send_request(&mut self, method: &str, params: Value) -> u64 {
        self.last_id += 1;
        let id = self.last_id;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        id
    }

    fn receive(&self) -> Value {
        self.replies.recv_timeout(Duration::from_secs(120)).unwrap()
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.send_request(method, params);
        let mut reply = self.receive();
        assert_eq!(reply["id"], id, "{reply}");
        match reply["result"].take() {
            Value::Null => panic!("{reply}"),
            result => result,
        }
    }

    fn call(&mut self, tool: &str, arguments: Value) -> Reply {
        let params = json!({"name": tool, "arguments": arguments});
        Reply(self.request("tools/call", params))
    }

    /// Calls a tool that must succeed and returns its text.
    fn text(&mut self, tool: &str, arguments: Value) -> String {
        let reply = self.call(tool, arguments);
        assert!(!reply.is_error(), "{}", reply.0);
        reply.text()
    }

    /// Calls a tool that must fail and returns the message.
    fn error(&mut self, tool: &str, arguments: Value) -> String {
        let reply = self.call(tool, arguments);
        assert!(reply.is_error(), "{}", reply.0);
        reply.text()
    }

    fn run(&mut self, script: &str) -> String {
        self.text("run", json!({"script": script}))
    }

    fn session(&mut self, arguments: Value) -> String {
        self.text("session", arguments)
    }

    /// Closes the connection. The server has to end by itself.
    fn end(mut self) {
        self.input = None;
        for _ in 0..200 {
            if let Some(status) = self.process.try_wait().unwrap() {
                assert!(status.success());
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("the server is still running");
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

struct Reply(Value);

impl Reply {
    fn is_error(&self) -> bool {
        self.0["isError"] == true
    }

    fn content(&self, kind: &str) -> Vec<&Value> {
        let content = self.0["content"].as_array().unwrap();
        content.iter().filter(|c| c["type"] == kind).collect()
    }

    fn text(&self) -> String {
        let texts = self.content("text").into_iter();
        let texts: Vec<&str> = texts.map(|c| c["text"].as_str().unwrap()).collect();
        texts.join("\n")
    }

    /// Width and height of the only image.
    fn image_size(&self) -> (u32, u32) {
        let images = self.content("image");
        assert_eq!(images.len(), 1, "{}", self.text());
        assert_eq!(images[0]["mimeType"], "image/png");
        let bytes = STANDARD.decode(images[0]["data"].as_str().unwrap());
        let bytes = bytes.unwrap();
        let reader = png::Decoder::new(std::io::Cursor::new(bytes)).read_info();
        reader.unwrap().info().size()
    }
}

/// Real tokenizers need about one token for four characters of English and fewer characters
/// for JSON, so this counts rather too many.
fn tokens(text: &str) -> usize {
    text.chars().count().div_ceil(3)
}

const CRATE: &str = r#"
    local crate = box("crate", {1, 0.6, 0.6, anchor = "bottom"})
    crate:faces("front"):tag("panel")
    for i = 1, 8 do
        cylinder("bolt" .. i, {r = 0.02, h = 0.02, at = {0.1 * i - 0.45, 0.61, 0}, parent = crate})
    end
    export("crate.glb")
"#;

#[test]
fn tool_definitions_are_small() {
    let directory = Directory::new("mcp-tools");
    let mut client = Client::start(directory.path());
    assert_eq!(client.greeting["serverInfo"]["name"], "clai");
    let instructions = client.greeting["instructions"].as_str().unwrap().to_owned();
    let list = client.request("tools/list", json!({}));
    let tools = list["tools"].as_array().unwrap();
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["run", "view", "inspect", "docs", "session"]);
    let used = tokens(&list["tools"].to_string()) + tokens(&instructions);
    println!("all tools: {used} tokens");
    assert!(used <= 1500, "{used} tokens");
}

/// It is a part of every conversation. What only some models need belongs into the topics of
/// `docs`.
#[test]
fn the_skill_is_small() {
    let used = tokens(include_str!("../../../skills/clai/SKILL.md"));
    println!("skill: {used} tokens");
    assert!(used <= 3000, "{used} tokens");
}

#[test]
fn an_agent_can_build_look_and_export() {
    let directory = Directory::new("mcp-build");
    let mut client = Client::start(directory.path());
    let reply = client.run(CRATE);
    assert_eq!(
        reply,
        "+ crate 8v 6f, closed\n+ bolt1 .. bolt8 (8x) 64v 34f, closed\nwrote crate.glb"
    );
    assert!(tokens(&reply) <= 100);
    assert!(directory.path().join("crate.glb").is_file());

    // The scene stays between calls
    let reply = client.call(
        "run",
        json!({"script": "get('bolt3'):delete()", "view": {"views": "front", "size": 200}}),
    );
    assert_eq!(reply.text(), "- bolt3");
    let (width, height) = reply.image_size();
    assert!((150..=300).contains(&width) && (100..=300).contains(&height));
    assert_eq!(client.run("local x = 1"), "ok, nothing changed");

    for arguments in [
        json!({}),
        json!({"mode": "tags", "focus": "crate:panel"}),
        json!({"mode": "wire", "focus": "bolt*", "only": true, "views": ["top", "-30,20"]}),
        json!({"mode": "normals", "focus": "bolt1", "size": 64, "views": ["persp"]}),
        json!({"section": "x=0.1", "views": "right"}),
    ] {
        let reply = client.call("view", arguments);
        assert!(!reply.is_error() && reply.content("text").is_empty());
        reply.image_size();
    }

    let error = client.error("view", json!({"mode": "uv"}));
    assert!(
        error.contains("no object has texture coordinates"),
        "{error}"
    );
    client.run("get('crate'):unwrap()");
    for mode in ["checker", "distortion", "uv"] {
        let reply = client.call("view", json!({"mode": mode, "size": 300}));
        assert!(!reply.is_error(), "{mode}");
        reply.image_size();
    }

    let text = client.text("inspect", json!({}));
    assert!(
        text.contains("\n  bolt1 .. bolt8 (7x) 64v 34f, closed"),
        "{text}"
    );
    let text = client.text("inspect", json!({"object": "crate"}));
    assert!(text.contains("panel 1"), "{text}");
    let text = client.text("docs", json!({"query": "basics"}));
    assert!(text.contains("Y is up"));
    // Agents carry it through the whole conversation
    let reference = client.text("docs", json!({}));
    assert!(reference.contains("\n  box(name, "));
    println!("reference: {} tokens", tokens(&reference));
    assert!(tokens(&reference) <= 4000);
}

#[test]
fn a_session_can_be_undone_and_saved() {
    let directory = Directory::new("mcp-session");
    let mut client = Client::start(directory.path());
    client.run(r#"box("a", 1)"#);
    client.session(json!({"action": "checkpoint", "name": "first"}));
    client.run(r#"box("b", 1)"#);
    client.run("print('no step')");
    assert_eq!(
        client.session(json!({"action": "undo"})),
        "undid 1, 1 left\n- b"
    );
    assert_eq!(
        client.session(json!({"action": "redo"})),
        "redid 1, 0 left\n+ b 8v 6f, closed"
    );
    assert_eq!(
        client.session(json!({"action": "restore", "name": "first"})),
        "restored 'first'\n- b"
    );
    client.session(json!({"action": "undo", "steps": 1}));
    let saved = client.session(json!({"action": "save", "path": "models/two.clai"}));
    assert!(saved.starts_with("saved models/two.clai, "), "{saved}");
    // Its own project may be replaced
    client.session(json!({"action": "save", "path": "models/two.clai"}));
    client.session(json!({"action": "new"}));
    assert_eq!(client.text("inspect", json!({})), "the scene is empty");
    client.session(json!({"action": "undo"}));
    let status = client.session(json!({"action": "status"}));
    let expected = "2 objects, 2 undo steps, 1 redo steps\ncheckpoints: first\nworking directory: ";
    assert!(status.starts_with(expected), "{status}");
    let name = directory.path().file_name().unwrap().to_str().unwrap();
    assert!(status.ends_with(name) && !status.contains('?'), "{status}");

    // Another session must not replace it by accident
    let mut other = Client::start(directory.path());
    let save = json!({"action": "save", "path": "models/two.clai"});
    let error = other.error("session", save.clone());
    assert!(error.contains("already exists"), "{error}");
    let text = other.session(json!({"action": "open", "path": "models/two.clai"}));
    assert!(text.starts_with("2 objects, 12f, 24 triangles"), "{text}");
    other.run("get('a'):delete()");
    other.session(save);
    let left = std::fs::read_dir(directory.path().join("models")).unwrap();
    assert_eq!(left.count(), 1, "temporary files are left");
}

#[test]
fn errors_help_the_agent() {
    let directory = Directory::new("mcp-errors");
    std::fs::write(directory.path().join("broken.clai"), "nothing").unwrap();
    let mut client = Client::start(directory.path());
    assert_eq!(
        client.error(
            "run",
            json!({"script": "print('first')\nbox('a', {sise = 1})"})
        ),
        "first\nscript:2: box: unknown option 'sise', did you mean 'size'?"
    );
    for (tool, arguments, expected) in [
        ("run", json!({}), "missing field `script`"),
        (
            "run",
            json!({"script": "", "vew": {}}),
            "unknown field `vew`",
        ),
        ("view", json!({}), "nothing to show"),
        ("view", json!({"views": ["above"]}), "unknown view 'above'"),
        ("view", json!({"focus": "a"}), "no object named 'a'"),
        ("view", json!({"focus": "a*"}), "no object matches 'a*'"),
        ("view", json!({"only": true}), "'only' needs 'focus'"),
        (
            "view",
            json!({"section": "front"}),
            "unknown section 'front', use x, y or z",
        ),
        ("inspect", json!({"object": "a"}), "no object named 'a'"),
        ("docs", json!({"query": "cube"}), "did you mean 'box'?"),
        ("session", json!({"action": "undo"}), "nothing to undo"),
        (
            "session",
            json!({"action": "close"}),
            "unknown variant `close`",
        ),
        ("session", json!({"action": "save"}), "'path' is missing"),
        (
            "session",
            json!({"action": "save", "path": "a.glb"}),
            "ends with .clai",
        ),
        (
            "session",
            json!({"action": "open", "path": "../a.clai"}),
            "'../a.clai'",
        ),
        (
            "session",
            json!({"action": "save", "path": "../a.clai"}),
            "outside",
        ),
        (
            "session",
            json!({"action": "open", "path": "broken.clai"}),
            "not a ClAI project",
        ),
        (
            "session",
            json!({"action": "restore", "name": "x"}),
            "none was set",
        ),
    ] {
        let error = client.error(tool, arguments);
        assert!(error.contains(expected), "{expected}: {error}");
    }
    // The script counts even if there is nothing to show
    let reply = client.call("run", json!({"script": "group('g', {})", "view": {}}));
    assert!(!reply.is_error());
    assert!(reply.text().starts_with("+ g group\nno image: "));

    client.send_request("tools/call", json!({"name": "sculpt", "arguments": {}}));
    let message = client.receive()["error"]["message"].take();
    assert_eq!(message, "there is no tool 'sculpt'");
}

#[test]
fn calls_keep_their_order() {
    let directory = Directory::new("mcp-order");
    let mut client = Client::start(directory.path());
    let ids: Vec<u64> = (0..20)
        .map(|i| {
            // Fails unless all earlier calls have finished
            let script = match i {
                0 => "box('n0', 1)".to_owned(),
                _ => format!("get('n{}'):duplicate('n{i}')", i - 1),
            };
            let params = json!({"name": "run", "arguments": {"script": script}});
            client.send_request("tools/call", params)
        })
        .collect();
    let mut finished = Vec::new();
    for _ in &ids {
        let reply = client.receive();
        assert_eq!(reply["result"]["isError"], false, "{reply}");
        finished.push(reply["id"].as_u64().unwrap());
    }
    finished.sort_unstable();
    assert_eq!(finished, ids);
}

#[test]
fn the_server_ends_with_the_connection() {
    let directory = Directory::new("mcp-end");
    let mut client = Client::start(directory.path());
    client.run(r#"box("a", 1)"#);
    client.end();
}

#[test]
fn a_model_can_be_compared() {
    let directory = Directory::new("mcp-compare");
    write_photo(&directory.path().join("photo.png"));
    std::fs::write(directory.path().join("text.png"), "nothing").unwrap();
    let mut client = Client::start(directory.path());

    // With an image of the real thing
    let reference = json!({"reference": "photo.png", "size": 200});
    let reply = client.call(
        "run",
        json!({"script": "box('a', {1, 1, 1})", "view": reference}),
    );
    let text = reply.text();
    assert!(
        text.starts_with("+ a 8v 6f, closed\nmatch 5")
            && text.contains("width/height 1.00 instead of 0.50, missing"),
        "{text}"
    );
    reply.image_size();
    client.run("get('a'):scale({0.5, 1, 1}) box('far', {1, 1, 1, at = {3, 0, 0}})");
    let text = client.text("view", json!({"reference": "photo.png", "focus": "a"}));
    assert!(
        text.starts_with("match 9") || text == "match 100 %",
        "{text}"
    );

    // With an earlier state
    client.session(json!({"action": "checkpoint", "name": "two"}));
    client.run("get('far'):delete()");
    for (before, expected) in [
        (json!(1), "- far"),
        (json!("1"), "- far"),
        (json!("two"), "- far"),
        (json!("3"), "+ a 8v 6f, closed"),
    ] {
        let reply = client.call("view", json!({"before": before, "size": 200}));
        assert_eq!(reply.text(), expected);
        let (width, height) = reply.image_size();
        assert!(width > height / 2);
    }
    let focused = json!({"before": "two", "focus": "far", "only": true});
    assert!(client.error("view", focused).contains("no object named"));
    client.session(json!({"action": "undo"}));
    client.run("box('new', 1)");
    let focused = json!({"before": 1, "focus": "new", "only": true});
    assert!(!client.call("view", focused).is_error());

    for (arguments, expected) in [
        (
            json!({"reference": "text.png"}),
            "'text.png': this is not a PNG",
        ),
        (json!({"reference": "../photo.png"}), "photo.png'"),
        (
            json!({"reference": "photo.png", "before": 1}),
            "either 'reference' or 'before'",
        ),
        (
            json!({"reference": "photo.png", "views": ["front", "top"]}),
            "with one view",
        ),
        (json!({"before": 50}), "earlier states are known"),
        (json!({"before": "three"}), "there is: two"),
    ] {
        let error = client.error("view", arguments);
        assert!(error.contains(expected), "{expected}: {error}");
    }
}

/// Needs a display. On Linux, run the tests with `xvfb-run` if there is none.
#[test]
fn the_preview_window_can_be_opened_again() {
    let directory = Directory::new("mcp-preview");
    let mut client = Client::start_with(directory.path(), |command| {
        command.arg("--preview");
    });
    let window = |client: &mut Client| {
        let status = client.session(json!({"action": "status"}));
        status.contains("preview window: open")
    };
    assert!(window(&mut client));
    for _ in 0..2 {
        client.run("box('a', 1) get('a'):delete() box('b', 1) get('b'):rename('c'):delete()");
        client.run("box('a', 1)");
        client.session(json!({"action": "preview_off"}));
        client.session(json!({"action": "undo"}));
        let reply = client.session(json!({"action": "preview_on"}));
        assert_eq!(reply, "the preview window is open");
        assert!(window(&mut client));
        // It is already open
        client.session(json!({"action": "preview_on"}));
    }
    // Images do not depend on the window
    let reply = client.call(
        "run",
        json!({"script": "box('d', 1)", "view": {"size": 64}}),
    );
    reply.image_size();
    client.end();
}

/// Other systems always have a display.
#[cfg(target_os = "linux")]
#[test]
fn the_server_works_without_a_display() {
    let directory = Directory::new("mcp-no-display");
    let mut client = Client::start_with(directory.path(), |command| {
        command.arg("--preview");
        for name in ["DISPLAY", "WAYLAND_DISPLAY", "WAYLAND_SOCKET"] {
            command.env_remove(name);
        }
    });
    for _ in 0..2 {
        let error = client.error("session", json!({"action": "preview_on"}));
        assert!(error.contains("no display"), "{error}");
    }
    assert_eq!(client.run("box('a', 1)"), "+ a 8v 6f, closed");
    client.end();
}
