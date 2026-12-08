//! MCP server over standard input and output.
//!
//! Every tool is one `sim-api` operation: its name, schemas and behaviour come
//! from that crate, and this binary only speaks the protocol. Standard output
//! carries protocol messages and nothing else; diagnostics go to standard error.

mod queue;

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use clap::Parser;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, CustomRequest,
    CustomResult, ErrorCode, Implementation, InitializeResult, ListToolsResult,
    PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool, ToolAnnotations,
};
use rmcp::service::{RequestContext, RoleServer};
use rmcp::transport::async_rw::AsyncRwTransport;
use rmcp::{ErrorData, ServerHandler, ServiceExt};
use serde_json::Value;
use sim_api::{Api, ApiError, FileAccess, Limits, OPERATIONS, Operation};

use crate::queue::{InOrder, Queue, Ticket};

/// Room for the JSON-RPC envelope around the arguments of one request.
const ENVELOPE_BYTES: usize = 4 * 1024;

#[derive(Parser)]
#[command(
    version,
    about = "MCP server of the simulator, over standard input and output"
)]
struct Arguments {
    /// The only directory in which files may be named: maps, scenarios and
    /// packages are read from it, and new packages written into it. Without it,
    /// no named file is touched and content must be sent inline.
    #[arg(long, value_name = "DIR")]
    root: Option<PathBuf>,
}

struct Server {
    queue: Queue,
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

    /// A `tools/call` whose parameters do not parse, such as arguments that are
    /// not an object, arrives here; the default answer would be "not found".
    async fn on_custom_request(
        &self,
        request: CustomRequest,
        _context: RequestContext<RoleServer>,
    ) -> Result<CustomResult, ErrorData> {
        Err(if request.method == "tools/call" {
            ErrorData::invalid_params("`name` must be a string and `arguments` an object", None)
        } else {
            ErrorData::new(ErrorCode::METHOD_NOT_FOUND, request.method, None)
        })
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
        // Nothing may be awaited between the arrival of the call and this.
        let queued = self.queue.submit(name, arguments, context.ct);
        if let Some(ticket) = context.extensions.get::<Ticket>() {
            ticket.release();
        }
        // Simulating is CPU bound and runs on the worker, which keeps the
        // protocol loop free to read cancellations meanwhile.
        let outcome = match queued {
            Ok(reply) => reply.await.unwrap_or_else(|_| Err(queue::stopped())),
            Err(refused) => Err(refused),
        };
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
        queue: Queue::start(Api::new(limits, files), Arc::clone(&closed))?,
    };
    let transport = AsyncRwTransport::new_server(tokio::io::stdin(), tokio::io::stdout())
        .with_max_line_length(limits.max_request_bytes + ENVELOPE_BYTES);
    let service = server.serve(InOrder::new(transport)).await?;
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
