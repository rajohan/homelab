use super::{App, Caller};
use axum::{
    Router,
    body::{Body, to_bytes},
    extract::Request,
    http::{Method, StatusCode, request::Parts},
    middleware::{self, Next},
    response::{IntoResponse, Response},
};
use rmcp::model::{
    GetSkillRequestParams, GetSkillResult, ListResourcesResult, ListSkillsResult,
    ReadResourceDirectoryRequestParams, ReadResourceDirectoryResult,
    ReadResourceRequestParams, ReadResourceResponse,
};
use rmcp::{
    ErrorData, RoleServer, ServerHandler,
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, Implementation,
        ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
    },
    service::RequestContext,
    transport::streamable_http_server::{
        StreamableHttpServerConfig, StreamableHttpService,
        session::local::LocalSessionManager,
    },
};
use serde_json::{Value, json};
use std::sync::Arc;
mod outputs;

const TOOLS: &[(&str, &str)] = &[
    (
        "tasks.list",
        "Find tasks by title, #number or board column. For the next page, pass nextCursor unchanged as before and keep the same filters.",
    ),
    ("tasks.read", "Read one task by ID or number."),
    (
        "tasks.references",
        "Resolve a batch of existing task numbers.",
    ),
    ("tasks.create", "Create a task on your board."),
    (
        "tasks.update",
        "Update a task or move it to a different column.",
    ),
    ("tasks.delete", "Delete the selected version of a task."),
    (
        "tasks.progress",
        "Read task progress. Only comments you can change have a non-null revision.",
    ),
    (
        "tasks.changeProgress",
        "Edit or delete your own comment using its current revision from tasks_progress. Task outcomes and system receipts are permanent.",
    ),
    (
        "tasks.addProgress",
        "Add a progress note to an operator-owned task.",
    ),
    (
        "calendar.list",
        "List appointments that overlap a range in an IANA time zone.",
    ),
    ("calendar.get", "Read one appointment by ID."),
    (
        "calendar.create",
        "Create a calendar appointment or timed maintenance window. Plan maintenance before it starts. It holds matching outage notifications for exact inventory hosts and services. To defer investigation too, choose current noncritical rules. A window never authorizes the work.",
    ),
    (
        "calendar.update",
        "Update a specific version of an appointment.",
    ),
    (
        "calendar.delete",
        "Delete a specific version of an appointment.",
    ),
];

#[derive(Clone)]
pub(super) struct Homelab(Arc<App>);

/// Describe accepted JSON, including optional fields and deserialization defaults.
pub(crate) fn input_schema<T: schemars::JsonSchema>() -> Value {
    inline_schema::<T>(
        schemars::generate::SchemaSettings::draft2020_12().for_deserialize(),
    )
}

/// Describe the JSON Rust serializes, including required nullable output fields.
pub(crate) fn serialized_schema<T: schemars::JsonSchema>() -> Value {
    inline_schema::<T>(schemars::generate::SchemaSettings::draft2020_12().for_serialize())
}

fn inline_schema<T: schemars::JsonSchema>(
    mut settings: schemars::generate::SchemaSettings,
) -> Value {
    settings.inline_subschemas = true;
    settings.meta_schema = None;
    settings
        .into_generator()
        .into_root_schema_for::<T>()
        .to_value()
}

/// A tool always takes an object. Move the schema into the catalog once.
pub(crate) fn parameters(schema: Value) -> serde_json::Map<String, Value> {
    let Value::Object(fields) = schema else {
        panic!("tool input must be an object");
    };
    fields
}

pub(crate) fn typed_tool<T: schemars::JsonSchema>(
    name: &'static str,
    description: &'static str,
) -> Tool {
    Tool::new(
        name,
        description,
        parameters(schemars::schema_for!(T).to_value()),
    )
}

fn tool(op: &str, description: &'static str) -> Tool {
    let schema = if op.starts_with("tasks.") {
        super::tasks::schema(op)
    } else {
        super::calendar::schema(op)
    };
    Tool::new(op.replace('.', "_"), description, parameters(schema))
}

fn caller(context: &RequestContext<RoleServer>) -> Result<Caller, ErrorData> {
    context
        .extensions
        .get::<Parts>()
        .and_then(|parts| parts.extensions.get::<Caller>())
        .cloned()
        .ok_or_else(|| {
            ErrorData::invalid_params("Authenticated MCP transport required.", None)
        })
}

pub(crate) fn catalog() -> &'static [(String, Tool)] {
    static TOOLS_BY_OPERATION: std::sync::LazyLock<Vec<(String, Tool)>> =
        std::sync::LazyLock::new(|| {
            let mut entries: Vec<_> = TOOLS
                .iter()
                .map(|&(op, description)| (op.to_owned(), tool(op, description)))
                .collect();
            for catalog in [
                crate::ops::catalog(),
                crate::system::catalog(),
                crate::automation::catalog(),
                crate::companion::catalog(),
                crate::browser::catalog(),
                crate::mira::catalog(),
            ] {
                entries.extend(
                    catalog
                        .into_iter()
                        .map(|tool| (tool.name.to_string(), tool)),
                );
            }
            for (op, tool) in &mut entries {
                if let Some(schema) = outputs::schema(op) {
                    tool.output_schema = Some(Arc::new(outputs::envelope(schema)));
                }
            }
            entries
        });
    &TOOLS_BY_OPERATION
}

pub(super) fn operation(name: &str) -> Option<&'static str> {
    catalog()
        .iter()
        .find(|(_, tool)| tool.name == name)
        .map(|(op, _)| op.as_str())
}

impl ServerHandler for Homelab {
    fn get_info(&self) -> ServerConfig {
        let mut capabilities = ServerCapabilities::builder()
            .enable_tools()
            .enable_resources()
            .enable_skills_with_directory_read()
            .build();
        capabilities
            .extensions
            .get_or_insert_with(Default::default)
            .insert(crate::events::EXTENSION.into(), Default::default());
        ServerConfig::new(capabilities)
            .with_server_info(Implementation::new("homelab", env!("CARGO_PKG_VERSION")))
    }
    async fn on_custom_request(
        &self,
        request: rmcp::model::CustomRequest,
        context: RequestContext<RoleServer>,
    ) -> Result<rmcp::model::CustomResult, ErrorData> {
        let mut result =
            crate::events::request(&self.0.pool, &caller(&context)?, request).await?;
        // rmcp versions its built-in results; extension result objects are returned verbatim.
        if context.protocol_version().is_some_and(|version| {
            version.as_str() >= rmcp::model::ProtocolVersion::V_2026_07_28.as_str()
        }) {
            result.0["resultType"] = "complete".into();
        }
        Ok(result)
    }
    async fn list_skills(
        &self,
        _params: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<ListSkillsResult, ErrorData> {
        crate::skill_resources::list(&self.0, &caller(&context)?).await
    }
    async fn get_skill(
        &self,
        params: GetSkillRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<GetSkillResult, ErrorData> {
        crate::skill_resources::get(&self.0, &caller(&context)?, &params.uri).await
    }
    async fn list_resources(
        &self,
        _params: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, ErrorData> {
        let mut result =
            crate::skill_resources::roots(&self.0, &caller(&context)?).await?;
        result.resources.push(
            rmcp::model::Resource::new(crate::events::POSITIONS_URI, "Event positions")
                .with_mime_type("application/json"),
        );
        Ok(result)
    }
    async fn read_resource_directory(
        &self,
        params: ReadResourceDirectoryRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceDirectoryResult, ErrorData> {
        crate::skill_resources::directory(&self.0, &caller(&context)?, &params.uri).await
    }
    async fn list_resource_templates(
        &self,
        _params: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<rmcp::model::ListResourceTemplatesResult, ErrorData> {
        Ok(crate::attachments::resources::templates(&caller(&context)?))
    }
    async fn read_resource(
        &self,
        params: ReadResourceRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, ErrorData> {
        let caller = caller(&context)?;
        if let Some(resource) =
            crate::attachments::resources::resolve(&self.0.pool, &caller, &params.uri)
                .await
        {
            return resource.map(Into::into);
        }
        if params.uri == crate::events::POSITIONS_URI {
            let positions = crate::events::positions(&self.0.pool, &caller).await?;
            let item =
                rmcp::model::ResourceContents::text(positions.to_string(), params.uri)
                    .with_mime_type("application/json");
            return Ok(rmcp::model::ReadResourceResult::new(vec![item])
                .with_ttl_ms(0)
                .with_cache_scope(rmcp::model::CacheScope::Private)
                .into());
        }
        crate::skill_resources::read(&self.0, &caller, &params.uri)
            .await
            .map(Into::into)
    }
    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let caller = caller(&context)?;
        Ok(ListToolsResult::with_all_items(
            catalog()
                .iter()
                .filter(|(op, _)| caller.allows(op))
                .map(|(op, tool)| {
                    let mut tool = tool.clone();
                    if let Caller::Automation(machine) = &caller
                        && let Some(actions) = machine.actions(op)
                    {
                        Arc::make_mut(&mut tool.input_schema)
                            .get_mut("properties")
                            .expect("lifecycle input properties")["action"] =
                            json!({"type": "string", "enum": actions});
                        tool.description = Some(
                            "Apply a permitted action to the selected version.".into(),
                        );
                    }
                    tool
                })
                .collect(),
        ))
    }
    fn get_tool(&self, name: &str) -> Option<Tool> {
        catalog()
            .iter()
            .find(|(_, tool)| tool.name == name)
            .map(|(_, tool)| tool.clone())
    }
    async fn call_tool(
        &self,
        r: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let op = operation(&r.name)
            .ok_or_else(|| ErrorData::invalid_params("Unknown Homelab tool.", None))?;
        let input = Value::Object(r.arguments.unwrap_or_default());
        if let Some(ticket) = context
            .extensions
            .get::<Parts>()
            .and_then(|parts| parts.extensions.get::<crate::mira::dashboard::Ticket>())
        {
            return Ok(reply(ticket.invoke(&self.0, op, input).await, true));
        }
        let caller = caller(&context)?;
        // The dashboard reads only the structured result. Other clients also get the
        // text copy MCP adds for clients that read only `content`.
        let browser = matches!(caller, Caller::Browser(_));
        let usage = match &caller {
            Caller::Automation(machine) => {
                Some((machine.clone(), caller.allows_input(op, &input)))
            }
            _ => None,
        };
        let result = self.0.call(caller, op, input).await;
        if let Some((machine, granted)) = usage {
            crate::automation::usage::record(
                &self.0.pool,
                &machine,
                op,
                granted,
                &result,
                None,
            )
            .await;
        }
        Ok(reply(result, browser))
    }
}

fn reply(result: Result<Value, crate::Error>, compact: bool) -> CallToolResponse {
    let (value, failed) = match result {
        Ok(value) => {
            let mut envelope = json!({});
            envelope["result"] = value;
            (envelope, false)
        }
        Err(e) => (json!({"status": e.0.as_u16(), "message": e.1}), true),
    };
    let result = match (compact, failed) {
        (true, false) => structured_only(CallToolResult::success(Vec::new()), value),
        (true, true) => structured_only(CallToolResult::error(Vec::new()), value),
        (false, false) => CallToolResult::structured(value),
        (false, true) => CallToolResult::structured_error(value),
    };
    result.into()
}

fn structured_only(mut result: CallToolResult, value: Value) -> CallToolResult {
    result.structured_content = Some(value);
    result
}

const REQUEST_BYTES: usize = 128 * 1024;
const LARGE_REQUEST_BYTES: usize = 950_000;
// A host report or operator-edited manual travels inside a JSON-RPC envelope.
const FRAMED_BYTES: usize = LARGE_REQUEST_BYTES + 4096;

fn larger_request_allowed(body: &[u8], caller: Option<&Caller>) -> bool {
    #[derive(serde::Deserialize)]
    struct Invocation<'a> {
        name: &'a str,
        arguments: &'a serde_json::value::RawValue,
    }
    #[derive(serde::Deserialize)]
    struct Envelope<'a> {
        method: &'a str,
        #[serde(borrow)]
        params: Invocation<'a>,
    }
    serde_json::from_slice::<Envelope<'_>>(body).is_ok_and(|rpc| {
        rpc.method == "tools/call"
            && match rpc.params.name {
                "ops_updates_publish" => {
                    caller.is_some_and(|actor| actor.allows("ops_updates_publish"))
                }
                "mira_knowledge_save" | "mira_knowledge_import" => {
                    matches!(caller, Some(Caller::Browser(_)))
                }
                _ => false,
            }
            && rpc.params.arguments.get().len() <= LARGE_REQUEST_BYTES
    })
}

async fn limit_request(request: Request, next: Next) -> Response {
    if request.method() != Method::POST {
        return next.run(request).await;
    }
    let (parts, body) = request.into_parts();
    let caller = parts.extensions.get::<Caller>();
    let limit = if caller.is_some_and(|actor| {
        matches!(actor, Caller::Browser(_)) || actor.allows("ops_updates_publish")
    }) {
        FRAMED_BYTES
    } else {
        REQUEST_BYTES
    };
    let Ok(bytes) = to_bytes(body, limit).await else {
        return StatusCode::PAYLOAD_TOO_LARGE.into_response();
    };
    if bytes.len() > REQUEST_BYTES && !larger_request_allowed(&bytes, caller) {
        return StatusCode::PAYLOAD_TOO_LARGE.into_response();
    }
    next.run(Request::from_parts(parts, Body::from(bytes)))
        .await
}

pub(super) fn route(path: &str, app: Arc<App>, origin: Option<&url::Url>) -> Router {
    let mut config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_json_response(true)
        .with_max_request_body_bytes(FRAMED_BYTES);
    if let Some(origin) = origin {
        let host = &origin[url::Position::BeforeHost..url::Position::AfterPort];
        // Loopback developer tools may address the same listener by IPv4 or name.
        if !matches!(origin.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")) {
            config = config.with_allowed_hosts([host]);
        }
        config = config.with_allowed_origins([origin.origin().ascii_serialization()]);
    }
    let service = StreamableHttpService::new(
        move || Ok(Homelab(app.clone())),
        Arc::new(LocalSessionManager::default()),
        config,
    );
    Router::new()
        .route_service(path, service)
        .route_layer(middleware::from_fn(limit_request))
}
