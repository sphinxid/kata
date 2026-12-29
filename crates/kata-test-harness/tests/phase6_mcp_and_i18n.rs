use std::io::Cursor;

use accesskit::{Role, Toggled};
use kata_mcp::McpServer;
use kata_model::{DocOp, Document, ParagraphProps, RunProps, Transaction};
use kata_ooxml::write_docx_file;
use kata_test_harness::TestApp;
use kata_ui::Locale;
use serde_json::{Value, json};
use tempfile::tempdir;

fn call_mcp(server: &mut McpServer, req: &Value) -> Value {
    let raw = server
        .handle_json_line(&req.to_string())
        .expect("expected JSON-RPC response");
    serde_json::from_str(&raw).expect("valid JSON-RPC response")
}

/// TC-IO-006: Headless MCP Server (`kata-mcp`) structured editing, invariant enforcement,
/// vector PDF export, undo, resources, and structured JSON-RPC error handling.
#[test]
fn tc_io_006_mcp_server_structured_editing_and_invariants() {
    let dir = tempdir().unwrap();
    let input_docx = dir.path().join("seed.docx");
    let output_docx = dir.path().join("edited.docx");
    let output_pdf = dir.path().join("edited.pdf");

    // Seed a valid `.docx` on disk
    let mut seed = Document::new_empty();
    let p0 = seed.first_paragraph_id();
    seed.apply(Transaction::new(
        "Seed",
        vec![
            DocOp::SetParagraphProps {
                para: p0,
                props: ParagraphProps {
                    style_id: Some("Heading1".into()),
                    ..ParagraphProps::default()
                },
            },
            DocOp::InsertText {
                para: p0,
                offset: 0,
                text: "MCP Initial Heading".into(),
                props: RunProps::default(),
            },
        ],
    ))
    .unwrap();
    write_docx_file(&seed, &input_docx).unwrap();

    let mut server = McpServer::new();

    // 1. Initialize + notification (returns None)
    let init = call_mcp(
        &mut server,
        &json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }),
    );
    assert_eq!(init["result"]["serverInfo"]["name"], "kata-mcp");
    assert!(
        server
            .handle_json_line(
                &json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }).to_string()
            )
            .is_none()
    );

    // 2. List tools
    let tools = call_mcp(
        &mut server,
        &json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
    );
    assert!(tools["result"]["tools"].as_array().unwrap().len() >= 10);

    // 3. Open `.docx`
    let opened = call_mcp(
        &mut server,
        &json!({
            "jsonrpc": "2.0", "id": 3, "method": "tools/call",
            "params": { "name": "open_document", "arguments": { "path": input_docx.to_str().unwrap() } }
        }),
    );
    assert_eq!(opened["result"]["isError"], false);

    // 4. Inspect outline & tree
    let outline = call_mcp(
        &mut server,
        &json!({
            "jsonrpc": "2.0", "id": 4, "method": "tools/call",
            "params": { "name": "inspect_outline", "arguments": {} }
        }),
    );
    assert_eq!(
        outline["result"]["structuredContent"]["headings"][0]["text"],
        "MCP Initial Heading"
    );

    let tree = call_mcp(
        &mut server,
        &json!({
            "jsonrpc": "2.0", "id": 5, "method": "tools/call",
            "params": { "name": "inspect_tree", "arguments": {} }
        }),
    );
    let first_pid = tree["result"]["structuredContent"]["sections"][0]["blocks"][0]["id"]
        .as_u64()
        .unwrap();

    // 5. Batched transactional edits: insert paragraph, append text, insert table, insert math, replace_all
    let edits = call_mcp(
        &mut server,
        &json!({
            "jsonrpc": "2.0", "id": 6, "method": "tools/call",
            "params": {
                "name": "apply_edits",
                "arguments": {
                    "edits": [
                        { "op": "insert_paragraph", "text": "Hello foo world.", "style": "Normal" },
                        { "op": "append_text", "para_id": first_pid, "text": " (Updated)" },
                        { "op": "insert_table", "rows": 2, "cols": 3 },
                        { "op": "insert_math", "para_id": first_pid, "linear": "\\frac{a}{b}", "display": false },
                        { "op": "replace_all", "find": "foo", "replace": "bar" }
                    ]
                }
            }
        }),
    );
    assert_eq!(edits["result"]["structuredContent"]["applied"], 5);
    server.document().assert_invariants();

    // 6. Inspect layout & word count
    let layout = call_mcp(
        &mut server,
        &json!({
            "jsonrpc": "2.0", "id": 7, "method": "tools/call",
            "params": { "name": "inspect_layout", "arguments": {} }
        }),
    );
    assert_eq!(layout["result"]["structuredContent"]["page_count"], 1);
    assert_eq!(
        layout["result"]["structuredContent"]["pages"][0]["tables"],
        1
    );

    let wc = call_mcp(
        &mut server,
        &json!({
            "jsonrpc": "2.0", "id": 8, "method": "tools/call",
            "params": { "name": "word_count", "arguments": {} }
        }),
    );
    assert!(wc["result"]["structuredContent"]["words"].as_u64().unwrap() >= 6);

    // 7. Save `.docx` & Export vector `.pdf` (verified by `lopdf`)
    let saved = call_mcp(
        &mut server,
        &json!({
            "jsonrpc": "2.0", "id": 9, "method": "tools/call",
            "params": { "name": "save_document", "arguments": { "path": output_docx.to_str().unwrap() } }
        }),
    );
    assert_eq!(saved["result"]["isError"], false);
    assert!(output_docx.exists());

    let pdf_res = call_mcp(
        &mut server,
        &json!({
            "jsonrpc": "2.0", "id": 10, "method": "tools/call",
            "params": { "name": "export_pdf", "arguments": { "path": output_pdf.to_str().unwrap() } }
        }),
    );
    assert_eq!(pdf_res["result"]["structuredContent"]["pages"], 1);
    let pdf_doc = lopdf::Document::load(&output_pdf).expect("valid vector PDF exported by MCP");
    assert_eq!(pdf_doc.get_pages().len(), 1);

    // 8. Undo via MCP reverts `replace_all` ("bar" -> "foo") cleanly
    let undo_res = call_mcp(
        &mut server,
        &json!({
            "jsonrpc": "2.0", "id": 11, "method": "tools/call",
            "params": { "name": "undo", "arguments": {} }
        }),
    );
    assert_eq!(undo_res["result"]["structuredContent"]["undone"], true);
    let res_text = call_mcp(
        &mut server,
        &json!({
            "jsonrpc": "2.0", "id": 12, "method": "resources/read",
            "params": { "uri": "kata://document/active/text" }
        }),
    );
    assert!(
        res_text["result"]["contents"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Hello foo world.")
    );

    // 9. Error handling: malformed JSON, unknown method, invalid tool arguments never crash
    let bad_json: Value =
        serde_json::from_str(&server.handle_json_line("{not json").unwrap()).unwrap();
    assert_eq!(bad_json["error"]["code"], -32700);

    let bad_method = call_mcp(
        &mut server,
        &json!({ "jsonrpc": "2.0", "id": 13, "method": "does/not/exist" }),
    );
    assert_eq!(bad_method["error"]["code"], -32601);

    let bad_args = call_mcp(
        &mut server,
        &json!({
            "jsonrpc": "2.0", "id": 14, "method": "tools/call",
            "params": { "name": "apply_edits", "arguments": { "edits": [{ "op": "append_text", "para_id": 99999, "text": "x" }] } }
        }),
    );
    assert_eq!(bad_args["error"]["code"], -32602);

    // 10. Stream-based stdio protocol check
    let stream_in = format!(
        "{}\n{}\n",
        json!({"jsonrpc":"2.0","id":20,"method":"ping"}),
        json!({"jsonrpc":"2.0","id":21,"method":"resources/list"})
    );
    let mut stream_out = Vec::new();
    server
        .serve_streams(Cursor::new(stream_in.as_bytes()), &mut stream_out)
        .unwrap();
    let lines: Vec<&str> = std::str::from_utf8(&stream_out).unwrap().lines().collect();
    assert_eq!(lines.len(), 2);
}

/// Phase 6: Localized `accesskit` screen-reader tree across `en-US`, `id-ID`, `fr-FR`, and `ja-JP`.
#[test]
fn phase6_localized_accesskit_tree_audit() {
    let mut app = TestApp::new_blank();
    app.type_text("Accessible text");
    app.press_ctrl('a');
    app.press_ctrl('b');

    for (locale, expected_title, expected_bold) in [
        (Locale::EnUs, "Kata Word Processor", "Bold (Ctrl+B)"),
        (Locale::IdId, "Pengolah Kata Kata", "Tebal (Ctrl+B)"),
        (Locale::FrFr, "Traitement de texte Kata", "Gras (Ctrl+B)"),
        (Locale::JaJp, "Kata ワードプロセッサ", "太字 (Ctrl+B)"),
    ] {
        app.ctrl.locale = locale;
        let tree = app.ctrl.build_accesskit_tree();
        let root = tree
            .nodes
            .iter()
            .find(|(_, n)| n.role() == Role::Window)
            .expect("window node");
        assert_eq!(root.1.label(), Some(expected_title));

        let bold_btn = tree
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some(expected_bold))
            .expect("localized bold button");
        assert_eq!(bold_btn.1.toggled(), Some(Toggled::True));

        let doc_node = tree
            .nodes
            .iter()
            .find(|(_, n)| n.role() == Role::Document)
            .expect("document node");
        assert_eq!(doc_node.1.value(), Some("Accessible text"));
    }
}
