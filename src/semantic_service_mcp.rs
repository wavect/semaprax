//! Bounded MCP stdio facade for one authority-free semantic workspace service.

use std::io::{self, BufRead, Write};
use std::sync::Arc;

use serde_json::{json, Map, Value};

use crate::project::{ProjectRevision, MAX_SEMANTIC_TRANSACTION_V2_WORKFLOW_STEPS, MAX_SOURCES};
use crate::project_transport::mcp_wire::{
    checked_parameters, decode_object, escape_json_bytes, parameters, rpc_error, rpc_result,
    Request, RpcResult,
};
use crate::semantic_service_transport::{
    SemanticWorkspaceStdioSession, MAX_SEMANTIC_SERVICE_REQUEST_BYTES,
    MAX_SEMANTIC_SERVICE_RESPONSE_BYTES,
};

pub const SEMANTIC_SERVICE_MCP_SCHEMA: &str = "semaprax.semantic-workspace-service-mcp.v1";
pub const SEMANTIC_SERVICE_MCP_PROTOCOL_VERSION: &str = "2025-11-25";
pub const MAX_SEMANTIC_SERVICE_MCP_REQUEST_BYTES: usize = MAX_SEMANTIC_SERVICE_REQUEST_BYTES;
// One inner byte can require six JSON string bytes. Reserve this complete bound
// before dispatch so refresh never mutates state and then loses its response.
pub const MAX_SEMANTIC_SERVICE_MCP_RESPONSE_BYTES: usize =
    6 * MAX_SEMANTIC_SERVICE_RESPONSE_BYTES + 4096;

const EDIT_TOOLS_CAPABILITY: &str = "semaprax.edit-tools.v1";
const EDIT_STATUS: &str = "workspace__status_brief";
const EDIT_APPLY: &str = "workspace__refresh_edits_brief";
const EDIT_RECEIPT: &str = "workspace__refresh_receipt";

/// The result of one host tool. `is_error` is the tool-level error flag that
/// lets a model read the text and correct its call.
pub struct McpToolAnswer {
    pub text: String,
    pub is_error: bool,
}

/// Tools the embedding host answers itself, listed before the service tools.
/// The session stays free of host authority; an implementation owns whatever
/// it reads. Edit-only sessions neither list nor dispatch these tools.
pub trait SemanticServiceMcpHost {
    fn tools(&self) -> Vec<Value>;
    fn instructions(&self) -> &str;
    /// `None` when `name` is not one of `tools`.
    fn call(&self, name: &str, arguments: &Map<String, Value>) -> Option<McpToolAnswer>;
    /// Load the one Project of an on-demand session, or say why it cannot be
    /// served. Called again on each service tool call until it succeeds.
    fn open_project(&self) -> Result<Arc<ProjectRevision>, String>;
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Lifecycle {
    New,
    AwaitingInitialized,
    Ready,
}

/// MCP owns no host adapter. The caller or its host selects the Project;
/// calls can supply bytes but cannot name filesystem paths.
pub struct SemanticWorkspaceMcpSession {
    /// `None` until an on-demand session has loaded its Project.
    inner: Option<SemanticWorkspaceStdioSession>,
    lifecycle: Lifecycle,
    edits_only: bool,
    /// Serve only the three edit tools of the service beside the host's tools.
    brief: bool,
    host: Option<Box<dyn SemanticServiceMcpHost>>,
}

impl SemanticWorkspaceMcpSession {
    pub fn open(
        revision: Arc<ProjectRevision>,
    ) -> Result<Self, Vec<crate::diagnostic::Diagnostic>> {
        Ok(Self {
            inner: Some(Self::open_service(revision)?),
            lifecycle: Lifecycle::New,
            edits_only: false,
            brief: false,
            host: None,
        })
    }

    /// Start without a Project. The first service tool call that can load it
    /// through `host` opens the workspace, which then stays open.
    #[must_use]
    pub fn on_demand(host: Box<dyn SemanticServiceMcpHost>) -> Self {
        Self {
            inner: None,
            lifecycle: Lifecycle::New,
            edits_only: false,
            brief: false,
            host: Some(host),
        }
    }

    fn open_service(
        revision: Arc<ProjectRevision>,
    ) -> Result<SemanticWorkspaceStdioSession, Vec<crate::diagnostic::Diagnostic>> {
        let mut inner = SemanticWorkspaceStdioSession::open(revision)?;
        // Construction is the service-open boundary. This fixed private call
        // cannot select a path or alter the retained generation; MCP initialize
        // only negotiates the outer protocol.
        let opened = inner
            .handle_frame(br#"{"jsonrpc":"2.0","id":0,"method":"workspace/open","params":{}}"#)
            .expect("fixed workspace/open call has a response");
        if serde_json::from_slice::<Value>(&opened)
            .ok()
            .is_none_or(|response| response.get("result").is_none())
        {
            return Err(vec![crate::diagnostic::Diagnostic::io(
                "SPX-G548",
                "semantic workspace MCP could not open its retained service",
            )]);
        }
        Ok(inner)
    }

    /// The open workspace, or the text that explains why there is none.
    fn workspace(&mut self) -> Result<&mut SemanticWorkspaceStdioSession, String> {
        if self.inner.is_none() {
            // Edit-only sessions hide the host's tools, not its Project.
            let host = self.host.as_deref().ok_or("no Project was selected")?;
            let opened = Self::open_service(host.open_project()?).map_err(|errors| {
                let rows: Vec<_> = errors.iter().map(ToString::to_string).collect();
                rows.join("\n")
            })?;
            self.inner = Some(opened);
        }
        self.inner
            .as_mut()
            .ok_or_else(|| "no open workspace".to_owned())
    }

    #[must_use]
    pub fn with_host(mut self, host: Box<dyn SemanticServiceMcpHost>) -> Self {
        self.host = Some(host);
        self
    }

    /// List and dispatch the host's tools and the three edit tools only.
    #[must_use]
    pub fn brief(mut self) -> Self {
        self.brief = true;
        self
    }

    /// Whether the service offers its three edit tools instead of all.
    fn edit_tools_only(&self) -> bool {
        self.edits_only || self.brief
    }

    fn active_host(&self) -> Option<&dyn SemanticServiceMcpHost> {
        self.host.as_deref().filter(|_| !self.edits_only)
    }

    /// `None` until an on-demand session has loaded its Project.
    pub fn service(&self) -> Option<&crate::project::SemanticWorkspaceService> {
        self.inner
            .as_ref()
            .map(SemanticWorkspaceStdioSession::service)
    }

    pub fn handle_frame(&mut self, frame: &[u8]) -> Option<Vec<u8>> {
        if frame.len() > MAX_SEMANTIC_SERVICE_MCP_REQUEST_BYTES {
            return Some(rpc_error(
                &Value::Null,
                -32700,
                "request exceeds semantic service MCP byte limit",
            ));
        }
        let request = match decode(frame) {
            Ok(request) => request,
            Err((code, message)) => return Some(rpc_error(&Value::Null, code, &message)),
        };
        let Request { id, method, params } = request;
        let Some(id) = id else {
            if method == "notifications/initialized"
                && self.lifecycle == Lifecycle::AwaitingInitialized
                && parameters(&params, &[]).is_ok()
            {
                self.lifecycle = Lifecycle::Ready;
            }
            return None;
        };
        let params = match params {
            Some(Value::Object(params)) => params,
            None => Map::new(),
            _ => return Some(rpc_error(&id, -32602, "params must be an object")),
        };
        let result = match method.as_str() {
            "initialize" => self.initialize(&params),
            "ping" => checked_parameters(&params, &[]).map(|()| json!({})),
            "tools/list" | "tools/call" if self.lifecycle != Lifecycle::Ready => Err((
                -32000,
                "SPX-G548: semantic service MCP initialization is not complete".into(),
            )),
            "tools/list" => list_tools(&params, self.edit_tools_only(), self.active_host()),
            "tools/call" => return Some(self.call(&id, &params)),
            _ => Err((-32601, "method not found".into())),
        };
        Some(match result {
            Ok(value) => rpc_result(&id, value),
            Err((code, message)) => rpc_error(&id, code, &message),
        })
    }

    fn initialize(&mut self, params: &Map<String, Value>) -> RpcResult {
        if self.lifecycle != Lifecycle::New {
            return Err((-32000, "SPX-G548: MCP is already initialized".into()));
        }
        checked_parameters(params, &["protocolVersion", "capabilities", "clientInfo"])?;
        if !params.get("protocolVersion").is_some_and(Value::is_string)
            || !params.get("capabilities").is_some_and(Value::is_object)
            || !params.get("clientInfo").is_some_and(|info| {
                info.is_object()
                    && info.get("name").is_some_and(Value::is_string)
                    && info.get("version").is_some_and(Value::is_string)
            })
        {
            return Err((
                -32602,
                "initialize requires protocolVersion, capabilities and clientInfo name/version"
                    .into(),
            ));
        }
        // An unrelated capability must never narrow the ordinary catalogue.
        // Confirm this specific request before advancing the lifecycle.
        let mut capabilities = json!({"tools": {"listChanged": false}});
        if let Some(selection) = params["capabilities"]
            .get("experimental")
            .and_then(|extensions| extensions.get(EDIT_TOOLS_CAPABILITY))
        {
            if selection != &json!({"only": true}) {
                return Err((
                    -32602,
                    "semaprax.edit-tools.v1 requires exactly {only: true}".into(),
                ));
            }
            capabilities["experimental"] = json!({ (EDIT_TOOLS_CAPABILITY): selection });
            self.edits_only = true;
        }
        self.lifecycle = Lifecycle::AwaitingInitialized;
        let instructions = match self.active_host() {
            Some(host) => format!("Protocol schema: {SEMANTIC_SERVICE_MCP_SCHEMA}. {}", host.instructions()),
            None => format!("Protocol schema: {SEMANTIC_SERVICE_MCP_SCHEMA}. Authority-free single-client semantic service. Startup reads exactly one Project; tools have no filesystem, process, network, commit, publication, or path-selection authority."),
        };
        Ok(json!({
            "protocolVersion": SEMANTIC_SERVICE_MCP_PROTOCOL_VERSION,
            "capabilities": capabilities,
            "serverInfo": {"name": "semaprax-semantic-service", "version": env!("CARGO_PKG_VERSION")},
            "instructions": instructions,
        }))
    }

    fn call(&mut self, id: &Value, params: &Map<String, Value>) -> Vec<u8> {
        if let Err((code, message)) = checked_parameters(params, &["name", "arguments"]) {
            return rpc_error(id, code, &message);
        }
        let name = params.get("name").and_then(Value::as_str).unwrap_or("");
        let method = tool_method(name, self.edit_tools_only());
        let host = self
            .active_host()
            .filter(|host| host.tools().iter().any(|tool| tool["name"] == name));
        if method.is_none() && host.is_none() {
            return rpc_error(id, -32602, "unknown semantic service tool name");
        }
        let empty = Map::new();
        let arguments = match params.get("arguments") {
            Some(Value::Object(arguments)) => arguments,
            None => &empty,
            _ => return rpc_error(id, -32602, "arguments must be an object"),
        };
        if let Some(McpToolAnswer { text, is_error }) =
            host.and_then(|host| host.call(name, arguments))
        {
            return text_result(id, &text, is_error);
        }
        let Some(method) = method else {
            return rpc_error(id, -32602, "unknown semantic service tool name");
        };
        let forwarded =
            json!({"jsonrpc":"2.0","id":0,"method":method,"params":arguments}).to_string();
        if forwarded.len() > MAX_SEMANTIC_SERVICE_REQUEST_BYTES {
            return rpc_error(id, -32602, "forwarded request exceeds service byte limit");
        }
        let inner = match self.workspace() {
            Ok(inner) => inner,
            Err(text) => return text_result(id, &text, true),
        };
        let mut output = Vec::new();
        if output
            .try_reserve_exact(MAX_SEMANTIC_SERVICE_MCP_RESPONSE_BYTES)
            .is_err()
        {
            return rpc_error(id, -32000, "SPX-G549: MCP response reservation failed");
        }
        let response = inner.handle_frame(forwarded.as_bytes()).unwrap_or_else(|| {
            b"{\"jsonrpc\":\"2.0\",\"id\":0,\"error\":{\"code\":-32000,\"message\":\"service returned no response\"}}".to_vec()
        });
        let is_error = serde_json::from_slice::<Value>(&response)
            .ok()
            .is_none_or(|response| response.get("error").is_some());
        output.extend_from_slice(b"{\"jsonrpc\":\"2.0\",\"id\":");
        output.extend_from_slice(id.to_string().as_bytes());
        output.extend_from_slice(b",\"result\":{\"content\":[{\"type\":\"text\",\"text\":\"");
        escape_json_bytes(&response, &mut output);
        output.extend_from_slice(if is_error {
            b"\"}],\"isError\":true}}"
        } else {
            b"\"}],\"isError\":false}}"
        });
        debug_assert!(output.len() <= MAX_SEMANTIC_SERVICE_MCP_RESPONSE_BYTES);
        output
    }
}

fn text_result(id: &Value, text: &str, is_error: bool) -> Vec<u8> {
    rpc_result(
        id,
        json!({"content":[{"type":"text","text":text}],"isError":is_error}),
    )
}

/// Serve LF-delimited MCP frames. EOF is the only session termination method;
/// there is no socket, watcher, or background lifecycle.
pub fn serve_semantic_workspace_mcp<R: BufRead, W: Write>(
    mut input: R,
    mut output: W,
    mut session: SemanticWorkspaceMcpSession,
) -> io::Result<()> {
    loop {
        let Some(frame) = read_frame(&mut input)? else {
            return Ok(());
        };
        if let Some(response) = session.handle_frame(&frame) {
            output.write_all(&response)?;
            output.write_all(b"\n")?;
            output.flush()?;
        }
    }
}

fn decode(frame: &[u8]) -> Result<Request, (i64, String)> {
    if frame.is_empty() || frame.contains(&b'\r') || frame.contains(&b'\n') {
        return Err((-32700, "invalid semantic service MCP frame".into()));
    }
    let object = decode_object(frame, "SPX-G549: MCP JSON structure exceeds bounds")?;
    if object.len() > 4
        || object
            .keys()
            .any(|key| !["jsonrpc", "id", "method", "params"].contains(&key.as_str()))
        || object.get("jsonrpc").and_then(Value::as_str) != Some("2.0")
    {
        return Err((
            -32600,
            "request members or jsonrpc version are invalid".into(),
        ));
    }
    Request::from_members(object, "id must be a bounded string or integer")
}

fn list_tools(
    params: &Map<String, Value>,
    edits_only: bool,
    host: Option<&dyn SemanticServiceMcpHost>,
) -> RpcResult {
    checked_parameters(params, &["cursor"])?;
    if params.contains_key("cursor") {
        return Err((
            -32602,
            "semantic service tool catalogue has one page".into(),
        ));
    }
    let mut listed = host.map(SemanticServiceMcpHost::tools).unwrap_or_default();
    listed.extend(if edits_only { edit_tools() } else { tools() });
    Ok(json!({"tools": listed}))
}

fn tools() -> Vec<Value> {
    let mut all = vec![
        tool(
            "service__protocol",
            "Report the closed semantic service protocol, limits, and nonclaims.",
            json!({"type":"object","properties":{},"additionalProperties":false}),
        ),
        tool(
            "workspace__status",
            "Report the retained active generation without acquiring authority.",
            json!({"type":"object","properties":{},"additionalProperties":false}),
        ),
        tool(
            "workspace__query",
            "Run one canonical Universal Semantic Query v1 string against the retained generation.",
            one_string_schema("query"),
        ),
        tool(
            "workspace__index_query",
            "Run one canonical retained semantic index query string against the retained generation.",
            one_string_schema("query"),
        ),
        tool(
            "workspace__history_query",
            "Run one canonical revision-bound query over successful transaction-validation and refresh outcomes.",
            one_string_schema("query"),
        ),
        tool(
            "workspace__validate_transaction",
            "Validate one canonical Universal Semantic Transaction v1 string without adopting its candidate.",
            one_string_schema("transaction"),
        ),
        tool(
            "workspace__validate_transaction_v2",
            "Validate one canonical Universal Semantic Transaction v2 ReplaceExpression string without adopting its candidate.",
            one_string_schema("transaction"),
        ),
        tool(
            "workspace__validate_transaction_v2_workflow",
            "Validate an ordered sequence of canonical Universal Semantic Transaction v2 ReplaceExpression strings as one multi-file workflow, each step reselected against the revision its predecessor produced, without adopting its candidate.",
            json!({
                "type":"object",
                "properties":{
                    "steps":{"type":"array","minItems":1,"maxItems":MAX_SEMANTIC_TRANSACTION_V2_WORKFLOW_STEPS,"items":{"type":"string"}}
                },
                "required":["steps"],
                "additionalProperties":false
            }),
        ),
        tool(
            "workspace__patch_receipt",
            "Render one compact compiler-owned patch receipt from a canonical v1 transaction and exact candidate selector.",
            receipt_schema(&["transaction", "candidate_digest"]),
        ),
        tool(
            "workspace__verify_patch_receipt",
            "Independently replay a canonical v1 transaction before exact patch-receipt verification.",
            receipt_schema(&["transaction", "candidate_digest", "receipt"]),
        ),
        tool(
            "workspace__patch_receipt_refusal",
            "Render the compiler-owned refusal receipt for a stale candidate selector.",
            receipt_schema(&["transaction", "requested_candidate_digest"]),
        ),
        tool(
            "workspace__verify_patch_receipt_refusal",
            "Independently recompute a stale-selector refusal receipt.",
            receipt_schema(&["transaction", "requested_candidate_digest", "receipt"]),
        ),
        tool(
            "workspace__patch_receipt_evidence_summary",
            "List closed retained compiler evidence families for one exact candidate; it accepts no paths or evidence documents.",
            receipt_schema(&["transaction", "candidate_digest"]),
        ),
        tool(
            "workspace__patch_receipt_evidence_page",
            "Page one compiler-owned retained evidence family using its exact handle and cursor.",
            json!({"type":"object","properties":{"transaction":{"type":"string"},"candidate_digest":{"type":"string"},"evidence_id":{"type":"string","enum":["candidate","declaration_catalog","contract_delta","ownership_delta"]},"handle":{"type":"string"},"cursor":{"type":["string","null"],"maxLength":128},"page_size":{"type":"integer","minimum":1,"maximum":128},"max_bytes":{"type":"integer","minimum":1024,"maximum":1048576}},"required":["transaction","candidate_digest","evidence_id","handle","cursor","page_size","max_bytes"],"additionalProperties":false}),
        ),
        tool(
            "workspace__compare_patch_receipts",
            "Independently replay and verify two compact receipts before rendering a descriptive comparison.",
            receipt_schema(&[
                "left_transaction",
                "left_candidate_digest",
                "left_receipt",
                "right_transaction",
                "right_candidate_digest",
                "right_receipt",
            ]),
        ),
        tool(
            "workspace__compare_patch_receipt_set",
            "Independently replay and verify an ordered set of 2 through 16 compact receipts before rendering a descriptive comparison.",
            json!({"type":"object","properties":{"receipts":{"type":"array","minItems":2,"maxItems":16,"items":{"type":"object","properties":{"transaction":{"type":"string","maxLength":65536},"candidate_digest":{"type":"string","maxLength":4096},"receipt":{"type":"string","maxLength":8192}},"required":["transaction","candidate_digest","receipt"],"additionalProperties":false}}},"required":["receipts"],"additionalProperties":false}),
        ),
        tool(
            "workspace__compact_projection",
            "Compact one existing authoritative projection selected from the exact retained workspace generation. Source labels select retained Project bytes only; they are not host paths.",
            json!({
                "type":"object",
                "properties":{
                    "expected_workspace_revision":{"type":"string","maxLength":4096},
                    "profile":{"type":"string","maxLength":4096,"enum":["full-graph","agent-context-v2","task-context-v1","api-surface-v8-owned-data","candidate-semantic-delta-catalog","agent-definition-graph"]},
                    "encoding":{"type":"string","enum":["text","binary","model-text"]},
                    "source_path":{"type":"string","maxLength":4096},
                    "root":{"type":"string","maxLength":4096},
                    "candidate_capsule":{"type":"string","maxLength":67108864},
                    "agent_id":{"type":"string","maxLength":4096}
                },
                "required":["expected_workspace_revision","profile","encoding"],
                "additionalProperties":false
            }),
        ),
        tool(
            "workspace__refresh",
            "Refresh from caller-owned canonical manifest and source bytes. Source paths are Project-relative identities, never host path selectors.",
            json!({
                "type":"object",
                "properties":{
                    "expected_workspace_revision":{"type":"string"},
                    "manifest":{"type":"string","maxLength":65536},
                    "sources":{"type":"array","maxItems":MAX_SOURCES,"items":{"type":"object","properties":{"path":{"type":"string"},"source":{"type":"string"}},"required":["path","source"],"additionalProperties":false}}
                },
                "required":["expected_workspace_revision","manifest","sources"],
                "additionalProperties":false
            }),
        ),
        tool(
            "workspace__refresh_edits",
            "Refresh retained sources using original-byte UTF-8 edits bound to the active workspace revision.",
            refresh_edits_schema(),
        ),
    ];
    all.extend(edit_tools());
    all
}

fn edit_tools() -> Vec<Value> {
    vec![
        tool(
            EDIT_STATUS,
            "Read the active revision and latest refresh receipt digest without returning a full snapshot.",
            json!({"type":"object","properties":{},"required":[],"additionalProperties":false}),
        ),
        tool(
            EDIT_APPLY,
            "Apply retained-source edits and return the new revision, reuse flag and receipt digest.",
            refresh_edits_schema(),
        ),
        tool(
            EDIT_RECEIPT,
            "Recover the full latest refresh result by its exact revision and receipt digest.",
            json!({"type":"object","properties":{"expected_workspace_revision":{"type":"string"},"receipt_digest":{"type":"string"}},"required":["expected_workspace_revision","receipt_digest"],"additionalProperties":false}),
        ),
    ]
}

fn refresh_edits_schema() -> Value {
    json!({
        "type":"object",
        "properties":{
            "expected_workspace_revision":{"type":"string"},
            "edits":{"type":"array","minItems":1,"maxItems":crate::semantic_service_transport::MAX_EDITS,"items":{
                "type":"object",
                "properties":{"path":{"type":"string"},"start":{"type":"integer","minimum":0,"maximum":crate::project::MAX_TOTAL_SOURCE_BYTES},"end":{"type":"integer","minimum":0,"maximum":crate::project::MAX_TOTAL_SOURCE_BYTES},"text":{"type":"string"}},
                "required":["path","start","end","text"],"additionalProperties":false
            }}
        },
        "required":["expected_workspace_revision","edits"],
        "additionalProperties":false
    })
}

fn tool(name: &str, description: &str, input_schema: Value) -> Value {
    json!({"name":name,"description":description,"inputSchema":input_schema})
}

fn one_string_schema(name: &str) -> Value {
    let mut properties = Map::new();
    properties.insert(name.to_owned(), json!({"type":"string"}));
    json!({"type":"object","properties":properties,"required":[name],"additionalProperties":false})
}

fn receipt_schema(required: &[&str]) -> Value {
    let mut properties = Map::new();
    for field in required {
        properties.insert((*field).to_owned(), json!({"type":"string"}));
    }
    json!({"type":"object","properties":properties,"required":required,"additionalProperties":false})
}

fn tool_method(name: &str, edits_only: bool) -> Option<&'static str> {
    match name {
        EDIT_STATUS => Some("workspace/status-brief"),
        EDIT_APPLY => Some("workspace/refresh-edits-brief"),
        EDIT_RECEIPT => Some("workspace/refresh-receipt"),
        _ if edits_only => None,
        "service__protocol" => Some("service/protocol"),
        "workspace__status" => Some("workspace/status"),
        "workspace__query" => Some("workspace/query"),
        "workspace__index_query" => Some("workspace/index-query"),
        "workspace__history_query" => Some("workspace/history-query"),
        "workspace__validate_transaction" => Some("workspace/validate-transaction"),
        "workspace__validate_transaction_v2" => Some("workspace/validate-transaction-v2"),
        "workspace__validate_transaction_v2_workflow" => {
            Some("workspace/validate-transaction-v2-workflow")
        }
        "workspace__patch_receipt" => Some("workspace/patch-receipt"),
        "workspace__verify_patch_receipt" => Some("workspace/verify-patch-receipt"),
        "workspace__patch_receipt_refusal" => Some("workspace/patch-receipt-refusal"),
        "workspace__verify_patch_receipt_refusal" => Some("workspace/verify-patch-receipt-refusal"),
        "workspace__patch_receipt_evidence_summary" => {
            Some("workspace/patch-receipt-evidence-summary")
        }
        "workspace__patch_receipt_evidence_page" => Some("workspace/patch-receipt-evidence-page"),
        "workspace__compare_patch_receipts" => Some("workspace/compare-patch-receipts"),
        "workspace__compare_patch_receipt_set" => Some("workspace/compare-patch-receipt-set"),
        "workspace__compact_projection" => Some("workspace/compact-projection"),
        "workspace__refresh" => Some("workspace/refresh"),
        "workspace__refresh_edits" => Some("workspace/refresh-edits"),
        _ => None,
    }
}

fn read_frame<R: BufRead>(input: &mut R) -> io::Result<Option<Vec<u8>>> {
    let mut frame = Vec::new();
    loop {
        let available = input.fill_buf()?;
        if available.is_empty() {
            return if frame.is_empty() {
                Ok(None)
            } else {
                Ok(Some(frame))
            };
        }
        let newline = available.iter().position(|byte| *byte == b'\n');
        let used = newline.map_or(available.len(), |index| index + 1);
        let content = newline.map_or(available, |index| &available[..index]);
        if frame.len().saturating_add(content.len()) <= MAX_SEMANTIC_SERVICE_MCP_REQUEST_BYTES {
            frame.extend_from_slice(content);
        } else {
            frame.resize(MAX_SEMANTIC_SERVICE_MCP_REQUEST_BYTES + 1, 0);
        }
        input.consume(used);
        if newline.is_some() {
            return Ok(Some(frame));
        }
    }
}
