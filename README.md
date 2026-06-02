# mcp-aggregator

An aggregator that merges multiple MCP (Model Context Protocol) servers into a single streamable HTTP endpoint.

## Features

- **Multi-server support**: Merge multiple MCP servers (stdio and HTTP) into one endpoint
- **Tool routing**: Automatic tool name prefixing and aliasing
- **Session management**: Per-session tool mapping for proper request routing
- **Health monitoring**: Automatic health checks for HTTP upstream servers
- **Streamable HTTP**: Single `/mcp` endpoint supporting JSON-RPC over HTTP

## Installation

### From releases

Download the latest binary for your platform from [GitHub Releases](https://github.com/myz-suite/mcp-aggregator/releases).

### From source

```bash
cargo install --path .
```

## Usage

### Configuration

Create a `mcp.config.json` file:

```json
{
  "servers": {
    "filesystem": {
      "type": "stdio",
      "command": "npx",
      "args": ["-y", "@modelcontextprotocol/server-filesystem", "/path/to/dir"],
      "prefix": "fs",
      "enabled": true
    },
    "github": {
      "type": "stdio",
      "command": "npx",
      "args": ["-y", "@modelcontextprotocol/server-github"],
      "env": {
        "GITHUB_TOKEN": "your-token"
      },
      "prefix": "gh",
      "enabled": true
    },
    "remote-server": {
      "type": "http",
      "url": "http://localhost:3000/mcp",
      "prefix": "remote",
      "enabled": true
    }
  }
}
```

### Running

```bash
# Use default config (mcp.config.json in current directory)
mcp-aggregator

# Specify config file
mcp-aggregator --config /path/to/mcp.config.json

# Specify listen address
mcp-aggregator --addr 0.0.0.0:8080

# Use environment variable for config
MCP_AGGREGATOR_CONFIG=/path/to/config.json mcp-aggregator
```

### Endpoints

- `POST /mcp` - Main MCP JSON-RPC endpoint
- `GET /mcp` - SSE stub (returns empty event stream)
- `GET /health` - Health check endpoint

## Configuration Reference

### Server Config

| Field | Type | Description |
|-------|------|-------------|
| `type` | `"stdio"` or `"http"` | Transport type |
| `command` | `string` | Command to run (stdio only) |
| `args` | `string[]` | Command arguments (stdio only) |
| `env` | `Record<string, string>` | Environment variables (stdio only) |
| `url` | `string` | Server URL (http only) |
| `headers` | `Record<string, string>` | HTTP headers (http only) |
| `prefix` | `string?` | Tool name prefix |
| `aliases` | `Record<string, string>?` | Tool name aliases |
| `enabled` | `boolean` | Whether to start this server (default: true) |
| `title` | `string?` | Human-readable title |

### Tool Routing

Tools from different servers are namespaced using prefixes:

```json
{
  "servers": {
    "fs": {
      "type": "stdio",
      "command": "...",
      "prefix": "fs"
    }
  }
}
```

A tool named `read_file` from the `fs` server will be exposed as `fs.read_file`.

You can also use custom aliases:

```json
{
  "servers": {
    "fs": {
      "type": "stdio",
      "command": "...",
      "aliases": {
        "read_file": "read"
      }
    }
  }
}
```

## Environment Variables

| Variable | Description |
|----------|-------------|
| `MCP_AGGREGATOR_CONFIG` | Path to config file (overrides default) |
| `RUST_LOG` | Log level (e.g., `info`, `debug`, `warn`) |

## License

MIT
