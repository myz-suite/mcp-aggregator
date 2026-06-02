use std::net::SocketAddr;
use std::path::PathBuf;

use clap::Parser;
use log::info;

use mcp_aggregator::config::McpConfig;
use mcp_aggregator::http::start_http_server;
use mcp_aggregator::runtime::create_manager_from_config;

#[derive(Parser, Debug)]
#[command(name = "mcp-aggregator")]
#[command(about = "An aggregator that merges multiple MCP servers into a single streamable HTTP endpoint")]
struct Args {
    /// Path to MCP config file
    #[arg(short, long, default_value = "mcp.config.json")]
    config: PathBuf,

    /// HTTP listen address
    #[arg(short, long, default_value = "127.0.0.1:7812")]
    addr: SocketAddr,
}

#[tokio::main]
async fn main() {
    env_logger::init();

    let args = Args::parse();

    info!("MCP Aggregator starting...");
    info!("Config file: {:?}", args.config);
    info!("Listen address: {}", args.addr);

    let config = McpConfig::load_from_file(&args.config);
    let manager = create_manager_from_config(config, args.config);

    // Start all configured servers
    manager.start_all_servers().await;

    // Preload tools from all servers
    manager.preload_tools().await;

    info!("MCP Aggregator ready, starting HTTP server...");

    // Start HTTP server (this will block)
    start_http_server(manager, args.addr).await;
}
