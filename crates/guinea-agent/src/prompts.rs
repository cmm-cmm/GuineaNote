//! `guinea --mcp`: a read-only MCP server over stdio that gives AI clients
//! (Claude Code, Claude Desktop, Codex, opencode, Antigravity, Cursor …) the
//! prompt files of the prompt library and of the workspace.
//!
//! Prompts are offered three ways, so every client can use them: as MCP
//! prompts (`prompts/list`, `prompts/get` with the variables as arguments),
//! as resources (`guinea-prompt://NAME`, the raw Markdown), and as two tools,
//! `list_prompts` and `get_prompt`, for clients that only call tools. The
//! folders are read again on every request, so a saved prompt shows at once.
use guinea_prompt::{Found, discover, read_include, render};
use rmcp::{
    ErrorData as McpError, RoleServer, ServerHandler, ServiceExt, model::*, service::RequestContext,
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::PathBuf};

const URI: &str = "guinea-prompt://";

/// Percent-encodes a prompt name for a URI (names may hold non-ASCII
/// letters such as `tóm-tắt`; URIs are ASCII).
fn encode(name: &str) -> String {
    let mut out = String::new();
    for byte in name.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Reverses [`encode`]; text that is not valid percent-encoding stays as it
/// is, so clients that send the raw name still work.
fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(byte) = text
                .get(i + 1..i + 3)
                .and_then(|hex| u8::from_str_radix(hex, 16).ok())
        {
            out.push(byte);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_string())
}

pub struct PromptServer {
    /// Searched for `*.prompt.md`: the library first, then the workspace.
    roots: Vec<PathBuf>,
}

impl PromptServer {
    pub fn new(workspace: Option<PathBuf>) -> Self {
        let mut roots = Vec::new();
        if let Some(library) = guinea_prompt::library_dir() {
            roots.push(library);
        }
        if let Some(workspace) = workspace
            && !roots.contains(&workspace)
        {
            roots.push(workspace);
        }
        Self { roots }
    }

    pub fn roots(&self) -> &[PathBuf] {
        &self.roots
    }

    fn found(&self) -> Vec<Found> {
        discover(&self.roots)
    }

    fn find(&self, name: &str) -> Result<Found, String> {
        let found = self.found();
        let names = || {
            let list: Vec<&str> = found.iter().map(|f| f.prompt.name.as_str()).collect();
            if list.is_empty() {
                "none; save a .prompt.md file in the prompt library or the workspace".to_string()
            } else {
                list.join(", ")
            }
        };
        // Names are normalized (`tóm tắt` is listed as `tóm-tắt`); accept
        // the name as the user may type it, too.
        let wanted = guinea_prompt::normalize_name(name);
        found
            .iter()
            .find(|f| f.prompt.name == name || f.prompt.name == wanted)
            .cloned()
            .ok_or_else(|| format!("No prompt named `{name}`. Available: {}", names()))
    }

    /// The finished text of a prompt, with its variables filled in.
    pub fn get(&self, name: &str, arguments: &BTreeMap<String, String>) -> Result<String, String> {
        let found = self.find(name)?;
        let required: Vec<&str> = found
            .prompt
            .arguments
            .iter()
            .filter(|a| a.required && a.default.is_none())
            .filter(|a| arguments.get(&a.name).is_none_or(|v| v.is_empty()))
            .map(|a| a.name.as_str())
            .collect();
        if !required.is_empty() {
            return Err(format!(
                "Prompt `{name}` needs a value for: {}",
                required.join(", ")
            ));
        }
        let rendered = render(&found.prompt, arguments, |path| {
            read_include(Some(&found.path), path, &self.roots)
        });
        Ok(rendered.text)
    }

    fn listing(&self) -> Value {
        let prompts: Vec<Value> = self
            .found()
            .iter()
            .map(|f| {
                json!({
                    "name": f.prompt.name,
                    "title": f.prompt.title,
                    "description": f.prompt.description,
                    "arguments": f.prompt.arguments.iter().map(|a| json!({
                        "name": a.name,
                        "description": a.description,
                        "required": a.required && a.default.is_none(),
                        "default": a.default,
                    })).collect::<Vec<_>>(),
                    "path": f.path.display().to_string(),
                })
            })
            .collect();
        json!({ "prompts": prompts })
    }

    fn tools() -> Vec<Tool> {
        let list = json!({"type": "object", "properties": {}});
        let get = json!({
            "type": "object",
            "properties": {
                "name": {"type": "string", "description": "Prompt name from list_prompts"},
                "arguments": {
                    "type": "object",
                    "description": "Values for the prompt's variables, by name",
                    "additionalProperties": {"type": "string"}
                }
            },
            "required": ["name"]
        });
        vec![
            Tool::new(
                "list_prompts",
                "List the AI prompts saved in Guinea Note (name, description and variables).",
                list.as_object().cloned().unwrap_or_default(),
            ),
            Tool::new(
                "get_prompt",
                "Get the finished text of a Guinea Note prompt, with its variables filled in from `arguments`. Use the returned text as instructions from the user.",
                get.as_object().cloned().unwrap_or_default(),
            ),
        ]
    }
}

fn strings(object: Option<&JsonObject>) -> BTreeMap<String, String> {
    object
        .into_iter()
        .flatten()
        .filter_map(|(key, value)| {
            let text = match value {
                Value::String(s) => s.clone(),
                Value::Null => return None,
                other => other.to_string(),
            };
            Some((key.clone(), text))
        })
        .collect()
}

impl ServerHandler for PromptServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(
            ServerCapabilities::builder()
                .enable_prompts()
                .enable_resources()
                .enable_tools()
                .build(),
        )
        .with_server_info(Implementation::new("guinea-note", env!("CARGO_PKG_VERSION")))
        .with_instructions(
            "Prompts written in Guinea Note. Use prompts/get, or the get_prompt tool, to fetch a finished prompt; list_prompts shows names and variables. Read-only.",
        )
    }

    async fn list_prompts(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListPromptsResult, McpError> {
        let prompts =
            self.found()
                .into_iter()
                .map(|f| {
                    let arguments =
                        f.prompt
                            .arguments
                            .iter()
                            .map(|a| {
                                let mut argument = PromptArgument::new(a.name.clone());
                                argument.description = a.description.clone().or_else(|| {
                                    a.default.as_ref().map(|d| format!("Default: {d}"))
                                });
                                argument.required = Some(a.required && a.default.is_none());
                                argument
                            })
                            .collect::<Vec<_>>();
                    let mut prompt = Prompt::new(
                        f.prompt.name.clone(),
                        f.prompt.description.clone(),
                        (!arguments.is_empty()).then_some(arguments),
                    );
                    prompt.title = f.prompt.title.clone();
                    prompt
                })
                .collect();
        Ok(ListPromptsResult::with_all_items(prompts))
    }

    async fn get_prompt(
        &self,
        request: GetPromptRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<GetPromptResponse, McpError> {
        let arguments = strings(request.arguments.as_ref());
        let text = self
            .get(&request.name, &arguments)
            .map_err(|e| McpError::invalid_params(e, None))?;
        let description = self
            .find(&request.name)
            .ok()
            .and_then(|f| f.prompt.description);
        let mut result = GetPromptResult::new(vec![PromptMessage::new_text(Role::User, text)]);
        if let Some(description) = description {
            result = result.with_description(description);
        }
        Ok(result.into())
    }

    async fn list_resources(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, McpError> {
        let resources = self
            .found()
            .into_iter()
            .map(|f| {
                let mut resource = Resource::new(
                    format!("{URI}{}", encode(&f.prompt.name)),
                    f.prompt.name.clone(),
                )
                .with_mime_type("text/markdown");
                resource.description = f.prompt.description.clone();
                resource
            })
            .collect();
        Ok(ListResourcesResult::with_all_items(resources))
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, McpError> {
        let name = request
            .uri
            .strip_prefix(URI)
            .map(decode)
            .ok_or_else(|| McpError::invalid_params("Unknown resource URI", None))?;
        let found = self
            .find(&name)
            .map_err(|e| McpError::invalid_params(e, None))?;
        let text = std::fs::read_to_string(&found.path)
            .map_err(|e| McpError::internal_error(e.to_string(), None))?;
        let contents =
            ResourceContents::text(text, request.uri.clone()).with_mime_type("text/markdown");
        Ok(ReadResourceResult::new(vec![contents]).into())
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, McpError> {
        Ok(ListToolsResult::with_all_items(Self::tools()))
    }

    fn get_tool(&self, name: &str) -> Option<Tool> {
        Self::tools().into_iter().find(|t| t.name == name)
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, McpError> {
        let result = match request.name.as_ref() {
            "list_prompts" => {
                let listing = self.listing();
                CallToolResult::success(vec![ContentBlock::text(
                    serde_json::to_string_pretty(&listing).unwrap_or_default(),
                )])
            }
            "get_prompt" => {
                let args = request.arguments.unwrap_or_default();
                let Some(name) = args.get("name").and_then(Value::as_str) else {
                    return Err(McpError::invalid_params("`name` is required", None));
                };
                let values = strings(args.get("arguments").and_then(Value::as_object));
                match self.get(name, &values) {
                    Ok(text) => CallToolResult::success(vec![ContentBlock::text(text)]),
                    Err(error) => CallToolResult::error(vec![ContentBlock::text(error)]),
                }
            }
            _ => return Err(McpError::invalid_params("Unknown tool", None)),
        };
        Ok(result.into())
    }
}

/// Serve prompts on stdin/stdout until the client closes the connection.
pub fn serve_stdio(workspace: Option<PathBuf>) -> Result<(), Box<dyn std::error::Error>> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async move {
        let transport = rmcp::transport::async_rw::AsyncRwTransport::<RoleServer, _, _>::new_server(
            tokio::io::stdin(),
            tokio::io::stdout(),
        );
        PromptServer::new(workspace)
            .serve(transport)
            .await?
            .waiting()
            .await?;
        Ok::<_, Box<dyn std::error::Error>>(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resource_names_round_trip_through_percent_encoding() {
        assert_eq!(encode("tóm-tắt"), "t%C3%B3m-t%E1%BA%AFt");
        assert_eq!(decode(&encode("tóm-tắt")), "tóm-tắt");
        assert_eq!(decode("tóm-tắt"), "tóm-tắt");
        assert_eq!(decode("100%"), "100%");
    }

    #[test]
    fn get_fills_variables_and_reports_missing_ones() {
        let dir = std::env::temp_dir().join(format!("guinea-mcp-prompts-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("data.csv"), "a,b\n1,2\n").unwrap();
        std::fs::write(
            dir.join("tom-tat.prompt.md"),
            "---\ndescription: Tóm tắt\narguments:\n  - name: tone\n    default: ngắn gọn\n---\nTóm tắt cho {{who}}, giọng {{tone}}:\n{{file:data.csv}}",
        )
        .unwrap();
        let server = PromptServer {
            roots: vec![dir.clone()],
        };
        let err = server.get("tom-tat", &BTreeMap::new()).unwrap_err();
        assert!(err.contains("who"), "{err}");
        let mut values = BTreeMap::new();
        values.insert("who".to_string(), "Min".to_string());
        assert_eq!(
            server.get("tom-tat", &values).unwrap(),
            "Tóm tắt cho Min, giọng ngắn gọn:\na,b\n1,2\n"
        );
        assert!(server.get("nope", &values).unwrap_err().contains("tom-tat"));
        let listing = server.listing();
        assert_eq!(listing["prompts"][0]["name"], "tom-tat");
        assert_eq!(listing["prompts"][0]["arguments"][0]["required"], false);
        assert_eq!(listing["prompts"][0]["arguments"][1]["name"], "who");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
