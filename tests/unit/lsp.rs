//! Unit tests for `src/project/lsp.rs`. Compiled as its `tests` module through the `#[path]` there, so
//! they reach private items.

use super::*;

#[test]
fn uris_round_trip_with_spaces_and_unicode() {
    let path = Path::new("/tmp/no such dir/kalipso é 日本/a b.rs");
    let uri = path_to_uri(path);
    assert_eq!(
        uri,
        "file:///tmp/no%20such%20dir/kalipso%20%C3%A9%20%E6%97%A5%E6%9C%AC/a%20b.rs"
    );
    assert_eq!(uri_to_path(&uri).unwrap(), path);
    assert_eq!(
        uri_to_path("file:///tmp/nope/a%2eb.rs").unwrap(),
        Path::new("/tmp/nope/a.b.rs"),
        "lowercase and needless escapes"
    );
    assert_eq!(
        uri_to_path("file:///tmp/nope/100%").unwrap(),
        Path::new("/tmp/nope/100%"),
        "a stray % is left alone"
    );
    assert_eq!(uri_to_path("https://example.com/a.rs"), None);
}

#[test]
fn columns_convert_between_bytes_and_each_encoding() {
    let line = "é😀x"; // Bytes: 2 + 4 + 1. UTF-16 units: 1 + 2 + 1.
    assert_eq!(to_server_column(line, 2, false), 1);
    assert_eq!(to_server_column(line, 6, false), 3);
    assert_eq!(to_server_column(line, 6, true), 6);
    assert_eq!(to_byte_column(line, 1, false), 2);
    assert_eq!(to_byte_column(line, 3, false), 6);
    assert_eq!(
        to_byte_column(line, 2, false),
        6,
        "inside a surrogate pair moves past it, not into it"
    );
    assert_eq!(
        to_byte_column(line, 99, false),
        line.len(),
        "past the end stops at the end"
    );
    assert_eq!(to_byte_column(line, 6, true), 6);
    assert_eq!(
        to_byte_column(line, 3, true),
        2,
        "inside a character moves back to its start"
    );
    assert_eq!(to_byte_column(line, 99, true), line.len());
}

#[test]
fn definition_responses_are_understood_in_every_shape() {
    let location = json!({"uri": "file:///nope/a.rs", "range": {"start": {"line": 3, "character": 7}, "end": {"line": 3, "character": 9}}});
    let expected = Some((PathBuf::from("/nope/a.rs"), 3, 7));
    assert_eq!(first_location(&location), expected);
    assert_eq!(
        first_location(&json!([location, {"uri": "file:///other"}])),
        expected
    );
    let link = json!([{
        "targetUri": "file:///nope/a.rs",
        "targetRange": {"start": {"line": 0, "character": 0}},
        "targetSelectionRange": {"start": {"line": 3, "character": 7}},
    }]);
    assert_eq!(
        first_location(&link),
        expected,
        "the name's position, not the whole item"
    );
    assert_eq!(first_location(&json!(null)), None);
    assert_eq!(first_location(&json!([])), None);
    assert_eq!(
        first_location(&json!({"uri": 5})),
        None,
        "malformed answers are ignored"
    );
}

#[test]
fn diagnostics_are_sorted_and_keep_only_the_first_line_of_a_message() {
    let params = json!({"uri": "file:///nope/a.rs", "diagnostics": [
        {"range": {"start": {"line": 9, "character": 0}}, "severity": 2, "message": "later"},
        {"range": {"start": {"line": 1, "character": 0}}, "message": "first\nmore detail"},
        {"range": {}, "message": "no position"},
    ]});
    let Some(LspEvent::Diagnostics { path, diagnostics }) = parse_diagnostics(&params) else {
        panic!()
    };
    assert_eq!(path, Path::new("/nope/a.rs"));
    assert_eq!(
        diagnostics,
        [
            Diagnostic {
                line: 1,
                severity: 1,
                message: "first".to_owned()
            },
            Diagnostic {
                line: 9,
                severity: 2,
                message: "later".to_owned()
            },
        ]
    );
}

fn frames(input: &[u8]) -> Vec<Value> {
    let mut seen = Vec::new();
    read_frames(input, |message| {
        seen.push(message);
        true
    });
    seen
}

#[test]
fn frames_are_parsed_and_bad_streams_stop_cleanly() {
    let body = r#"{"a":1}"#;
    let good = format!(
        "Content-Length: {}\r\nContent-Type: x\r\n\r\n{body}content-length:{}\r\n\r\n{body}",
        body.len(),
        body.len()
    );
    assert_eq!(
        frames(good.as_bytes()).len(),
        2,
        "two messages, either header case"
    );
    assert!(
        frames(b"Content-Length: 99\r\n\r\nshort").is_empty(),
        "a truncated body yields nothing"
    );
    assert!(
        frames(b"X-Other: 1\r\n\r\n{}").is_empty(),
        "no length means stop"
    );
    let huge = format!("Content-Length: {}\r\n\r\n", MAX_MESSAGE_BYTES + 1);
    assert!(
        frames(huge.as_bytes()).is_empty(),
        "an absurd length isn't allocated"
    );
    let bad_json = "Content-Length: 3\r\n\r\nnopContent-Length: 2\r\n\r\n{}";
    assert_eq!(
        frames(bad_json.as_bytes()).len(),
        1,
        "one unparseable message doesn't end the stream"
    );
}

#[test]
fn server_lookup_goes_by_extension() {
    assert_eq!(server_names_for(Path::new("a.rs")), ["rust-analyzer"]);
    assert_eq!(server_names_for(Path::new("a.py")), ["pyright", "pylsp"]);
    assert!(server_names_for(Path::new("a.txt")).is_empty());
    assert!(server_names_for(Path::new("Makefile")).is_empty());
}

#[test]
fn the_language_servers_page_names_every_server_and_its_files() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/docs/language-servers.md");
    let page = fs::read_to_string(path).unwrap();
    for spec in &SERVERS {
        let program = format!("`{}`", spec.command[0]);
        assert!(page.contains(&program), "{path} lacks {program}");
        for (extension, _) in spec.languages {
            let files = format!("`.{extension}`");
            assert!(page.contains(&files), "{path} lacks {files}");
        }
    }
}

#[test]
fn uris_escape_reserved_characters_and_resolve_links() {
    use std::os::unix::ffi::OsStrExt;
    let odd = Path::new("/a/#b?c%d&e+f");
    let uri = path_to_uri(odd);
    assert_eq!(uri, "file:///a/%23b%3Fc%25d%26e%2Bf");
    assert_eq!(uri_to_path(&uri).unwrap(), odd);
    assert_eq!(uri_to_path("file:///a/%41").unwrap(), Path::new("/a/A"));
    assert_eq!(
        uri_to_path("file:///a/%zz").unwrap(),
        Path::new("/a/%zz"),
        "an escape that isn't hex stays as it is"
    );
    let raw = Path::new(std::ffi::OsStr::from_bytes(b"/a/\xff.rs"));
    assert_eq!(path_to_uri(raw), "file:///a/%FF.rs");
    assert_eq!(
        uri_to_path("file:///a/%FF.rs").unwrap(),
        raw,
        "bytes that aren't UTF-8"
    );

    let dir = crate::test_support::dir("lsp-uri-link");
    let real = dir.join("real.rs");
    fs::write(&real, "").unwrap();
    std::os::unix::fs::symlink(&real, dir.join("link.rs")).unwrap();
    assert_eq!(
        uri_to_path(&path_to_uri(&dir.join("link.rs"))).unwrap(),
        real,
        "a link the server names is the file the editor has open"
    );
}

#[test]
fn columns_at_the_edges_of_a_line() {
    assert_eq!(to_server_column("", 0, false), 0);
    assert_eq!(to_server_column("abc", 3, false), 3);
    assert_eq!(to_byte_column("", 5, false), 0);
    assert_eq!(to_byte_column("", 5, true), 0);
    assert_eq!(to_byte_column("abc", 0, false), 0);
    assert_eq!(
        to_byte_column("日本", 1, false),
        3,
        "one unit, one three-byte character"
    );
}

#[test]
fn diagnostics_need_a_file_and_a_list_and_ties_sort_by_severity() {
    assert!(parse_diagnostics(&json!({"diagnostics": []})).is_none());
    assert!(parse_diagnostics(&json!({"uri": "file:///nope/a.rs"})).is_none());
    assert!(parse_diagnostics(&json!({"uri": "http://x/a.rs", "diagnostics": []})).is_none());
    let Some(LspEvent::Diagnostics { diagnostics, .. }) =
        parse_diagnostics(&json!({"uri": "file:///nope/a.rs", "diagnostics": []}))
    else {
        panic!("an empty list clears the file's problems")
    };
    assert!(diagnostics.is_empty());

    let params = json!({"uri": "file:///nope/a.rs", "diagnostics": [
        {"range": {"start": {"line": 2}}, "severity": 4, "message": "hint"},
        {"range": {"start": {"line": 2}}, "severity": 1, "message": "error"},
        {"range": {"start": {"line": 2}}, "severity": 1},
        {"range": {"start": {"line": 0}}, "severity": 2, "message": ""},
    ]});
    let Some(LspEvent::Diagnostics { diagnostics, .. }) = parse_diagnostics(&params) else {
        panic!()
    };
    let found: Vec<(usize, u8, &str)> = (diagnostics.iter())
        .map(|d| (d.line, d.severity, d.message.as_str()))
        .collect();
    assert_eq!(
        found,
        [(0, 2, ""), (2, 1, "error"), (2, 4, "hint")],
        "one without a message is dropped"
    );
}

/// Gives its bytes one at a time, as a slow pipe might.
struct Trickle<'a>(&'a [u8]);

impl Read for Trickle<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match (self.0.split_first(), buf.first_mut()) {
            (Some((byte, rest)), Some(slot)) => {
                *slot = *byte;
                self.0 = rest;
                Ok(1)
            }
            _ => Ok(0),
        }
    }
}

#[test]
fn frames_survive_reads_of_one_byte_at_a_time() {
    let stream = b"Content-Length: 7\r\n\r\n{\"a\":1}Content-Length: 7\r\n\r\n{\"b\":2}";
    let mut seen = Vec::new();
    read_frames(
        BufReader::with_capacity(1, Trickle(&stream[..])),
        |message| {
            seen.push(message);
            true
        },
    );
    assert_eq!(seen, [json!({"a": 1}), json!({"b": 2})]);
}

#[test]
fn frames_take_bare_newlines_and_padded_lengths_and_count_bytes() {
    assert_eq!(
        frames("Content-Length:   10  \n\n{\"a\":\"é\"}".as_bytes()),
        [json!({"a": "é"})],
        "10 bytes, though only 9 characters"
    );
    assert!(frames(b"Content-Length: abc\r\n\r\n{}").is_empty());
    assert!(
        frames(b"Content-Length: 2\r\n\xff\r\n\r\n{}").is_empty(),
        "a header that isn't text ends the stream"
    );
    let three = "Content-Length: 2\r\n\r\n{}".repeat(3);
    let mut count = 0;
    read_frames(three.as_bytes(), |_| {
        count += 1;
        false
    });
    assert_eq!(count, 1, "the handler can stop it");
}

/// A client whose writes land in the receiver, around a program that has already ended.
fn client() -> (Client, mpsc::Receiver<Vec<u8>>) {
    let (input, written) = mpsc::channel();
    let child = Command::new("true").process_group(0).spawn().unwrap();
    let client = Client {
        input,
        child,
        next_id: 1,
        pending: HashMap::new(),
        ready: false,
        queued: Vec::new(),
        utf8: false,
        open: HashMap::new(),
        working_on: HashMap::new(),
    };
    (client, written)
}

/// What the client wrote so far, message by message.
fn sent(written: &mpsc::Receiver<Vec<u8>>) -> Vec<Value> {
    let bytes: Vec<u8> = written.try_iter().flatten().collect();
    frames(&bytes)
}

#[test]
fn messages_are_framed_with_their_length_in_bytes() {
    let (client, written) = client();
    client.write(&json!({"a": "é"}));
    assert_eq!(
        written.try_recv().unwrap(),
        "Content-Length: 10\r\n\r\n{\"a\":\"é\"}".as_bytes()
    );
}

#[test]
fn server_requests_get_an_answer_at_once_with_one_entry_per_configuration_item() {
    let (mut client, written) = client();
    let request = json!({"jsonrpc": "2.0", "id": 900, "method": "workspace/configuration",
        "params": {"items": [{"section": "a"}, {"section": "b"}]}});
    assert!(matches!(client.on_message(request), LspEvent::None));
    let other = json!({"id": "abc", "method": "client/registerCapability", "params": {}});
    assert!(matches!(client.on_message(other), LspEvent::None));
    let empty = json!({"id": 3, "method": "workspace/configuration", "params": {}});
    client.on_message(empty);
    assert_eq!(
        sent(&written),
        [
            json!({"jsonrpc": "2.0", "id": 900, "result": [null, null]}),
            json!({"jsonrpc": "2.0", "id": "abc", "result": null}),
            json!({"jsonrpc": "2.0", "id": 3, "result": []}),
        ],
        "even before the handshake is done"
    );
}

#[test]
fn messages_wait_for_the_handshake_then_go_out_in_order() {
    let (mut client, written) = client();
    client.pending.insert(0, Pending::Initialize);
    client.notify("textDocument/didOpen", json!({"n": 1}));
    client.notify("textDocument/didChange", json!({"n": 2}));
    assert!(
        sent(&written).is_empty(),
        "nothing before the server is ready"
    );

    let ready = json!({"id": 0, "result": {"capabilities": {"positionEncoding": "utf-8"}}});
    assert!(matches!(client.on_message(ready), LspEvent::None));
    assert!(client.ready && client.utf8);
    let note =
        |method: &str, params: Value| json!({"jsonrpc": "2.0", "method": method, "params": params});
    assert_eq!(
        sent(&written),
        [
            note("initialized", json!({})),
            note("textDocument/didOpen", json!({"n": 1})),
            note("textDocument/didChange", json!({"n": 2})),
        ]
    );
    client.notify("textDocument/didSave", json!({}));
    assert_eq!(sent(&written).len(), 1, "now straight out");

    let (mut plain, _) = self::client();
    plain.pending.insert(0, Pending::Initialize);
    plain.on_message(json!({"id": 0, "result": {"capabilities": {}}}));
    assert!(
        plain.ready && !plain.utf8,
        "UTF-16 unless the server says otherwise"
    );
}

#[test]
fn a_server_that_refuses_to_start_says_why() {
    let (mut client, written) = client();
    client.pending.insert(0, Pending::Initialize);
    client.notify("textDocument/didOpen", json!({}));
    let refused = json!({"id": 0, "error": {"code": -32603, "message": "no workspace"}});
    let LspEvent::Problem(problem) = client.on_message(refused) else {
        panic!("expected a problem")
    };
    assert_eq!(problem, "it refused to start: no workspace");
    assert!(!client.ready);
    assert!(
        sent(&written).is_empty(),
        "nothing goes to a server that refused"
    );
}

#[test]
fn definition_answers_carry_the_encoding_and_what_the_server_is_still_doing() {
    let (mut client, _written) = client();
    let ask = |client: &mut Client, id: i64, answer: Value| {
        client.pending.insert(id, Pending::Definition);
        let mut message = json!({"jsonrpc": "2.0", "id": id});
        message
            .as_object_mut()
            .unwrap()
            .extend(answer.as_object().unwrap().clone());
        client.on_message(message)
    };
    let found = json!({"result": {"uri": "file:///nope/a.rs", "range": {"start": {"line": 2, "character": 4}}}});
    let LspEvent::Definition {
        path,
        line,
        character,
        utf8,
    } = ask(&mut client, 1, found.clone())
    else {
        panic!("expected a definition")
    };
    assert_eq!(
        (path, line, character, utf8),
        (PathBuf::from("/nope/a.rs"), 2, 4, false)
    );
    client.utf8 = true;
    assert!(matches!(
        ask(&mut client, 2, found),
        LspEvent::Definition { utf8: true, .. }
    ));

    let progress = |kind: Value| json!({"jsonrpc": "2.0", "method": "$/progress", "params": {"token": 7, "value": kind}});
    client.on_message(progress(json!({"kind": "begin", "title": "Indexing"})));
    let LspEvent::NoDefinition(working) = ask(&mut client, 3, json!({"result": null})) else {
        panic!("expected nothing found")
    };
    assert_eq!(working.as_deref(), Some("Indexing"));
    client.on_message(progress(json!({"kind": "report", "message": "50%"})));
    client.on_message(progress(json!({"kind": "end"})));
    assert!(matches!(
        ask(&mut client, 4, json!({"result": []})),
        LspEvent::NoDefinition(None)
    ));
    client.on_message(progress(json!({"kind": "begin"})));
    assert!(
        matches!(ask(&mut client, 5, json!({"result": null})), LspEvent::NoDefinition(Some(text)) if text == "working"),
        "work without a title"
    );

    let LspEvent::Problem(problem) = ask(
        &mut client,
        6,
        json!({"error": {"message": "bad position"}}),
    ) else {
        panic!("expected a problem")
    };
    assert_eq!(problem, "bad position");
}

#[test]
fn stale_answers_and_unknown_messages_are_ignored() {
    let (mut client, written) = client();
    let answer = json!({"id": 42, "result": {"uri": "file:///nope/a.rs", "range": {"start": {"line": 0, "character": 0}}}});
    assert!(
        matches!(client.on_message(answer), LspEvent::None),
        "an answer nobody waits for"
    );
    assert!(matches!(
        client.on_message(json!({"jsonrpc": "2.0"})),
        LspEvent::None
    ));
    let unknown =
        json!({"jsonrpc": "2.0", "method": "window/logMessage", "params": {"message": "hi"}});
    assert!(matches!(client.on_message(unknown), LspEvent::None));
    let broken = json!({"method": "textDocument/publishDiagnostics", "params": {"uri": 5}});
    assert!(matches!(client.on_message(broken), LspEvent::None));
    let good = json!({"method": "textDocument/publishDiagnostics", "params": {"uri": "file:///nope/a.rs", "diagnostics": []}});
    assert!(matches!(
        client.on_message(good),
        LspEvent::Diagnostics { .. }
    ));
    assert!(sent(&written).is_empty(), "notifications get no answer");
}

/// Servers for a fresh project, with settings of its own.
fn rig(name: &str) -> (Servers, mpsc::Receiver<Event>, PathBuf) {
    let dir = crate::test_support::dir(&format!("lsp-{name}"));
    let (tx, rx) = mpsc::sync_channel(256);
    let servers = Servers::with_config(dir.clone(), tx, dir.join("config.json"));
    (servers, rx, dir)
}

#[test]
fn documents_open_once_then_send_only_their_changes_saves_and_closes() {
    use crate::panes::editor::{Editor, Proposal};
    let (mut servers, _rx, dir) = rig("sync");
    let (mut fake, written) = client();
    fake.ready = true;
    servers.clients.insert(0, fake);
    let code = dir.join("a.rs");
    fs::write(&code, "fn a() {}\n").unwrap();
    fs::write(dir.join("b.py"), "x = 1\n").unwrap();
    let mut editor = Editor::default();
    editor.open(&code).unwrap();
    editor.open(&dir.join("b.py")).unwrap();
    editor.new_untitled();
    let proposal = Proposal {
        client: 0,
        tab: "t".into(),
        call: json!(null),
    };
    editor.open_proposal(proposal, &dir.join("c.rs"), "old\n", "new\n");

    let uri = path_to_uri(&code);
    let note =
        |method: &str, params: Value| json!({"jsonrpc": "2.0", "method": method, "params": params});
    let opened = note(
        "textDocument/didOpen",
        json!({"textDocument": {"uri": uri, "languageId": "rust", "version": 1, "text": "fn a() {}\n"}}),
    );
    servers.sync(&editor.docs);
    assert_eq!(
        sent(&written),
        [opened],
        "only the Rust file on disk: not Python, untitled or proposed ones"
    );
    servers.sync(&editor.docs);
    assert!(sent(&written).is_empty(), "nothing new");

    editor.docs[0].buf.replace_all("fn b() {}\n");
    servers.sync(&editor.docs);
    let changed = |version: i64, text: &str| {
        note(
            "textDocument/didChange",
            json!({"textDocument": {"uri": uri, "version": version}, "contentChanges": [{"text": text}]}),
        )
    };
    let saved = note(
        "textDocument/didSave",
        json!({"textDocument": {"uri": uri}}),
    );
    assert_eq!(
        sent(&written),
        [changed(2, "fn b() {}\n")],
        "the whole text"
    );
    editor.docs[0].saves += 1;
    servers.sync(&editor.docs);
    assert_eq!(sent(&written), std::slice::from_ref(&saved));
    editor.docs[0].buf.replace_all("fn c() {}\n");
    editor.docs[0].saves += 1;
    servers.sync(&editor.docs);
    assert_eq!(sent(&written), [changed(3, "fn c() {}\n"), saved]);

    let kept = editor.docs.remove(0);
    servers.sync(&editor.docs);
    assert_eq!(
        sent(&written),
        [note(
            "textDocument/didClose",
            json!({"textDocument": {"uri": uri}})
        )]
    );
    assert!(servers.clients[&0].open.is_empty());
    editor.docs.insert(0, kept);
    servers.sync(&editor.docs);
    let reopened = sent(&written);
    assert_eq!(
        reopened[0]["params"]["textDocument"]["version"], 1,
        "a fresh start"
    );
    assert_eq!(reopened[0]["params"]["textDocument"]["text"], "fn c() {}\n");
}

#[test]
fn definition_requests_convert_the_cursor_column_and_keep_only_the_newest() {
    use crate::panes::editor::{Editor, Pos};
    let (mut servers, _rx, dir) = rig("definition-request");
    let (mut fake, written) = client();
    fake.ready = true;
    servers.clients.insert(0, fake);
    let code = dir.join("a.rs");
    fs::write(&code, "let s = \"😀\"; target();\n").unwrap();
    let mut editor = Editor::default();
    editor.open(&code).unwrap();
    // Bytes before `target`: 9 + 4 + 3. UTF-16 units: 9 + 2 + 3.
    editor.docs[0]
        .buf
        .set_cursor(Pos { line: 0, col: 16 }, false);

    servers.definition(0, &editor.docs[0]);
    let request = |id: i64, character: usize| {
        json!({"jsonrpc": "2.0", "id": id, "method": "textDocument/definition", "params": {
            "textDocument": {"uri": path_to_uri(&code)},
            "position": {"line": 0, "character": character},
        }})
    };
    assert_eq!(sent(&written), [request(1, 14)]);
    servers.clients.get_mut(&0).unwrap().utf8 = true;
    servers.definition(0, &editor.docs[0]);
    assert_eq!(
        sent(&written),
        [request(2, 16)],
        "a server that counts bytes"
    );
    let pending: Vec<&i64> = servers.clients[&0].pending.keys().collect();
    assert_eq!(pending, [&2], "the first request is forgotten");

    servers.definition(3, &editor.docs[0]);
    editor.new_untitled();
    servers.definition(0, &editor.docs[1]);
    assert!(
        sent(&written).is_empty(),
        "no server, or no file to ask about"
    );
    assert!(matches!(
        servers.on_message(3, json!({"id": 1})),
        LspEvent::None
    ));
}

#[test]
fn settings_that_are_missing_broken_or_not_an_object_start_empty() {
    let dir = crate::test_support::dir("lsp-config-shapes");
    let (tx, _rx) = mpsc::sync_channel(1);
    for (name, text) in [
        ("missing", None),
        ("broken", Some("{")),
        ("array", Some("[1]")),
        ("string", Some("\"x\"")),
    ] {
        let path = dir.join(format!("{name}.json"));
        if let Some(text) = text {
            fs::write(&path, text).unwrap();
        }
        let servers = Servers::with_config(dir.clone(), tx.clone(), path);
        assert_eq!(servers.config, json!({}), "{name}");
    }
    let path = dir.join("kept.json");
    fs::write(&path, r#"{"pane": 3}"#).unwrap();
    let servers = Servers::with_config(dir.clone(), tx, path);
    assert_eq!(servers.config, json!({"pane": 3}));
}

#[test]
fn trusting_a_server_is_saved_per_project_and_mends_a_bad_record() {
    let dir = crate::test_support::dir("lsp-trust");
    let config = dir.join("nested/folder/config.json");
    let project = dir.join("project");
    let (tx, _rx) = mpsc::sync_channel(1);
    let mut servers = Servers::with_config(project.clone(), tx.clone(), config.clone());
    servers.config = json!({"trusted_servers": "broken", "pane": 3});
    assert!(!servers.trusts("gopls"));
    servers.trust("gopls").unwrap();
    servers.trust("clangd").unwrap();
    let key = project.to_string_lossy().into_owned();
    let text = fs::read_to_string(&config).unwrap();
    assert!(
        text.starts_with("{\n  \""),
        "pretty, for people to read: {text}"
    );
    let saved: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(
        saved,
        json!({"trusted_servers": {key.clone(): ["gopls", "clangd"]}, "pane": 3}),
        "other settings are kept"
    );

    let again = Servers::with_config(project.clone(), tx.clone(), config.clone());
    assert!(again.trusts("gopls") && again.trusts("clangd") && !again.trusts("pylsp"));
    let other = Servers::with_config(dir.join("other"), tx, config);
    assert!(!other.trusts("gopls"), "another project asks again");

    servers.config["trusted_servers"][&key] = json!("x");
    servers.trust("pylsp").unwrap();
    assert_eq!(servers.config["trusted_servers"][&key], json!(["pylsp"]));
}

#[test]
fn files_go_to_the_first_known_server_for_their_language() {
    let (mut servers, _rx, _dir) = rig("index");
    servers.command_override = Some(vec!["true".to_owned()]);
    for (file, index) in [
        ("src/main.rs", Some(0)),
        ("a.py", Some(1)),
        ("a.tsx", Some(3)),
        ("a.go", Some(4)),
        ("a.hpp", Some(5)),
        ("a.txt", None),
        ("A.RS", None),
        (".rs", None),
    ] {
        assert_eq!(servers.index_for(Path::new(file)), index, "{file}");
    }
    assert_eq!(
        server_names_for(Path::new("a.jsx")),
        ["typescript-language-server"]
    );
    assert_eq!(server_names_for(Path::new("a.h")), ["clangd"]);
    let spec = |command: &'static [&'static str]| Spec {
        name: "test",
        command,
        languages: RUST,
    };
    assert!(spec(&["sh"]).is_installed());
    assert!(!spec(&["kalipso-no-such-server"]).is_installed());
}

const MOCK: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/mock_lsp.py");

/// Servers whose every server is the fake one, logging what it hears.
fn mock(name: &str) -> (Servers, mpsc::Receiver<Event>, PathBuf, PathBuf) {
    let (mut servers, rx, dir) = rig(name);
    let log = dir.join("server.log");
    let command = format!("MOCK_LSP_LOG='{}' exec python3 '{MOCK}'", log.display());
    servers.command_override = Some(vec!["sh".to_owned(), "-c".to_owned(), command]);
    (servers, rx, dir, log)
}

/// Hands the servers what they say until an answer is `wanted`.
fn answer(
    servers: &mut Servers,
    rx: &mpsc::Receiver<Event>,
    wanted: impl Fn(&LspEvent) -> bool,
) -> LspEvent {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while std::time::Instant::now() < deadline {
        match rx.recv_timeout(std::time::Duration::from_millis(50)) {
            Ok(Event::Lsp { server, message }) => {
                let event = servers.on_message(server, message);
                if wanted(&event) {
                    return event;
                }
            }
            Ok(Event::LspExit { reason, .. }) => panic!("the server stopped: {reason}"),
            _ => {}
        }
    }
    panic!("no answer in time")
}

/// Hands the servers what they say until one stops, and gives its number and reason.
fn exit(servers: &mut Servers, rx: &mpsc::Receiver<Event>) -> (usize, String) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while std::time::Instant::now() < deadline {
        match rx.recv_timeout(std::time::Duration::from_millis(50)) {
            Ok(Event::Lsp { server, message }) => {
                servers.on_message(server, message);
            }
            Ok(Event::LspExit { server, reason }) => return (server, reason),
            _ => {}
        }
    }
    panic!("the server didn't stop in time")
}

fn problems(event: LspEvent) -> Vec<(usize, u8, String)> {
    let LspEvent::Diagnostics { diagnostics, .. } = event else {
        panic!("expected diagnostics")
    };
    (diagnostics.into_iter())
        .map(|d| (d.line, d.severity, d.message))
        .collect()
}

fn logged(log: &Path) -> Vec<Value> {
    (fs::read_to_string(log).unwrap_or_default().lines())
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

#[test]
fn a_real_server_hears_the_handshake_first_then_each_change_in_order() {
    use crate::panes::editor::Editor;
    let (mut servers, rx, dir, log) = mock("handshake");
    let path = dir.join("a.rs");
    fs::write(&path, "fn a() {}\nWARN\n").unwrap();
    let mut editor = Editor::default();
    editor.open(&path).unwrap();
    servers.start(0).unwrap();
    assert!(servers.is_running(0) && !servers.has_failed(0));
    servers.sync(&editor.docs);
    let is_diagnostics = |event: &LspEvent| matches!(event, LspEvent::Diagnostics { .. });
    let warn = (1, 2, "mock problem: WARN".to_owned());
    assert_eq!(problems(answer(&mut servers, &rx, is_diagnostics)), [warn]);

    editor.docs[0].buf.replace_all("BAD\nfn a() {}\n");
    servers.sync(&editor.docs);
    let bad = (0, 1, "mock problem: BAD".to_owned());
    assert_eq!(
        problems(answer(&mut servers, &rx, is_diagnostics)),
        std::slice::from_ref(&bad)
    );
    editor.docs[0].saves += 1;
    servers.sync(&editor.docs);
    let save = (0, 3, "mock saw the save".to_owned());
    assert_eq!(
        problems(answer(&mut servers, &rx, is_diagnostics)),
        [bad, save],
        "by line, then severity"
    );

    editor.docs.clear();
    servers.sync(&editor.docs);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let method = |entry: &Value| entry["method"].as_str().map(str::to_owned);
    while !logged(&log)
        .iter()
        .any(|entry| method(entry).as_deref() == Some("textDocument/didClose"))
    {
        assert!(
            std::time::Instant::now() < deadline,
            "didClose never arrived"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let entries = logged(&log);
    let methods: Vec<String> = entries.iter().filter_map(method).collect();
    assert_eq!(
        methods,
        [
            "initialize",
            "initialized",
            "textDocument/didOpen",
            "textDocument/didChange",
            "textDocument/didSave",
            "textDocument/didClose",
        ]
    );
    let reply = entries.iter().find(|entry| entry["id"] == 900).unwrap();
    assert_eq!(
        reply,
        &json!({"jsonrpc": "2.0", "id": 900, "result": [null, null]})
    );
    let initialize = &entries[1];
    assert_eq!(initialize["params"]["rootUri"], path_to_uri(&dir));
    assert_eq!(
        initialize["params"]["capabilities"]["general"]["positionEncodings"],
        json!(["utf-8", "utf-16"])
    );
}

#[test]
fn a_server_that_exits_is_reported_once_and_marked_failed() {
    use crate::panes::editor::Editor;
    let (mut servers, rx, dir, _log) = mock("exit");
    let path = dir.join("a.rs");
    fs::write(&path, "fine\n").unwrap();
    let mut editor = Editor::default();
    editor.open(&path).unwrap();
    servers.start(0).unwrap();
    servers.sync(&editor.docs);
    let first = answer(&mut servers, &rx, |event| {
        matches!(event, LspEvent::Diagnostics { .. })
    });
    assert!(problems(first).is_empty(), "it is up and has read the file");

    let client = servers.clients.get_mut(&0).unwrap();
    client.notify("kalipso/crash", json!({}));
    assert_eq!(
        exit(&mut servers, &rx),
        (0, String::new()),
        "it said nothing on the way out"
    );
    assert!(servers.on_exit(0), "it was running");
    assert!(!servers.is_running(0) && servers.has_failed(0));
    assert!(!servers.on_exit(0), "already closed");
    assert!(matches!(
        servers.on_message(0, json!({"id": 1})),
        LspEvent::None
    ));
}

#[test]
fn a_dying_server_explains_itself_with_the_first_line_it_left() {
    let (mut servers, rx, _dir) = rig("last-words");
    let shell = |script: &str| Some(vec!["sh".to_owned(), "-c".to_owned(), script.to_owned()]);
    servers.command_override = shell("printf '\\n  \\nerror: no toolchain\\nmore\\n' >&2; exit 1");
    servers.start(0).unwrap();
    assert_eq!(
        exit(&mut servers, &rx),
        (0, "error: no toolchain".to_owned())
    );
    servers.on_exit(0);

    // Only the last 2000 bytes are kept: 1994 of the x's, then the last line.
    servers.command_override = shell(
        "printf 'first line\\n' >&2; head -c 3000 /dev/zero | tr '\\0' x >&2; printf '\\nlast\\n' >&2; exit 1",
    );
    servers.start(0).unwrap();
    assert_eq!(exit(&mut servers, &rx), (0, "x".repeat(1994)));
}

#[test]
fn a_server_that_cannot_launch_stays_failed_until_one_starts() {
    let (mut servers, _rx, _dir) = rig("no-launch");
    servers.command_override = Some(vec!["/nonexistent/kalipso-server".to_owned()]);
    let error = servers.start(0).unwrap_err();
    assert!(error.contains("No such file"), "{error}");
    assert!(servers.has_failed(0) && !servers.is_running(0));
    servers.command_override = Some(vec![
        "sh".to_owned(),
        "-c".to_owned(),
        "exec cat >/dev/null".to_owned(),
    ]);
    servers.start(0).unwrap();
    assert!(!servers.has_failed(0) && servers.is_running(0));
}
