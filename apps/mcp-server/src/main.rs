//! MCP server over standard input and output.
//!
//! Every tool is one `sim-api` operation: its name, schemas and behaviour come
//! from that crate, and this binary only speaks the protocol. Standard output
//! carries protocol messages and nothing else; diagnostics go to standard error.

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use clap::Parser;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation,
    InitializeResult, ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig,
    Tool, ToolAnnotations,
};
use rmcp::service::{RequestContext, RoleServer};
use rmcp::transport::async_rw::AsyncRwTransport;
use rmcp::{ErrorData, ServerHandler, ServiceExt};
use serde_json::Value;
use sim_api::{Api, ApiError, ErrorCode, FileAccess, Limits, OPERATIONS, Operation, Request};

/// Room for the JSON-RPC envelope around the arguments of one request.
const ENVELOPE_BYTES: usize = 4 * 1024;

#[derive(Parser)]
#[command(
    version,
    about = "MCP server of the simulator, over standard input and output"
)]
struct Arguments {
    /// The only directory from which maps and scenarios may be read. Without
    /// it, no file is read and content must be sent inline.
    #[arg(long, value_name = "DIR")]
    root: Option<PathBuf>,
}

struct Server {
    api: Arc<Mutex<Api>>,
    /// Set once the client is gone, to stop any simulation still running.
    closed: Arc<AtomicBool>,
}

fn tool(operation: &Operation) -> Result<Tool, ErrorData> {
    let object = |schema: Value| match schema {
        Value::Object(object) => Ok(Arc::new(object)),
        _ => Err(ErrorData::internal_error("a schema is not an object", None)),
    };
    Ok(Tool::new(
        operation.name,
        operation.summary,
        object(operation.input_schema())?,
    )
    .with_raw_output_schema(object(operation.output_schema())?)
    .with_annotations(ToolAnnotations::new().read_only(!operation.mutates)))
}

/// A refusal by the application layer, reported to the model as a tool error.
fn refusal(error: &ApiError) -> CallToolResult {
    let text = serde_json::to_string(error).unwrap_or_else(|_| error.message.clone());
    CallToolResult::error(vec![ContentBlock::text(text)])
}

impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        InitializeResult::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("carsym-sim", env!("CARGO_PKG_VERSION")))
            .with_instructions(
                "Headless driving simulator. Call get_capabilities for limits and limitations. \
                 create_world returns a session_id; spawn_actor, control_vehicle and \
                 advance_simulation act on it. run_scenario runs a whole experiment at once.",
            )
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let tools = OPERATIONS.iter().map(tool).collect::<Result<_, _>>()?;
        Ok(ListToolsResult::with_all_items(tools))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let name = request.name.into_owned();
        if !OPERATIONS.iter().any(|operation| operation.name == name) {
            return Err(ErrorData::invalid_params(
                format!("unknown tool `{name}`"),
                None,
            ));
        }
        let arguments = Value::Object(request.arguments.unwrap_or_default());
        let api = Arc::clone(&self.api);
        let closed = Arc::clone(&self.closed);
        let cancellation = context.ct;
        // Simulating is CPU bound: keep the protocol loop free to read
        // cancellations meanwhile.
        let work = tokio::task::spawn_blocking(move || {
            let request = Request::parse(&name, arguments)?;
            // A poisoned lock means an earlier request panicked; say so instead
            // of trusting the state it left.
            let mut api = api.lock().map_err(|_: PoisonError<_>| {
                ApiError::new(ErrorCode::Internal, "an earlier request failed, restart")
            })?;
            let cancel = || cancellation.is_cancelled() || closed.load(Ordering::Relaxed);
            if cancel() {
                return Err(ApiError::new(ErrorCode::Internal, "cancelled"));
            }
            api.execute_cancellable(request, &cancel)
        });
        let outcome = work
            .await
            .map_err(|error| ErrorData::internal_error(error.to_string(), None))?;
        let result = match outcome {
            Ok(response) => CallToolResult::structured(
                serde_json::to_value(response)
                    .map_err(|error| ErrorData::internal_error(error.to_string(), None))?,
            ),
            Err(error) => refusal(&error),
        };
        Ok(result.into())
    }
}

async fn serve(files: FileAccess) -> Result<(), Box<dyn std::error::Error>> {
    let limits = Limits::default();
    let closed = Arc::new(AtomicBool::new(false));
    let server = Server {
        api: Arc::new(Mutex::new(Api::new(limits, files))),
        closed: Arc::clone(&closed),
    };
    let transport = AsyncRwTransport::new_server(tokio::io::stdin(), tokio::io::stdout())
        .with_max_line_length(limits.max_request_bytes + ENVELOPE_BYTES);
    let service = server.serve(transport).await?;
    let ended = service.waiting().await;
    closed.store(true, Ordering::Relaxed);
    ended?;
    Ok(())
}

#[tokio::main]
async fn main() -> ExitCode {
    let arguments = Arguments::parse();
    let files = match arguments.root.as_deref().map(FileAccess::root) {
        None => Ok(FileAccess::Disabled),
        Some(files) => files,
    };
    let outcome = match files {
        Ok(files) => serve(files).await,
        Err(error) => Err(format!("invalid --root: {error}").into()),
    };
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("sim-mcp-server: {error}");
            ExitCode::FAILURE
        }
    }
}
