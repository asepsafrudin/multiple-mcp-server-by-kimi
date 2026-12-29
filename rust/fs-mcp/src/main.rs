//! rust-fs-mcp: sandboxed filesystem MCP server exposing multiple toolset
//! profiles from a single binary.
//!
//! Phase 4 scope: stdio + Streamable HTTP transports; toolsets `octofs` (8),
//! `core` (9), `all` (17, default), and `compat` (24, upstream-compatible
//! names). See `docs/plan_rust_fs_mcp.md`.

use std::path::PathBuf;
use std::sync::Arc;

use rmcp::transport::stdio;
use rmcp::transport::streamable_http_server::{
    session::local::LocalSessionManager, StreamableHttpServerConfig, StreamableHttpService,
};
use rmcp::ServiceExt;

use rust_fs_mcp::config;
use rust_fs_mcp::toolsets::compat::CompatTools;
use rust_fs_mcp::toolsets::{AppState, FsTools, Toolset};

#[derive(Debug)]
struct Args {
    toolset: Toolset,
    transport: String,
    host: String,
    port: u16,
    read_only: bool,
    enabled_tools: Option<Vec<String>>,
    allowed_dirs: Vec<String>,
}

fn parse_args_from<I: IntoIterator<Item = String>>(iter: I) -> Result<Args, String> {
    let mut toolset = std::env::var("FS_MCP_TOOLSET").unwrap_or_else(|_| "all".to_string());
    let mut transport = std::env::var("FS_MCP_TRANSPORT").unwrap_or_else(|_| "stdio".to_string());
    let mut host = "127.0.0.1".to_string();
    let mut port: u16 = 8010;
    let mut read_only = false;
    let mut enabled_tools: Option<Vec<String>> = None;
    let mut allowed_dirs: Vec<String> = Vec::new();

    let mut args = iter.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--toolset" => {
                if let Some(value) = args.next() {
                    toolset = value;
                }
            }
            "--transport" => {
                if let Some(value) = args.next() {
                    transport = value;
                }
            }
            "--host" => {
                if let Some(value) = args.next() {
                    host = value;
                }
            }
            "--port" => {
                if let Some(value) = args.next() {
                    port = value
                        .parse()
                        .map_err(|_| format!("Invalid port: {value}"))?;
                }
            }
            "--read-only" => read_only = true,
            "--enabled-tools" => {
                if let Some(value) = args.next() {
                    let list: Vec<String> = value
                        .split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect();
                    enabled_tools = if list.is_empty() { None } else { Some(list) };
                }
            }
            other if other.starts_with("--") => return Err(format!("Unknown flag: {other}")),
            other => allowed_dirs.push(other.to_string()),
        }
    }

    let parsed_toolset = Toolset::parse(&toolset)
        .ok_or_else(|| format!("Invalid toolset: {toolset} (expected octofs|core|all|compat)"))?;

    Ok(Args {
        toolset: parsed_toolset,
        transport,
        host,
        port,
        read_only,
        enabled_tools,
        allowed_dirs,
    })
}

async fn serve_stdio(
    cfg: config::Config,
    toolset: Toolset,
    enabled_tools: Option<Vec<String>>,
) -> anyhow::Result<()> {
    let state = Arc::new(AppState {
        config: cfg,
        toolset,
        enabled_tools,
    });
    if toolset == Toolset::Compat {
        let tools = CompatTools { state };
        let service = tools.serve(stdio()).await?;
        service.waiting().await?;
    } else {
        let tools = FsTools { state };
        let service = tools.serve(stdio()).await?;
        service.waiting().await?;
    }
    Ok(())
}

fn http_server_config() -> StreamableHttpServerConfig {
    StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_json_response(true)
}

fn make_fs_service(
    cfg: &config::Config,
    toolset: Toolset,
    enabled_tools: &Option<Vec<String>>,
) -> StreamableHttpService<FsTools, LocalSessionManager> {
    let cfg = cfg.clone();
    let enabled = enabled_tools.clone();
    StreamableHttpService::new(
        move || {
            Ok::<FsTools, std::io::Error>(FsTools {
                state: Arc::new(AppState {
                    config: cfg.clone(),
                    toolset,
                    enabled_tools: enabled.clone(),
                }),
            })
        },
        Arc::new(LocalSessionManager::default()),
        http_server_config(),
    )
}

fn make_compat_service(
    cfg: &config::Config,
    enabled_tools: &Option<Vec<String>>,
) -> StreamableHttpService<CompatTools, LocalSessionManager> {
    let cfg = cfg.clone();
    let enabled = enabled_tools.clone();
    StreamableHttpService::new(
        move || {
            Ok::<CompatTools, std::io::Error>(CompatTools {
                state: Arc::new(AppState {
                    config: cfg.clone(),
                    toolset: Toolset::Compat,
                    enabled_tools: enabled.clone(),
                }),
            })
        },
        Arc::new(LocalSessionManager::default()),
        http_server_config(),
    )
}

async fn serve_http(
    cfg: config::Config,
    toolset: Toolset,
    enabled_tools: Option<Vec<String>>,
    host: &str,
    port: u16,
) -> anyhow::Result<()> {
    let addr = format!("{host}:{port}");

    let mut router = axum::Router::new();
    if toolset == Toolset::Compat {
        router = router.route_service("/mcp", make_compat_service(&cfg, &enabled_tools));
    } else {
        router = router.route_service("/mcp", make_fs_service(&cfg, toolset, &enabled_tools));
        if toolset == Toolset::All {
            router = router
                .route_service(
                    "/mcp/octofs",
                    make_fs_service(&cfg, Toolset::Octofs, &enabled_tools),
                )
                .route_service(
                    "/mcp/core",
                    make_fs_service(&cfg, Toolset::Core, &enabled_tools),
                )
                .route_service("/mcp/compat", make_compat_service(&cfg, &enabled_tools));
        }
    }

    let listener = tokio::net::TcpListener::bind(&addr).await?;
    eprintln!(
        "rust-fs-mcp: streamable http on http://{addr}/mcp (toolset={})",
        toolset.as_str()
    );
    if toolset == Toolset::All {
        eprintln!("rust-fs-mcp: extra routes /mcp/octofs, /mcp/core, and /mcp/compat");
    }
    axum::serve(listener, router).await?;
    Ok(())
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args = match parse_args_from(std::env::args().skip(1)) {
        Ok(args) => args,
        Err(err) => {
            eprintln!("rust-fs-mcp: {err}");
            std::process::exit(2);
        }
    };

    let mut cfg = config::load();
    if args.read_only {
        cfg.read_only = true;
    }
    if !args.allowed_dirs.is_empty() {
        cfg.allowed_directories = args.allowed_dirs.iter().map(PathBuf::from).collect();
    }

    match args.transport.as_str() {
        "stdio" => {
            eprintln!(
                "rust-fs-mcp: toolset={} transport=stdio",
                args.toolset.as_str()
            );
            serve_stdio(cfg, args.toolset, args.enabled_tools).await
        }
        "http" => serve_http(cfg, args.toolset, args.enabled_tools, &args.host, args.port).await,
        other => {
            eprintln!("rust-fs-mcp: transport tidak dikenal: {other} (gunakan stdio|http)");
            std::process::exit(2);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cli_flags_and_positional_dirs() {
        let args = parse_args_from(
            [
                "--toolset",
                "octofs",
                "--read-only",
                "--enabled-tools",
                "octofs_read, octofs_find",
                "/tmp",
                "/home/aseps/MCP",
            ]
            .iter()
            .map(|s| s.to_string()),
        )
        .unwrap();
        assert_eq!(args.toolset, Toolset::Octofs);
        assert!(args.read_only);
        assert_eq!(
            args.enabled_tools,
            Some(vec!["octofs_read".to_string(), "octofs_find".to_string()])
        );
        assert_eq!(args.allowed_dirs, vec!["/tmp", "/home/aseps/MCP"]);
    }

    #[test]
    fn rejects_unknown_flag_and_bad_toolset() {
        assert!(parse_args_from(["--bogus".to_string()]).is_err());
        assert!(parse_args_from(["--toolset".to_string(), "nope".to_string()]).is_err());
        assert!(parse_args_from(["--port".to_string(), "abc".to_string()]).is_err());
    }
}
