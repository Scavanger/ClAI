//! MCP server on standard input and output.

use crate::run::Limits;
use crate::session::{Reply, Session};
use crate::tools;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use clai_script::Settings;
use rmcp::ServerHandler;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, ErrorData,
    Implementation, ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig,
};
use rmcp::service::{RequestContext, RoleServer};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Mutex;

#[derive(Debug, clap::Args)]
pub struct Options {
    /// Working directory, to which all paths of the agent are relative
    #[arg(long, value_name = "DIR")]
    dir: Option<PathBuf>,
    #[command(flatten)]
    limits: Limits,
}

/// Handles the requests of one MCP client.
pub struct Server {
    /// Lets waiting calls in one after the other, in the order in which they arrived.
    session: Arc<Mutex<Session>>,
}

impl Server {
    fn new(settings: Settings) -> Self {
        Self {
            session: Arc::new(Mutex::new(Session::new(settings))),
        }
    }
}

impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("clai", env!("CARGO_PKG_VERSION")))
            .with_instructions(tools::INSTRUCTIONS)
    }

    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(tools::definitions()))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let mut session = self.session.clone().lock_owned().await;
        let args = Value::Object(request.arguments.unwrap_or_default());
        let name = request.name.clone();
        // Scripts and images take a while, the connection has to stay responsive
        let work = tokio::task::spawn_blocking(move || session.call(&name, args));
        let result = match work.await {
            Ok(Some(result)) => result,
            Ok(None) => {
                let message = format!("there is no tool '{}'", request.name);
                return Err(ErrorData::invalid_params(message, None));
            }
            // The scene is only replaced as a whole, so it is still intact
            Err(_) => Err("internal error, the scene is unchanged".to_owned()),
        };
        Ok(respond(result).into())
    }
}

fn respond(result: Result<Reply, String>) -> CallToolResult {
    let reply = match result {
        Ok(reply) => reply,
        Err(message) => return CallToolResult::error(vec![ContentBlock::text(message)]),
    };
    let mut content = Vec::new();
    if !reply.text.is_empty() {
        content.push(ContentBlock::text(reply.text));
    }
    if let Some(png) = reply.image {
        content.push(ContentBlock::image(STANDARD.encode(png), "image/png"));
    }
    CallToolResult::success(content)
}

/// Serves one client until it closes the connection.
pub fn run(options: &Options) -> ExitCode {
    match serve(options) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            // The standard output belongs to the protocol
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

fn serve(options: &Options) -> Result<(), String> {
    let settings = options.limits.settings(&directory(options)?)?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| error.to_string())?;
    let result = runtime.block_on(async {
        let server = rmcp::serve_server(Server::new(settings), rmcp::transport::stdio());
        let running = server.await.map_err(|error| error.to_string())?;
        running.waiting().await.map_err(|error| error.to_string())?;
        Ok(())
    });
    // Nobody waits for a script that is still running
    runtime.shutdown_timeout(Duration::from_secs(1));
    result
}

/// The working directory. Some clients start servers in the root of the file system, where
/// scripts could reach every file.
fn directory(options: &Options) -> Result<PathBuf, String> {
    if let Some(directory) = &options.dir {
        return Ok(directory.clone());
    }
    let current = std::env::current_dir().map_err(|error| error.to_string())?;
    if current.parent().is_none() {
        let shown = current.display();
        return Err(format!(
            "started in '{shown}', choose a working directory with --dir"
        ));
    }
    Ok(Path::new(".").to_owned())
}

/// Performs the opening handshake with an in-memory client. Used by `clai doctor`.
pub fn self_check() -> Result<String, String> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?
        .block_on(handshake())
}

async fn handshake() -> Result<String, String> {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    let request = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2025-11-25",
            "capabilities": {},
            "clientInfo": { "name": "clai-doctor", "version": env!("CARGO_PKG_VERSION") }
        }
    });

    let (client, server) = tokio::io::duplex(64 * 1024);
    let serving = tokio::spawn(rmcp::serve_server(
        Server::new(Settings::default()),
        tokio::io::split(server),
    ));
    let (reader, mut writer) = tokio::io::split(client);
    writer
        .write_all(format!("{request}\n").as_bytes())
        .await
        .map_err(|e| e.to_string())?;
    let mut line = String::new();
    BufReader::new(reader)
        .read_line(&mut line)
        .await
        .map_err(|e| e.to_string())?;
    serving.abort();

    let reply: serde_json::Value = serde_json::from_str(&line).map_err(|e| e.to_string())?;
    let result = &reply["result"];
    match (
        result["serverInfo"]["name"].as_str(),
        result["protocolVersion"].as_str(),
    ) {
        (Some("clai"), Some(version)) => Ok(format!("protocol {version}")),
        _ => Err(format!("unexpected handshake reply: {}", line.trim())),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn self_check_passes() {
        super::self_check().unwrap();
    }
}
