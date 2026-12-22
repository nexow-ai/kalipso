//! Unit tests for `src/agents/ide.rs`. Compiled as its `tests` module through the `#[path]` there, so
//! they reach private items.

use super::*;
use std::sync::mpsc;

#[test]
fn the_handshake_answer_matches_rfc_6455() {
    let key = "dGhlIHNhbXBsZSBub25jZQ==";
    let accept = base64(&sha1(format!("{key}{WEBSOCKET_GUID}").as_bytes()));
    assert_eq!(accept, "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=");
    assert_eq!(base64(b"ab"), "YWI=");
    assert_eq!(base64(b"a"), "YQ==");
}

/// Connects like Claude does: the token from the lock file, masked frames.
pub(crate) fn connect(port: u16, token: &str) -> (TcpStream, String) {
    upgrade(
        port,
        &format!("x-claude-code-ide-authorization: {token}\r\n"),
    )
}

/// Asks to upgrade to a WebSocket with `headers` added. Returns the stream and the answer.
fn upgrade(port: u16, headers: &str) -> (TcpStream, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    write!(
        stream,
        "GET / HTTP/1.1\r\nHost: 127.0.0.1\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n{headers}\r\n"
    )
    .unwrap();
    let mut response = Vec::new();
    while !response.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        if stream.read(&mut byte).unwrap_or(0) == 0 {
            break;
        }
        response.push(byte[0]);
    }
    (stream, String::from_utf8_lossy(&response).into_owned())
}

pub(crate) fn send(stream: &mut TcpStream, message: Value) {
    let payload = message.to_string().into_bytes();
    let mask = [1, 2, 3, 4];
    let mut frame = vec![0x81, 0x80 | 126];
    frame.extend((payload.len() as u16).to_be_bytes());
    frame.extend(mask);
    frame.extend(payload.iter().enumerate().map(|(i, b)| b ^ mask[i % 4]));
    stream.write_all(&frame).unwrap();
}

pub(crate) fn receive(stream: &mut TcpStream) -> Value {
    let (_, opcode, payload) = read_frame(stream).unwrap();
    assert_eq!(opcode, 1);
    serde_json::from_slice(&payload).unwrap()
}

/// The port and token in the only lock file in `lock_dir`.
fn lock_info(lock_dir: &Path) -> (u16, String) {
    let lock = fs::read_dir(lock_dir)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let info: Value = serde_json::from_str(&fs::read_to_string(&lock).unwrap()).unwrap();
    let port = lock.file_stem().unwrap().to_str().unwrap().parse().unwrap();
    (port, info["authToken"].as_str().unwrap().to_owned())
}

/// Connects like Claude, to the only editor whose lock file is in `lock_dir`.
pub(crate) fn client(lock_dir: &Path) -> TcpStream {
    let (port, token) = lock_info(lock_dir);
    connect(port, &token).0
}

#[test]
fn claude_connects_with_the_token_and_tool_calls_reach_the_app() {
    let dir = crate::test_support::dir("ide");
    let mut exited = std::process::Command::new("true").spawn().unwrap();
    exited.wait().unwrap();
    let dead = |name| json!({"pid": exited.id(), "ideName": name}).to_string();
    fs::write(dir.join("1.lock"), dead("Kalipso")).unwrap();
    fs::write(dir.join("2.lock"), dead("VS Code")).unwrap();
    let (tx, rx) = mpsc::sync_channel(8);
    let ide = Ide::start(Path::new("/project"), &dir, tx).unwrap();
    assert!(!dir.join("1.lock").exists(), "a dead Kalipso's lock goes");
    assert!(dir.join("2.lock").exists(), "other editors' locks stay");
    fs::remove_file(dir.join("2.lock")).unwrap();
    let lock = dir.join(format!("{}.lock", ide.port));
    let left: Vec<PathBuf> = (fs::read_dir(&dir).unwrap())
        .map(|entry| entry.unwrap().path())
        .collect();
    let only_the_lock = std::slice::from_ref(&lock);
    assert_eq!(
        left, only_the_lock,
        "it's renamed into place, leaving nothing else"
    );
    let info: Value = serde_json::from_str(&fs::read_to_string(&lock).unwrap()).unwrap();
    assert_eq!(info["workspaceFolders"], json!(["/project"]));
    assert_eq!(info["transport"], "ws");
    use std::os::unix::fs::PermissionsExt;
    let mode = fs::metadata(&lock).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600, "only the user may read the token");
    let token = info["authToken"].as_str().unwrap();
    assert_eq!(token.len(), 32);

    let (_, refused) = connect(ide.port, "wrong-token-of-32-characters-xxx");
    assert!(refused.starts_with("HTTP/1.1 400"), "{refused}");

    let (mut stream, response) = connect(ide.port, token);
    assert!(
        response.contains("s3pPLMBiTxaQ9kYGzzhZRbK+xOo="),
        "{response}"
    );
    send(
        &mut stream,
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}}),
    );
    assert_eq!(
        receive(&mut stream)["result"]["protocolVersion"],
        PROTOCOL_VERSION
    );
    send(
        &mut stream,
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
    );
    send(
        &mut stream,
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
    );
    let tools = receive(&mut stream)["result"]["tools"].clone();
    assert!(
        tools
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["name"] == "openDiff")
    );

    let call = json!({"name": "getOpenEditors", "arguments": {}});
    send(
        &mut stream,
        json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": call}),
    );
    let Ok(Event::Ide {
        client,
        call: id,
        tool,
        ..
    }) = rx.recv_timeout(Duration::from_secs(5))
    else {
        panic!("the call should reach the app");
    };
    assert_eq!((tool.as_str(), &id), ("getOpenEditors", &json!(3)));
    ide.reply(client, id, texts(&["done"]));
    assert_eq!(receive(&mut stream)["result"]["content"][0]["text"], "done");

    ide.notify("selection_changed", json!({"text": "x"}));
    assert_eq!(receive(&mut stream)["method"], "selection_changed");

    drop(ide);
    assert!(!lock.exists(), "the lock file goes with the app");
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// A masked frame, as Claude sends them.
fn frame(fin: bool, opcode: u8, payload: &[u8]) -> Vec<u8> {
    let mask = [9, 8, 7, 6];
    let mut frame = vec![u8::from(fin) << 7 | opcode, 0x80 | 126];
    frame.extend((payload.len() as u16).to_be_bytes());
    frame.extend(mask);
    frame.extend(payload.iter().enumerate().map(|(i, b)| b ^ mask[i % 4]));
    frame
}

/// The next tool call that reaches the app.
fn next_call(rx: &mpsc::Receiver<Event>) -> (u64, Value, String, Value) {
    match rx.recv_timeout(Duration::from_secs(5)) {
        Ok(Event::Ide {
            client,
            call,
            tool,
            input,
        }) => (client, call, tool, input),
        _ => panic!("a tool call should reach the app"),
    }
}

#[test]
fn sha1_matches_the_published_digests() {
    assert_eq!(hex(&sha1(b"")), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
    assert_eq!(
        hex(&sha1(b"abc")),
        "a9993e364706816aba3e25717850c26c9cd0d89d"
    );
    assert_eq!(
        hex(&sha1(
            b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
        )),
        "84983e441c3bd26ebaae4aa1f95129e5e54670f1",
        "56 bytes, so the length spills into a second block"
    );
    assert_eq!(
        hex(&sha1(&vec![b'a'; 1_000_000])),
        "34aa973cd4c4daa4f61eeb2bdbad27316534016f",
        "a million bytes"
    );
}

#[test]
fn base64_matches_rfc_4648_at_every_padding() {
    for (bytes, text) in [
        (&b""[..], ""),
        (b"f", "Zg=="),
        (b"fo", "Zm8="),
        (b"foo", "Zm9v"),
        (b"foob", "Zm9vYg=="),
        (b"fooba", "Zm9vYmE="),
        (b"foobar", "Zm9vYmFy"),
        (&[0xfb, 0xff], "+/8="),
    ] {
        assert_eq!(base64(bytes), text, "{bytes:?}");
    }
}

#[test]
fn frames_use_the_shortest_length_that_fits_and_read_back_whole() {
    for (len, marker, head) in [
        (0, 0, 2),
        (125, 125, 2),
        (126, 126, 4),
        (65_535, 126, 4),
        (65_536, 127, 10),
    ] {
        let payload: Vec<u8> = (0..len).map(|i| i as u8).collect();
        let mut bytes = Vec::new();
        write_frame(&mut bytes, 0x1, &payload).unwrap();
        assert_eq!(bytes[0], 0x81, "a final text frame");
        assert_eq!(bytes[1], marker, "{len} bytes");
        assert_eq!(bytes.len(), head + len, "{len} bytes");
        let read = read_frame(&mut io::Cursor::new(bytes)).unwrap();
        assert_eq!(read, (true, 0x1, payload), "{len} bytes");
    }
}

#[test]
fn frames_are_unmasked_and_bad_ones_refused() {
    let unfinished = frame(false, 0x0, b"hello");
    assert_eq!(
        read_frame(&mut io::Cursor::new(unfinished)).unwrap(),
        (false, 0x0, b"hello".to_vec()),
        "a continuation, unmasked, with more to come"
    );
    let mut huge = vec![0x81, 127];
    huge.extend((MAX_MESSAGE_BYTES as u64 + 1).to_be_bytes());
    let err = read_frame(&mut io::Cursor::new(huge)).unwrap_err();
    assert_eq!(
        err.to_string(),
        "message too large",
        "refused before reading it"
    );
    let cut_short = read_frame(&mut io::Cursor::new(vec![0x81, 5, b'a'])).unwrap_err();
    assert_eq!(cut_short.kind(), io::ErrorKind::UnexpectedEof);
    let nothing = read_frame(&mut io::Cursor::new(Vec::new())).unwrap_err();
    assert_eq!(nothing.kind(), io::ErrorKind::UnexpectedEof);
}

#[test]
fn the_upgrade_needs_the_token_and_a_key() {
    let token = "t0k";
    let shake = |request: &str| handshake(&mut io::Cursor::new(request.as_bytes()), token);
    let key = |key: &str| Some((key.to_owned(), None));
    assert_eq!(
        shake(
            "GET / HTTP/1.1\r\nSec-WebSocket-Key: k\r\nSec-WebSocket-Protocol: mcp\r\nx-claude-code-ide-authorization: t0k\r\n\r\n"
        ),
        Some(("k".to_owned(), Some("mcp".to_owned()))),
        "with the subprotocol to echo"
    );
    assert_eq!(
        shake(
            "GET / HTTP/1.1\r\nSEC-WEBSOCKET-KEY:   k  \r\nX-Claude-Code-Ide-Authorization: t0k\r\n\r\n"
        ),
        key("k"),
        "header names in any case, values trimmed"
    );
    assert_eq!(
        shake("GET / HTTP/1.1\nSec-WebSocket-Key: k\nx-claude-code-ide-authorization: t0k\n\n"),
        key("k"),
        "bare line feeds too"
    );
    let refused = [
        (
            "wrong token",
            "Sec-WebSocket-Key: k\r\nx-claude-code-ide-authorization: t0x\r\n\r\n",
        ),
        (
            "a prefix of it",
            "Sec-WebSocket-Key: k\r\nx-claude-code-ide-authorization: t0\r\n\r\n",
        ),
        ("no token", "Sec-WebSocket-Key: k\r\n\r\n"),
        ("no key", "x-claude-code-ide-authorization: t0k\r\n\r\n"),
        (
            "the last token counts",
            "Sec-WebSocket-Key: k\r\nx-claude-code-ide-authorization: t0k\r\nx-claude-code-ide-authorization: no\r\n\r\n",
        ),
        (
            "no end of the headers",
            "Sec-WebSocket-Key: k\r\nx-claude-code-ide-authorization: t0k\r\n",
        ),
    ];
    for (why, headers) in refused {
        assert_eq!(
            shake(&format!("GET / HTTP/1.1\r\n{headers}")),
            None,
            "{why}"
        );
    }
    let padded = format!(
        "GET / HTTP/1.1\r\nX-Pad: {}\r\nSec-WebSocket-Key: k\r\nx-claude-code-ide-authorization: t0k\r\n\r\n",
        "a".repeat(20_000)
    );
    assert_eq!(shake(&padded), None, "headers past 16 KiB aren't read");
}

#[test]
fn tokens_compare_whole() {
    assert!(same("abc", "abc"));
    assert!(same("", ""));
    assert!(!same("abc", "abd"));
    assert!(!same("ab", "abc"), "a prefix isn't the token");
    assert!(!same("abc", "ab"));
    let (a, b) = (token().unwrap(), token().unwrap());
    assert_eq!(a.len(), 32);
    assert!(
        a.chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()),
        "{a}"
    );
    assert_ne!(a, b, "every editor gets its own");
}

#[test]
fn the_tool_list_names_every_tool_with_its_string_fields() {
    let tools = tools();
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        [
            "openFile",
            "openDiff",
            "getCurrentSelection",
            "getLatestSelection",
            "getOpenEditors",
            "getWorkspaceFolders",
            "getDiagnostics",
            "checkDocumentDirty",
            "saveDocument",
            "closeAllDiffTabs",
        ],
        "close_tab works but isn't listed"
    );
    assert!(
        tools
            .iter()
            .all(|t| !t["description"].as_str().unwrap().is_empty()),
        "every tool says what it does"
    );
    let fields = [
        "old_file_path",
        "new_file_path",
        "new_file_contents",
        "tab_name",
    ];
    let properties: serde_json::Map<String, Value> = (fields.iter())
        .map(|field| (field.to_string(), json!({"type": "string"})))
        .collect();
    assert_eq!(
        tools[1]["inputSchema"],
        json!({"type": "object", "properties": properties, "required": fields})
    );
    assert_eq!(
        tools[4]["inputSchema"],
        json!({"type": "object", "properties": {}, "required": []})
    );
    assert_eq!(
        texts(&["a", "b"]),
        json!({"content": [{"type": "text", "text": "a"}, {"type": "text", "text": "b"}]})
    );
    assert_eq!(texts(&[]), json!({"content": []}));
}

#[test]
fn only_dead_kalipsos_lock_files_are_removed() {
    let dir = crate::test_support::dir("ide-stale");
    let mut exited = std::process::Command::new("true").spawn().unwrap();
    exited.wait().unwrap();
    let lock = |name: &str, info: Value| fs::write(dir.join(name), info.to_string()).unwrap();
    lock(
        "dead.lock",
        json!({"ideName": "Kalipso", "pid": exited.id()}),
    );
    lock(
        "alive.lock",
        json!({"ideName": "Kalipso", "pid": std::process::id()}),
    );
    lock("init.lock", json!({"ideName": "Kalipso", "pid": 1}));
    lock("no-pid.lock", json!({"ideName": "Kalipso"}));
    lock(
        "text-pid.lock",
        json!({"ideName": "Kalipso", "pid": exited.id().to_string()}),
    );
    lock(
        "other.lock",
        json!({"ideName": "VS Code", "pid": exited.id()}),
    );
    fs::write(dir.join("garbage.lock"), "not json").unwrap();
    fs::create_dir(dir.join("folder")).unwrap();
    remove_stale(&dir);
    let mut left: Vec<String> = (fs::read_dir(&dir).unwrap())
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    left.sort();
    assert_eq!(
        left,
        [
            "alive.lock",
            "folder",
            "garbage.lock",
            "init.lock",
            "no-pid.lock",
            "other.lock",
            "text-pid.lock",
        ],
        "a running process, even one this user can't signal, and anything unclear, stays"
    );
    remove_stale(&dir.join("missing"));
}

#[test]
fn the_lock_folder_is_private_and_claude_gets_the_port() {
    use std::os::unix::fs::PermissionsExt;
    let dir = crate::test_support::dir("ide-private").join("claude/ide");
    let (tx, _rx) = mpsc::sync_channel(8);
    let ide = Ide::start(Path::new("/project"), &dir, tx).unwrap();
    let mode = fs::metadata(&dir).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700, "only the user may list the locks");
    assert_eq!(
        ide.env(),
        [
            ("CLAUDE_CODE_SSE_PORT".to_owned(), ide.port.to_string()),
            ("ENABLE_IDE_INTEGRATION".to_owned(), "true".to_owned()),
        ]
    );
    let lock = dir.join(format!("{}.lock", ide.port));
    let info: Value = serde_json::from_str(&fs::read_to_string(lock).unwrap()).unwrap();
    assert_eq!(
        info["pid"],
        std::process::id(),
        "so a later Kalipso can tell it's gone"
    );
    assert_eq!(info["ideName"], "Kalipso");
}

#[test]
fn the_upgrade_echoes_the_subprotocol_asked_for() {
    let dir = crate::test_support::dir("ide-protocol");
    let (tx, _rx) = mpsc::sync_channel(8);
    let _ide = Ide::start(Path::new("/project"), &dir, tx).unwrap();
    let (port, token) = lock_info(&dir);
    let auth = format!("x-claude-code-ide-authorization: {token}\r\n");
    let (_, asked) = upgrade(port, &format!("Sec-WebSocket-Protocol: mcp\r\n{auth}"));
    assert!(asked.starts_with("HTTP/1.1 101"), "{asked}");
    assert!(
        asked.contains("\r\nSec-WebSocket-Protocol: mcp\r\n"),
        "{asked}"
    );
    let (_, plain) = upgrade(port, &auth);
    assert!(plain.starts_with("HTTP/1.1 101"), "{plain}");
    assert!(!plain.contains("Sec-WebSocket-Protocol"), "{plain}");
    let (_, refused) = upgrade(port, "x-claude-code-ide-authorization: nope\r\n");
    assert!(refused.starts_with("HTTP/1.1 400"), "{refused}");
}

#[test]
fn answers_each_mcp_method_and_refuses_unknown_ones() {
    let dir = crate::test_support::dir("ide-methods");
    let (tx, rx) = mpsc::sync_channel(8);
    let ide = Ide::start(Path::new("/project"), &dir, tx).unwrap();
    let mut a = client(&dir);
    send(
        &mut a,
        json!({"jsonrpc": "2.0", "id": "a", "method": "initialize", "params": {}}),
    );
    assert_eq!(
        receive(&mut a),
        json!({"jsonrpc": "2.0", "id": "a", "result": {
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": {"tools": {"listChanged": true}},
            "serverInfo": {"name": "kalipso", "version": env!("CARGO_PKG_VERSION")},
        }}),
        "a string id comes back as it was"
    );
    send(
        &mut a,
        json!({"jsonrpc": "2.0", "id": 2, "method": "prompts/list"}),
    );
    assert_eq!(
        receive(&mut a),
        json!({"jsonrpc": "2.0", "id": 2, "result": {"prompts": []}})
    );
    // Neither of these is answered, so the next answer is the unknown method's.
    send(
        &mut a,
        json!({"jsonrpc": "2.0", "method": "notifications/cancelled"}),
    );
    a.write_all(&frame(true, 0x1, b"not json")).unwrap();
    send(
        &mut a,
        json!({"jsonrpc": "2.0", "id": 3, "method": "resources/list"}),
    );
    let not_found = |id| json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "Method not found"}});
    assert_eq!(receive(&mut a), not_found(3));
    send(&mut a, json!({"jsonrpc": "2.0", "id": 4}));
    assert_eq!(
        receive(&mut a),
        not_found(4),
        "no method is no known method"
    );

    let split = json!({"jsonrpc": "2.0", "id": 5, "method": "prompts/list"}).to_string();
    let (head, tail) = split.as_bytes().split_at(10);
    a.write_all(&frame(false, 0x1, head)).unwrap();
    a.write_all(&frame(true, 0x0, tail)).unwrap();
    assert_eq!(receive(&mut a)["id"], 5, "a message in two frames is one");
    let binary = json!({"jsonrpc": "2.0", "id": 6, "method": "prompts/list"}).to_string();
    a.write_all(&frame(true, 0x2, binary.as_bytes())).unwrap();
    assert_eq!(receive(&mut a)["id"], 6, "binary frames count too");
    a.write_all(&frame(true, 0x9, b"hi")).unwrap();
    assert_eq!(
        read_frame(&mut a).unwrap(),
        (true, 0xA, b"hi".to_vec()),
        "a ping gets its pong"
    );

    send(
        &mut a,
        json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call"}),
    );
    let (client_a, call, tool, input) = next_call(&rx);
    assert_eq!(
        (call.clone(), tool.as_str(), input),
        (json!(7), "", Value::Null),
        "a call without params still reaches the app"
    );
    ide.reply_error(client_a, call, -32000, "no such file");
    assert_eq!(
        receive(&mut a),
        json!({"jsonrpc": "2.0", "id": 7, "error": {"code": -32000, "message": "no such file"}})
    );

    let mut b = client(&dir);
    send(
        &mut b,
        json!({"jsonrpc": "2.0", "id": 1, "method": "prompts/list"}),
    );
    receive(&mut b); // Once answered, it's among the clients.
    ide.notify("at_mentioned", json!({"filePath": "/project/a.rs"}));
    for stream in [&mut a, &mut b] {
        let note = receive(stream);
        assert_eq!(
            note,
            json!({"jsonrpc": "2.0", "method": "at_mentioned", "params": {"filePath": "/project/a.rs"}}),
            "every Claude hears it"
        );
    }

    a.write_all(&frame(true, 0x8, b"")).unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    let gone = loop {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(Event::IdeGone(client)) => break Some(client),
            _ if std::time::Instant::now() > deadline => break None,
            _ => {}
        }
    };
    assert_eq!(gone, Some(client_a), "a close frame ends that Claude only");
    ide.notify("selection_changed", json!({}));
    assert_eq!(receive(&mut b)["method"], "selection_changed");
    assert!(
        read_frame(&mut a).is_err(),
        "the closed one hears nothing more"
    );
}
