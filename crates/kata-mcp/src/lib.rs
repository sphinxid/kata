#![forbid(unsafe_code)]

use std::io::{BufRead, Write};
use std::path::Path;

use kata_io::{
    export_html, export_markdown, export_odt_bytes, export_pdf_file, export_rtf, import_markdown,
    import_odt_bytes, import_rtf,
};
use kata_layout::LayoutEngine;
use kata_model::{
    Block, DocOp, Document, MathExpr, Paragraph, ParagraphProps, Run, RunProps, Transaction,
};
use kata_ooxml::{open_dotx_as_new_document, read_docx_file, write_docx_file, write_dotx_bytes};
use kata_primitives::{NodeId, Twip};
use kata_review::{
    FindOptions, compare_documents, compute_stats_with_options, generate_toc_entries, replace_all,
    update_document_fields,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const PROTOCOL_VERSION: &str = "2024-11-05";

#[derive(Debug, Deserialize)]
struct JsonRpcRequest {
    #[allow(dead_code)]
    jsonrpc: Option<String>,
    #[serde(default)]
    id: Option<Value>,
    method: String,
    #[serde(default)]
    params: Value,
}

#[derive(Debug, Serialize)]
struct JsonRpcResponse {
    jsonrpc: &'static str,
    id: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<JsonRpcError>,
}

#[derive(Debug, Serialize)]
struct JsonRpcError {
    code: i32,
    message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    data: Option<Value>,
}

/// Headless Model Context Protocol (MCP) server for Kata (`TC-IO-006`).
///
/// Every document mutation routes through atomic `kata-model` transactions and validates
/// `Document::check_invariants()` before returning.
pub struct McpServer {
    doc: Document,
    engine: LayoutEngine,
}

impl Default for McpServer {
    fn default() -> Self {
        Self::new()
    }
}

impl McpServer {
    pub fn new() -> Self {
        Self {
            doc: Document::new_empty(),
            engine: LayoutEngine::deterministic(),
        }
    }

    pub fn document(&self) -> &Document {
        &self.doc
    }

    /// Runs a newline-delimited JSON-RPC 2.0 loop over arbitrary `BufRead` / `Write` streams (e.g. stdio).
    pub fn serve_streams<R: BufRead, W: Write>(
        &mut self,
        reader: R,
        mut writer: W,
    ) -> std::io::Result<()> {
        for line_res in reader.lines() {
            let line = line_res?;
            if line.trim().is_empty() {
                continue;
            }
            if let Some(resp_json) = self.handle_json_line(&line) {
                writeln!(writer, "{resp_json}")?;
                writer.flush()?;
            }
        }
        Ok(())
    }

    /// Processes a single JSON-RPC 2.0 request line and returns a serialized response line
    /// (`None` for JSON-RPC notifications that omit `id`).
    pub fn handle_json_line(&mut self, line: &str) -> Option<String> {
        let req: JsonRpcRequest = match serde_json::from_str(line) {
            Ok(r) => r,
            Err(e) => {
                let resp = error_resp(Value::Null, -32700, format!("parse error: {e}"), None);
                return serde_json::to_string(&resp).ok();
            }
        };

        let Some(id) = req.id else {
            // Notification (e.g. `notifications/initialized`) — no response required.
            return None;
        };

        let resp = match req.method.as_str() {
            "initialize" => ok_resp(
                id,
                json!({
                    "protocolVersion": PROTOCOL_VERSION,
                    "capabilities": {
                        "tools": { "listChanged": false },
                        "resources": { "subscribe": false, "listChanged": false }
                    },
                    "serverInfo": {
                        "name": "kata-mcp",
                        "version": env!("KATA_FULL_VERSION")
                    }
                }),
            ),
            "ping" => ok_resp(id, json!({})),
            "tools/list" => ok_resp(id, json!({ "tools": tool_definitions() })),
            "tools/call" => self.handle_tool_call(id, &req.params),
            "resources/list" => ok_resp(
                id,
                json!({
                    "resources": [
                        {
                            "uri": "kata://document/active/text",
                            "name": "Active Document Plain Text",
                            "mimeType": "text/plain"
                        },
                        {
                            "uri": "kata://document/active/outline",
                            "name": "Active Document Heading Outline",
                            "mimeType": "application/json"
                        }
                    ]
                }),
            ),
            "resources/read" => self.handle_resource_read(id, &req.params),
            other => error_resp(id, -32601, format!("method not found: {other}"), None),
        };

        serde_json::to_string(&resp).ok()
    }

    fn handle_resource_read(&self, id: Value, params: &Value) -> JsonRpcResponse {
        let Some(uri) = params.get("uri").and_then(Value::as_str) else {
            return error_resp(id, -32602, "missing required parameter `uri`".into(), None);
        };
        match uri {
            "kata://document/active/text" => {
                let mut text = String::new();
                for sec in &self.doc.sections {
                    for blk in &sec.blocks {
                        if let Block::Paragraph(pid) = blk
                            && let Some(p) = self.doc.paragraph(*pid)
                        {
                            if !text.is_empty() {
                                text.push('\n');
                            }
                            text.push_str(&p.plain_text());
                        }
                    }
                }
                ok_resp(
                    id,
                    json!({
                        "contents": [{
                            "uri": uri,
                            "mimeType": "text/plain",
                            "text": text
                        }]
                    }),
                )
            }
            "kata://document/active/outline" => {
                let toc = generate_toc_entries(&self.doc);
                ok_resp(
                    id,
                    json!({
                        "contents": [{
                            "uri": uri,
                            "mimeType": "application/json",
                            "text": serde_json::to_string(&toc).unwrap_or_else(|_| "[]".into())
                        }]
                    }),
                )
            }
            _ => error_resp(id, -32000, format!("unknown resource URI: {uri}"), None),
        }
    }

    fn handle_tool_call(&mut self, id: Value, params: &Value) -> JsonRpcResponse {
        let Some(name) = params.get("name").and_then(Value::as_str) else {
            return error_resp(id, -32602, "missing required parameter `name`".into(), None);
        };
        let args = params
            .get("arguments")
            .cloned()
            .unwrap_or_else(|| json!({}));

        let outcome: Result<Value, (i32, String)> = match name {
            "create_document" => {
                self.doc = Document::new_empty();
                self.engine = LayoutEngine::deterministic();
                let first_pid = self.doc.first_paragraph_id().0;
                Ok(json!({ "status": "ok", "first_para_id": first_pid }))
            }
            "open_document" => self.tool_open_document(&args),
            "save_document" => self.tool_save_document(&args),
            "export_pdf" => self.tool_export_pdf(&args),
            "inspect_outline" => Ok(self.tool_inspect_outline()),
            "inspect_tree" => Ok(self.tool_inspect_tree()),
            "inspect_layout" => self.tool_inspect_layout(),
            "word_count" => {
                let inc_fn = args
                    .get("include_footnotes")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let stats = compute_stats_with_options(&self.doc, inc_fn);
                Ok(serde_json::to_value(stats).unwrap_or_else(|_| json!({})))
            }
            "apply_edits" => self.tool_apply_edits(&args),
            "undo" => self
                .doc
                .undo()
                .map_err(|e| (-32000, e.to_string()))
                .and_then(|changed| {
                    self.doc
                        .check_invariants()
                        .map_err(|e| (-32000, e.to_string()))?;
                    Ok(json!({ "undone": changed }))
                }),
            "redo" => self
                .doc
                .redo()
                .map_err(|e| (-32000, e.to_string()))
                .and_then(|changed| {
                    self.doc
                        .check_invariants()
                        .map_err(|e| (-32000, e.to_string()))?;
                    Ok(json!({ "redone": changed }))
                }),
            "compare_documents" => self.tool_compare_documents(&args),
            unknown => Err((-32602, format!("unknown tool `{unknown}`"))),
        };

        match outcome {
            Ok(val) => ok_resp(
                id,
                json!({
                    "content": [{
                        "type": "text",
                        "text": serde_json::to_string(&val).unwrap_or_else(|_| "{}".into())
                    }],
                    "structuredContent": val,
                    "isError": false
                }),
            ),
            Err((code, msg)) => error_resp(id, code, msg, None),
        }
    }

    fn tool_open_document(&mut self, args: &Value) -> Result<Value, (i32, String)> {
        let path_str = req_str(args, "path")?;
        let path = Path::new(path_str);
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let doc = match ext.as_str() {
            "docx" => read_docx_file(path).map_err(|e| (-32000, e.to_string()))?,
            "dotx" => {
                let bytes = std::fs::read(path).map_err(|e| (-32000, e.to_string()))?;
                open_dotx_as_new_document(&bytes).map_err(|e| (-32000, e.to_string()))?
            }
            "odt" => {
                let bytes = std::fs::read(path).map_err(|e| (-32000, e.to_string()))?;
                import_odt_bytes(&bytes).map_err(|e| (-32000, e.to_string()))?
            }
            "rtf" => {
                let s = std::fs::read_to_string(path).map_err(|e| (-32000, e.to_string()))?;
                import_rtf(&s)
            }
            "md" | "markdown" => {
                let s = std::fs::read_to_string(path).map_err(|e| (-32000, e.to_string()))?;
                import_markdown(&s)
            }
            _ => read_docx_file(path).map_err(|e| (-32000, e.to_string()))?,
        };
        doc.check_invariants()
            .map_err(|e| (-32000, format!("invariant failure: {e}")))?;
        self.doc = doc;
        self.engine = LayoutEngine::deterministic();
        kata_io::use_embedded_fonts(&self.doc, &mut self.engine);
        Ok(json!({
            "opened": path_str,
            "paragraphs": self.doc.paragraphs.len(),
            "tables": self.doc.tables.len(),
            "sections": self.doc.sections.len()
        }))
    }

    fn tool_save_document(&self, args: &Value) -> Result<Value, (i32, String)> {
        let path_str = req_str(args, "path")?;
        let path = Path::new(path_str);
        self.doc
            .check_invariants()
            .map_err(|e| (-32000, e.to_string()))?;
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("docx")
            .to_ascii_lowercase();
        match ext.as_str() {
            "dotx" => {
                let bytes = write_dotx_bytes(&self.doc).map_err(|e| (-32000, e.to_string()))?;
                std::fs::write(path, bytes).map_err(|e| (-32000, e.to_string()))?;
            }
            "odt" => {
                let bytes = export_odt_bytes(&self.doc).map_err(|e| (-32000, e.to_string()))?;
                std::fs::write(path, bytes).map_err(|e| (-32000, e.to_string()))?;
            }
            "rtf" => {
                let s = export_rtf(&self.doc);
                std::fs::write(path, s).map_err(|e| (-32000, e.to_string()))?;
            }
            "md" | "markdown" => {
                let s = export_markdown(&self.doc);
                std::fs::write(path, s).map_err(|e| (-32000, e.to_string()))?;
            }
            "html" | "htm" => {
                let s = export_html(&self.doc);
                std::fs::write(path, s).map_err(|e| (-32000, e.to_string()))?;
            }
            _ => write_docx_file(&self.doc, path).map_err(|e| (-32000, e.to_string()))?,
        }
        Ok(json!({ "saved": path_str }))
    }

    fn tool_export_pdf(&mut self, args: &Value) -> Result<Value, (i32, String)> {
        let path_str = req_str(args, "path")?;
        let snap = self
            .engine
            .layout_full(&self.doc)
            .map_err(|e| (-32000, e.to_string()))?;
        export_pdf_file(&self.doc, &snap, self.engine.fonts(), Path::new(path_str))
            .map_err(|e| (-32000, e.to_string()))?;
        Ok(json!({ "exported_pdf": path_str, "pages": snap.pages.len() }))
    }

    fn tool_inspect_outline(&self) -> Value {
        let entries = generate_toc_entries(&self.doc);
        json!({
            "headings": entries,
            "sections": self.doc.sections.len(),
            "paragraphs": self.doc.paragraphs.len(),
            "tables": self.doc.tables.len()
        })
    }

    fn tool_inspect_tree(&self) -> Value {
        let sections: Vec<Value> = self
            .doc
            .sections
            .iter()
            .enumerate()
            .map(|(si, sec)| {
                let blocks: Vec<Value> = sec
                    .blocks
                    .iter()
                    .map(|blk| match blk {
                        Block::Paragraph(pid) => {
                            let p = self.doc.paragraph(*pid);
                            json!({
                                "kind": "paragraph",
                                "id": pid.0,
                                "style": p.and_then(|p| p.props.style_id.clone()),
                                "text": p.map_or_else(String::new, Paragraph::plain_text),
                                "list_ref": p.and_then(|p| p.props.list_ref)
                            })
                        }
                        Block::Table(tid) => {
                            let t = self.doc.tables.get(tid);
                            json!({
                                "kind": "table",
                                "id": tid.0,
                                "rows": t.map_or(0, |t| t.rows.len()),
                                "cols": t.map_or(0, |t| t.grid_cols.len())
                            })
                        }
                    })
                    .collect();
                json!({
                    "section_index": si,
                    "blocks": blocks
                })
            })
            .collect();
        json!({
            "sections": sections,
            "comments": self.doc.comments.len(),
            "footnotes": self.doc.footnotes.len()
        })
    }

    fn tool_inspect_layout(&mut self) -> Result<Value, (i32, String)> {
        let snap = self
            .engine
            .layout_full(&self.doc)
            .map_err(|e| (-32000, e.to_string()))?;
        let pages: Vec<Value> = snap
            .pages
            .iter()
            .map(|p| {
                json!({
                    "page_number": p.page_number,
                    "width_twip": p.width.0,
                    "height_twip": p.height.0,
                    "lines": p.lines.len(),
                    "tables": p.tables.len(),
                    "floats": p.floats.len(),
                    "has_footnotes": p.footnote_rect.is_some()
                })
            })
            .collect();
        Ok(json!({
            "page_count": snap.pages.len(),
            "pages": pages
        }))
    }

    fn tool_apply_edits(&mut self, args: &Value) -> Result<Value, (i32, String)> {
        let Some(edits) = args.get("edits").and_then(Value::as_array) else {
            return Err((-32602, "missing required array parameter `edits`".into()));
        };

        let mut applied_ids: Vec<Value> = Vec::new();
        for edit in edits {
            let Some(op) = edit.get("op").and_then(Value::as_str) else {
                return Err((-32602, "each edit must specify `op`".into()));
            };
            match op {
                "insert_paragraph" => {
                    let text = edit.get("text").and_then(Value::as_str).unwrap_or("");
                    let style = edit
                        .get("style")
                        .and_then(Value::as_str)
                        .map(ToString::to_string);
                    let sec_idx = edit
                        .get("section_index")
                        .and_then(Value::as_u64)
                        .unwrap_or(0) as usize;
                    if sec_idx >= self.doc.sections.len() {
                        return Err((-32602, format!("section_index {sec_idx} out of bounds")));
                    }
                    let blk_idx = edit
                        .get("block_index")
                        .and_then(Value::as_u64)
                        .map_or(self.doc.sections[sec_idx].blocks.len(), |v| v as usize);
                    let pid = self.doc.alloc_node_id();
                    let ppr = ParagraphProps {
                        style_id: style,
                        ..ParagraphProps::default()
                    };
                    self.doc
                        .apply(Transaction::new(
                            "MCP insert paragraph",
                            vec![DocOp::InsertParagraph {
                                section_idx: sec_idx,
                                block_idx: blk_idx,
                                paragraph: Paragraph::with_text(pid, text, ppr),
                            }],
                        ))
                        .map_err(|e| (-32000, e.to_string()))?;
                    applied_ids.push(json!({ "op": op, "para_id": pid.0 }));
                }
                "append_text" => {
                    let pid = NodeId(req_u64(edit, "para_id")?);
                    let text = req_str(edit, "text")?;
                    let offset = self
                        .doc
                        .paragraph(pid)
                        .ok_or_else(|| (-32602, format!("unknown para_id {}", pid.0)))?
                        .logical_len();
                    self.doc
                        .apply(Transaction::new(
                            "MCP append text",
                            vec![DocOp::InsertText {
                                para: pid,
                                offset,
                                text: text.to_string(),
                                props: RunProps::default(),
                            }],
                        ))
                        .map_err(|e| (-32000, e.to_string()))?;
                    applied_ids.push(json!({ "op": op, "para_id": pid.0 }));
                }
                "set_style" => {
                    let pid = NodeId(req_u64(edit, "para_id")?);
                    let style = req_str(edit, "style")?;
                    let mut ppr = self
                        .doc
                        .paragraph(pid)
                        .ok_or_else(|| (-32602, format!("unknown para_id {}", pid.0)))?
                        .props
                        .clone();
                    ppr.style_id = Some(style.to_string());
                    self.doc
                        .apply(Transaction::new(
                            "MCP set style",
                            vec![DocOp::SetParagraphProps {
                                para: pid,
                                props: ppr,
                            }],
                        ))
                        .map_err(|e| (-32000, e.to_string()))?;
                    applied_ids.push(json!({ "op": op, "para_id": pid.0 }));
                }
                "insert_table" => {
                    let rows = req_u64(edit, "rows")? as usize;
                    let cols = req_u64(edit, "cols")? as usize;
                    if rows == 0 || cols == 0 || rows > 200 || cols > 32 {
                        return Err((-32602, "rows must be 1..=200 and cols 1..=32".into()));
                    }
                    let col_w = vec![Twip(9000 / (cols as i32)); cols];
                    let tid = self
                        .doc
                        .insert_table_grid(0, self.doc.sections[0].blocks.len(), rows, cols, col_w)
                        .map_err(|e| (-32000, e.to_string()))?;
                    applied_ids.push(json!({ "op": op, "table_id": tid.0 }));
                }
                "insert_math" => {
                    let pid = NodeId(req_u64(edit, "para_id")?);
                    let linear = req_str(edit, "linear")?;
                    let display = edit
                        .get("display")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    let mut runs = self
                        .doc
                        .paragraph(pid)
                        .ok_or_else(|| (-32602, format!("unknown para_id {}", pid.0)))?
                        .runs
                        .clone();
                    runs.push(Run::math(
                        MathExpr::parse_linear(linear),
                        display,
                        RunProps::default(),
                    ));
                    self.doc
                        .apply(Transaction::new(
                            "MCP insert math",
                            vec![DocOp::ReplaceRuns { para: pid, runs }],
                        ))
                        .map_err(|e| (-32000, e.to_string()))?;
                    applied_ids.push(json!({ "op": op, "para_id": pid.0 }));
                }
                "replace_all" => {
                    let find = req_str(edit, "find")?;
                    let replace = req_str(edit, "replace")?;
                    let wildcards = edit
                        .get("wildcards")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    let count = replace_all(
                        &mut self.doc,
                        find,
                        Some(replace),
                        &FindOptions {
                            use_wildcards: wildcards,
                            ..FindOptions::default()
                        },
                        None,
                    )
                    .map_err(|e| (-32000, e.to_string()))?;
                    applied_ids.push(json!({ "op": op, "replacements": count }));
                }
                "update_fields" => {
                    let updated = update_document_fields(&mut self.doc);
                    applied_ids.push(json!({ "op": op, "updated_fields": updated }));
                }
                other => {
                    return Err((-32602, format!("unsupported edit op `{other}`")));
                }
            }
        }

        self.doc
            .check_invariants()
            .map_err(|e| (-32000, format!("post-edit invariant violation: {e}")))?;

        Ok(json!({
            "applied": applied_ids.len(),
            "results": applied_ids
        }))
    }

    fn tool_compare_documents(&mut self, args: &Value) -> Result<Value, (i32, String)> {
        let orig_path = req_str(args, "original_path")?;
        let rev_path = req_str(args, "revised_path")?;
        let author = args
            .get("author")
            .and_then(Value::as_str)
            .unwrap_or("Reviewer");
        let orig = read_docx_file(Path::new(orig_path)).map_err(|e| (-32000, e.to_string()))?;
        let rev = read_docx_file(Path::new(rev_path)).map_err(|e| (-32000, e.to_string()))?;
        self.doc = compare_documents(&orig, &rev, author);
        self.doc
            .check_invariants()
            .map_err(|e| (-32000, e.to_string()))?;
        self.engine = LayoutEngine::deterministic();
        kata_io::use_embedded_fonts(&self.doc, &mut self.engine);
        Ok(json!({
            "status": "compared",
            "paragraphs": self.doc.paragraphs.len()
        }))
    }
}

fn req_str<'a>(args: &'a Value, key: &str) -> Result<&'a str, (i32, String)> {
    args.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| (-32602, format!("missing required string parameter `{key}`")))
}

fn req_u64(args: &Value, key: &str) -> Result<u64, (i32, String)> {
    args.get(key).and_then(Value::as_u64).ok_or_else(|| {
        (
            -32602,
            format!("missing required integer parameter `{key}`"),
        )
    })
}

fn ok_resp(id: Value, result: Value) -> JsonRpcResponse {
    JsonRpcResponse {
        jsonrpc: "2.0",
        id,
        result: Some(result),
        error: None,
    }
}

fn error_resp(id: Value, code: i32, message: String, data: Option<Value>) -> JsonRpcResponse {
    JsonRpcResponse {
        jsonrpc: "2.0",
        id,
        result: None,
        error: Some(JsonRpcError {
            code,
            message,
            data,
        }),
    }
}

fn tool_definitions() -> Value {
    json!([
        {
            "name": "create_document",
            "description": "Create a new empty Kata document and make it active.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "open_document",
            "description": "Open a .docx, .dotx, .odt, .rtf, or .md file into the active session.",
            "inputSchema": {
                "type": "object",
                "properties": { "path": { "type": "string" } },
                "required": ["path"]
            }
        },
        {
            "name": "save_document",
            "description": "Save the active document to .docx, .dotx, .odt, .rtf, .md, or .html.",
            "inputSchema": {
                "type": "object",
                "properties": { "path": { "type": "string" } },
                "required": ["path"]
            }
        },
        {
            "name": "export_pdf",
            "description": "Export the active document to a deterministic vector PDF.",
            "inputSchema": {
                "type": "object",
                "properties": { "path": { "type": "string" } },
                "required": ["path"]
            }
        },
        {
            "name": "inspect_outline",
            "description": "Return heading outline (TOC entries) and document summary counts.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "inspect_tree",
            "description": "Return structured JSON AST of sections, paragraphs, and tables.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "inspect_layout",
            "description": "Run deterministic WYSIWYG pagination and return page metrics.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "word_count",
            "description": "Compute Microsoft Word–compatible word and character counts.",
            "inputSchema": {
                "type": "object",
                "properties": { "include_footnotes": { "type": "boolean" } }
            }
        },
        {
            "name": "apply_edits",
            "description": "Apply batched transactional DOM edits (insert_paragraph, append_text, set_style, insert_table, insert_math, replace_all, update_fields) with full invariant checks.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "edits": { "type": "array", "items": { "type": "object" } }
                },
                "required": ["edits"]
            }
        },
        {
            "name": "undo",
            "description": "Undo the most recent transaction on the active document.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "redo",
            "description": "Redo the most recently undone transaction on the active document.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "compare_documents",
            "description": "Compare two .docx documents into a Track Changes diff document.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "original_path": { "type": "string" },
                    "revised_path": { "type": "string" },
                    "author": { "type": "string" }
                },
                "required": ["original_path", "revised_path"]
            }
        }
    ])
}
