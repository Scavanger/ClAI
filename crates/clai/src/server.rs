//! MCP server.

use rmcp::ServerHandler;
use rmcp::model::{Implementation, ServerCapabilities, ServerConfig};

/// Handles the requests of one MCP client.
pub struct Server;

impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::default())
            .with_server_info(Implementation::new("clai", env!("CARGO_PKG_VERSION")))
    }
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
    let serving = tokio::spawn(rmcp::serve_server(Server, tokio::io::split(server)));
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
