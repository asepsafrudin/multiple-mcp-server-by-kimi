mod backend;
mod policy;
mod registry;

use clap::{Parser, Subcommand, ValueEnum};
use serde_json::{json, Value};
use std::io::Read;
use std::process::exit;
use std::time::{Duration, Instant};

use mcp_core_rs::{security, system, web};
use rust_fs_mcp::audit;
use rust_fs_mcp::config;
use rust_fs_mcp::engine;

#[derive(Parser)]
#[command(
    name = "cli-anything",
    version,
    allow_negative_numbers = true,
    about = "CLI Gateway for MCP tools — filesystem, memory, knowledge, skills, sys, net"
)]
struct Cli {
    /// Reject all mutating operations (write/edit/patch and stateful mutations)
    #[arg(long, global = true, env = "CLI_ANYTHING_READ_ONLY")]
    read_only: bool,

    /// Output format
    #[arg(
        long,
        global = true,
        value_enum,
        default_value_t = Format::Json,
        env = "CLI_ANYTHING_FORMAT"
    )]
    format: Format,

    /// Force JSON output (alias for --format json)
    #[arg(long, global = true)]
    json: bool,

    /// Agent name for permission policy (env CLI_ANYTHING_AGENT)
    #[arg(long, global = true, env = "CLI_ANYTHING_AGENT")]
    agent: Option<String>,

    /// Path to permission policy JSON (env CLI_ANYTHING_POLICY)
    #[arg(long, global = true, env = "CLI_ANYTHING_POLICY")]
    policy: Option<String>,

    /// Confirm sensitive operations required by policy
    #[arg(long, global = true)]
    force: bool,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Clone, Copy, ValueEnum)]
enum Format {
    Json,
    Text,
}

#[derive(Subcommand)]
enum Commands {
    /// Filesystem operations (sandboxed, parity with octofs_* MCP tools)
    Fs {
        #[command(subcommand)]
        cmd: FsCommands,
    },
    /// Long-term memory operations (HTTP backend: memory server)
    Memory {
        #[command(subcommand)]
        cmd: MemoryCommands,
    },
    /// Hindsight experience memory (HTTP backend: memory server)
    Hindsight {
        #[command(subcommand)]
        cmd: HindsightCommands,
    },
    /// Workspace knowledge index (HTTP backend: knowledge server)
    Knowledge {
        #[command(subcommand)]
        cmd: KnowledgeCommands,
    },
    /// Skill registry (HTTP backend: skills server)
    Skill {
        #[command(subcommand)]
        cmd: SkillCommands,
    },
    /// System utilities (in-process)
    Sys {
        #[command(subcommand)]
        cmd: SysCommands,
    },
    /// Network utilities (in-process)
    Net {
        #[command(subcommand)]
        cmd: NetCommands,
    },
    /// External bridges: mikrotik, telegram, gmail (HTTP backends)
    Bridge {
        #[command(subcommand)]
        cmd: BridgeCommands,
    },
    /// Document tools: PDF extract/render (HTTP backend)
    Doc {
        #[command(subcommand)]
        cmd: DocCommands,
    },
    /// Internal: invoke a command from structured JSON arguments (MCP facade)
    #[command(hide = true)]
    Call {
        namespace: String,
        operation: String,
        /// JSON object of arguments; @- reads stdin, @path reads a file
        #[arg(long)]
        arguments: Option<String>,
    },
    /// Check connectivity of all backends
    Doctor,
    /// List available commands (machine-readable with --json)
    List {
        /// Filter by group (e.g. fs, memory)
        #[arg(long)]
        group: Option<String>,
    },
    /// Describe a command's arguments, output fields, and examples
    Describe {
        /// Command name, e.g. "fs tree" or "fs.tree"
        #[arg(required = true, num_args = 1..)]
        command: Vec<String>,
    },
}

#[derive(Subcommand)]
enum FsCommands {
    /// List a directory tree (sorted, compact), ignoring .git/node_modules/caches
    Tree {
        /// Directory to list (default: current directory)
        path: Option<String>,
        /// Sandbox root to resolve relative paths against
        #[arg(long)]
        root: Option<String>,
        #[arg(long, default_value_t = 3)]
        max_depth: i64,
        #[arg(long, default_value_t = false)]
        include_hidden: bool,
        #[arg(long, default_value_t = 2000)]
        max_entries: usize,
    },
    /// Read a UTF-8 text file with line numbers
    Read {
        path: String,
        #[arg(long)]
        root: Option<String>,
        #[arg(long, default_value_t = 1)]
        start_line: i64,
        #[arg(long, allow_hyphen_values = true)]
        end_line: Option<i64>,
        #[arg(long, default_value_t = 50000)]
        max_chars: usize,
    },
    /// Create or overwrite a file atomically (use @- for stdin, @file for file)
    Write {
        path: String,
        #[arg(long)]
        content: Option<String>,
        #[arg(long)]
        root: Option<String>,
    },
    /// Replace an exact substring; fails when old_text is ambiguous or missing
    Edit {
        path: String,
        #[arg(long)]
        old_text: String,
        #[arg(long)]
        new_text: String,
        #[arg(long)]
        root: Option<String>,
        #[arg(long, default_value_t = false)]
        replace_all: bool,
    },
    /// Apply a unified diff to a single file (use @- for stdin, @file for file)
    Patch {
        path: String,
        #[arg(long)]
        patch: Option<String>,
        #[arg(long)]
        root: Option<String>,
    },
    /// Regex search over text files with glob filter and line numbers
    Search {
        pattern: String,
        path: String,
        #[arg(long)]
        root: Option<String>,
        #[arg(long, default_value = "*")]
        glob: String,
        #[arg(long, default_value_t = false)]
        case_sensitive: bool,
        #[arg(long, default_value_t = 200)]
        max_results: usize,
        #[arg(long, default_value_t = false)]
        include_hidden: bool,
    },
    /// Find files whose relative path or filename matches a glob pattern
    Find {
        pattern: String,
        path: String,
        #[arg(long)]
        root: Option<String>,
        #[arg(long, default_value_t = 500)]
        max_results: usize,
        #[arg(long, default_value_t = false)]
        include_hidden: bool,
    },
    /// Run a read-only git subcommand: status, diff, log, show, or branch
    Git {
        /// Repository root (default: current directory)
        #[arg(long, default_value = ".")]
        root: String,
        #[arg(long, default_value = "status")]
        subcommand: String,
        #[arg(long = "ref", allow_hyphen_values = true)]
        ref_name: Option<String>,
        #[arg(long)]
        path: Option<String>,
        #[arg(long, default_value_t = 20)]
        limit: i64,
        #[arg(long, default_value_t = false)]
        staged: bool,
    },
}

#[derive(Subcommand)]
enum MemoryCommands {
    /// Save a memory to long-term storage
    Store {
        namespace: String,
        /// Memory content; @- reads stdin, @path reads a file
        #[arg(long)]
        content: Option<String>,
        #[arg(long, default_value = "general")]
        category: String,
        #[arg(long, default_value = "semantic")]
        memory_type: String,
        #[arg(long, default_value = "pending")]
        validation_status: String,
        #[arg(long)]
        source_task_id: Option<String>,
        #[arg(long, value_delimiter = ',')]
        tags: Vec<String>,
        #[arg(long, default_value_t = 5)]
        importance: i64,
        #[arg(long)]
        summary: Option<String>,
        #[arg(long)]
        project: Option<String>,
        #[arg(long)]
        source: Option<String>,
        #[arg(long)]
        expires_in_days: Option<i64>,
    },
    /// Recall relevant memories using hybrid semantic + keyword search
    Recall {
        namespace: String,
        query: String,
        #[arg(long, default_value_t = 5)]
        limit: i64,
        #[arg(long)]
        category: Option<String>,
        #[arg(long)]
        project: Option<String>,
        #[arg(long, default_value_t = 1)]
        min_importance: i64,
    },
    /// Search memories using structured filters
    Search {
        namespace: String,
        #[arg(long, value_delimiter = ',')]
        tags: Vec<String>,
        #[arg(long)]
        category: Option<String>,
        #[arg(long)]
        project: Option<String>,
        #[arg(long)]
        since_days: Option<i64>,
        #[arg(long, default_value_t = 10)]
        limit: i64,
    },
    /// Return memory statistics
    Stats {
        #[arg(long)]
        namespace: Option<String>,
    },
    /// Update specific fields of an existing memory (--updates JSON)
    Update {
        namespace: String,
        id: String,
        /// JSON object of fields to update; @- reads stdin, @path reads a file
        #[arg(long)]
        updates: Option<String>,
    },
    /// Delete a memory by ID
    Forget { namespace: String, id: String },
    /// Compress a memory to 'summary' or 'compressed' level
    Quantize {
        namespace: String,
        id: String,
        #[arg(long, default_value = "summary")]
        level: String,
    },
    /// Change validation status: pending | verified | rejected
    Evaluate {
        namespace: String,
        id: String,
        #[arg(long)]
        new_status: String,
    },
    /// Extract atomic facts from a conversation and store them
    ExtractStore {
        namespace: String,
        /// Conversation text; @- reads stdin, @path reads a file
        #[arg(long)]
        conversation: Option<String>,
        #[arg(long, default_value = "context")]
        category: String,
        #[arg(long)]
        project: Option<String>,
    },
}

#[derive(Subcommand)]
enum HindsightCommands {
    /// Retrieve relevant past advice and learnings
    Advice {
        #[arg(long)]
        task: String,
        #[arg(long, default_value_t = 3)]
        limit: i64,
    },
    /// Store an agent's experience after attempting a task
    Store {
        #[arg(long)]
        task: String,
        #[arg(long)]
        action: String,
        #[arg(long)]
        outcome: String,
        #[arg(long, default_value_t = false)]
        success: bool,
    },
    /// Derive learning from a past experience and save it as advice
    Reflect {
        #[arg(long)]
        experience_id: String,
        #[arg(long)]
        lesson: String,
        #[arg(long)]
        advice: String,
    },
}

#[derive(Subcommand)]
enum KnowledgeCommands {
    /// Harvest and index a workspace project
    Index {
        project: String,
        #[arg(long)]
        root: Option<String>,
        #[arg(long)]
        max_files: Option<usize>,
    },
    /// Clear a project's knowledge index and re-harvest it
    Reindex {
        project: String,
        #[arg(long)]
        root: Option<String>,
        #[arg(long)]
        max_files: Option<usize>,
    },
    /// Search knowledge chunks using hybrid retrieval
    Search {
        query: String,
        #[arg(long)]
        project: Option<String>,
        #[arg(long, default_value_t = 5)]
        limit: i64,
    },
    /// Return knowledge index statistics
    Stats {
        #[arg(long)]
        project: Option<String>,
    },
    /// Delete all knowledge chunks for a project
    Forget { project: String },
}

#[derive(Subcommand)]
enum SkillCommands {
    /// Register a reusable skill / procedural memory pattern
    Register {
        name: String,
        #[arg(long)]
        description: String,
        /// Prompt template; @- reads stdin, @path reads a file
        #[arg(long)]
        prompt_template: Option<String>,
        #[arg(long, default_value = "global")]
        namespace: String,
        #[arg(long, default_value = "general")]
        category: String,
        #[arg(long, value_delimiter = ',')]
        triggers: Vec<String>,
        #[arg(long, value_delimiter = ',')]
        tools_required: Vec<String>,
        #[arg(long, value_delimiter = ',')]
        examples: Vec<String>,
        #[arg(long = "skill-version", default_value_t = 1)]
        skill_version: i64,
    },
    /// Recall skills matching the query
    Recall {
        query: String,
        #[arg(long)]
        namespace: Option<String>,
        #[arg(long, default_value_t = 5)]
        limit: i64,
    },
    /// List registered skills
    List {
        #[arg(long)]
        namespace: Option<String>,
        #[arg(long)]
        category: Option<String>,
        #[arg(long, default_value_t = 50)]
        limit: i64,
    },
    /// Load a single skill's full prompt template
    Load {
        name: String,
        #[arg(long, default_value = "global")]
        namespace: String,
    },
    /// Alias for `skill load`
    Retrieve {
        name: String,
        #[arg(long, default_value = "global")]
        namespace: String,
    },
    /// Bulk-load skills from skills/ (SKILL.md folders + registry files)
    LoadRegistry {
        #[arg(long)]
        registry_dir: Option<String>,
    },
    /// Update specific fields of an existing skill (--updates JSON)
    Update {
        name: String,
        #[arg(long)]
        namespace: String,
        /// JSON object of fields to update; @- reads stdin, @path reads a file
        #[arg(long)]
        updates: Option<String>,
    },
    /// Delete a skill by name and namespace
    Delete {
        name: String,
        #[arg(long, default_value = "global")]
        namespace: String,
    },
}

#[derive(Subcommand)]
enum SysCommands {
    /// Return host system statistics (CPU, memory, OS)
    Info,
    /// Read a non-sensitive environment variable
    Env { name: String },
    /// Hash a string using sha256, sha512, or md5
    Hash {
        text: String,
        #[arg(long, default_value = "sha256")]
        algorithm: String,
    },
    /// Validate an input string against a schema
    Validate {
        value: String,
        #[arg(long)]
        schema_type: String,
        #[arg(long, default_value_t = 1000)]
        max_length: usize,
    },
    /// Sanitize a string by removing dangerous characters
    Sanitize {
        text: String,
        #[arg(long, default_value_t = 10000)]
        max_length: usize,
    },
    /// Append a structured audit log entry
    Audit {
        #[arg(long)]
        action: String,
        #[arg(long)]
        resource: String,
        #[arg(long)]
        result: String,
        /// JSON object of metadata; @- reads stdin, @path reads a file
        #[arg(long)]
        metadata: Option<String>,
    },
}

#[derive(Subcommand)]
enum NetCommands {
    /// Check whether a URL is reachable via HEAD request
    Check {
        url: String,
        #[arg(long, default_value_t = 10)]
        timeout: u64,
    },
    /// Fetch content from a URL; optionally strip HTML tags
    Fetch {
        url: String,
        #[arg(
            long,
            default_value_t = true,
            action = clap::ArgAction::Set,
            value_parser = clap::value_parser!(bool)
        )]
        extract_text: bool,
        #[arg(long, default_value_t = 30)]
        timeout: u64,
        #[arg(long, default_value_t = 10000)]
        max_chars: usize,
    },
}

#[derive(clap::Args)]
struct MikrotikRestOverrides {
    #[arg(long, default_value = "default")]
    router: String,
    #[arg(long)]
    router_host: Option<String>,
    #[arg(long)]
    router_port: Option<u16>,
    #[arg(long)]
    router_scheme: Option<String>,
    #[arg(long)]
    router_user: Option<String>,
    #[arg(long)]
    router_password: Option<String>,
    #[arg(long)]
    router_tls_verify: Option<bool>,
}

#[derive(clap::Args)]
struct MikrotikSshOverrides {
    #[arg(long, default_value = "default")]
    router: String,
    #[arg(long)]
    router_host: Option<String>,
    #[arg(long)]
    router_ssh_port: Option<u16>,
    #[arg(long)]
    router_user: Option<String>,
    #[arg(long)]
    router_password: Option<String>,
}

#[derive(Subcommand)]
enum BridgeCommands {
    /// MikroTik RouterOS bridge (HTTP :8008)
    Mikrotik {
        #[command(subcommand)]
        cmd: MikrotikCommands,
    },
    /// Telegram bot bridge (HTTP :8005)
    Telegram {
        #[command(subcommand)]
        cmd: TelegramCommands,
    },
    /// Gmail bridge (HTTP :8004)
    Gmail {
        #[command(subcommand)]
        cmd: GmailCommands,
    },
}

#[derive(Subcommand)]
enum MikrotikCommands {
    /// Read the router's system identity
    Identity {
        #[command(flatten)]
        overrides: MikrotikRestOverrides,
    },
    /// List network interfaces and their status
    Interfaces {
        #[command(flatten)]
        overrides: MikrotikRestOverrides,
    },
    /// List configured IP addresses
    IpAddresses {
        #[command(flatten)]
        overrides: MikrotikRestOverrides,
    },
    /// Get RouterOS version, uptime, CPU/board/memory info
    Resource {
        #[command(flatten)]
        overrides: MikrotikRestOverrides,
    },
    /// Ping a host from the router
    Ping {
        host: String,
        #[arg(long, default_value_t = 4)]
        count: i64,
        #[command(flatten)]
        overrides: MikrotikRestOverrides,
    },
    /// Call an arbitrary RouterOS REST endpoint
    Rest {
        path: String,
        #[arg(long, default_value = "GET")]
        method: String,
        /// JSON object of query parameters
        #[arg(long)]
        params: Option<String>,
        /// JSON object of request body
        #[arg(long)]
        json_body: Option<String>,
        #[command(flatten)]
        overrides: MikrotikRestOverrides,
    },
    /// Run a free-form RouterOS CLI command over SSH
    Ssh {
        command: String,
        #[arg(long, default_value_t = 20.0)]
        timeout: f64,
        #[command(flatten)]
        overrides: MikrotikSshOverrides,
    },
    /// Export the full RouterOS configuration via SSH
    Export {
        #[command(flatten)]
        overrides: MikrotikSshOverrides,
    },
}

#[derive(Subcommand)]
enum TelegramCommands {
    /// Send a text message to a Telegram chat
    Send {
        text: String,
        #[arg(long)]
        chat_id: Option<String>,
    },
    /// Get recent updates (messages) for the configured bot
    Updates {
        #[arg(long, default_value_t = 10)]
        limit: i64,
    },
}

#[derive(Subcommand)]
enum GmailCommands {
    /// List recent Gmail messages matching an optional query
    List {
        #[arg(long, default_value_t = 10)]
        max_results: i64,
        #[arg(long, default_value = "")]
        query: String,
    },
    /// Fetch a Gmail message by ID
    Get { message_id: String },
    /// Send a plain-text email via Gmail
    Send {
        to: String,
        #[arg(long)]
        subject: String,
        /// Email body; @- reads stdin, @path reads a file
        #[arg(long)]
        body: Option<String>,
    },
}

#[derive(Subcommand)]
enum DocCommands {
    /// Extract text from a PDF document
    Extract {
        file_path: String,
        #[arg(long, default_value_t = 0)]
        start_page: i64,
        #[arg(long, default_value_t = -1)]
        end_page: i64,
    },
    /// Render a PDF page into a base64 PNG
    Render {
        file_path: String,
        page_number: i64,
        #[arg(long, default_value_t = 2)]
        zoom: i64,
    },
}

const AUDIT_DETAIL_KEYS: &[&str] = &[
    "bytes",
    "created",
    "replacements",
    "hunks_applied",
    "lines_before",
    "lines_after",
];

/// Resolve `--content`/`--patch` payloads: `@-` (or `-`) reads stdin, `@path`
/// reads a file, anything else is used literally.
fn read_payload(raw: Option<String>, flag: &str) -> Result<String, String> {
    let Some(raw) = raw else {
        return Err(format!("missing --{flag} (use @- for stdin or @file)"));
    };
    if raw == "@-" || raw == "-" {
        let mut buf = String::new();
        std::io::stdin()
            .read_to_string(&mut buf)
            .map_err(|e| format!("failed to read stdin: {e}"))?;
        Ok(buf)
    } else if raw.starts_with("@@") {
        // Unified diff hunk headers start with `@@`; treat as literal patch text.
        Ok(raw)
    } else if let Some(path) = raw.strip_prefix('@') {
        std::fs::read_to_string(path).map_err(|e| format!("failed to read {path}: {e}"))
    } else {
        Ok(raw)
    }
}

fn read_json_payload(raw: Option<String>, flag: &str) -> Result<Value, String> {
    let text = read_payload(raw, flag)?;
    serde_json::from_str(&text).map_err(|e| format!("invalid JSON for --{flag}: {e}"))
}

fn parse_optional_json(raw: Option<String>, flag: &str) -> Result<Option<Value>, String> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let text = if raw == "@-" || raw == "-" || raw.starts_with('@') {
        read_payload(Some(raw), flag)?
    } else {
        raw
    };
    serde_json::from_str(&text)
        .map(Some)
        .map_err(|e| format!("invalid JSON for --{flag}: {e}"))
}

fn mikrotik_rest_args(overrides: &MikrotikRestOverrides) -> Value {
    json!({
        "router": overrides.router,
        "router_host": overrides.router_host,
        "router_port": overrides.router_port,
        "router_scheme": overrides.router_scheme,
        "router_user": overrides.router_user,
        "router_password": overrides.router_password,
        "router_tls_verify": overrides.router_tls_verify,
    })
}

fn mikrotik_ssh_args(overrides: &MikrotikSshOverrides) -> Value {
    json!({
        "router": overrides.router,
        "router_host": overrides.router_host,
        "router_ssh_port": overrides.router_ssh_port,
        "router_user": overrides.router_user,
        "router_password": overrides.router_password,
    })
}

fn value_to_arg_string(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Array(items) => items
            .iter()
            .map(value_to_arg_string)
            .collect::<Vec<_>>()
            .join(","),
        other => other.to_string(),
    }
}

/// Build a CLI argv from structured JSON arguments using the registry as the
/// whitelist. Used by the hidden `call` subcommand (MCP facade).
fn build_argv(
    namespace: &str,
    operation: &str,
    arguments: Option<String>,
) -> Result<Vec<String>, String> {
    let spec = registry::resolve(&format!("{namespace} {operation}"))?;
    let obj: serde_json::Map<String, Value> = match arguments {
        None => serde_json::Map::new(),
        Some(raw) => {
            let text = read_payload(Some(raw), "arguments")?;
            let value: Value = serde_json::from_str(&text)
                .map_err(|e| format!("invalid JSON for --arguments: {e}"))?;
            match value {
                Value::Object(map) => map,
                _ => return Err("--arguments must be a JSON object".to_string()),
            }
        }
    };
    for key in obj.keys() {
        if !spec.args.iter().any(|a| a.name == key) {
            return Err(format!("unknown argument: {key}"));
        }
    }
    let mut argv: Vec<String> = vec!["cli-anything".to_string()];
    argv.extend(namespace.split_whitespace().map(String::from));
    argv.extend(operation.split_whitespace().map(String::from));
    let mut positionals: Vec<String> = Vec::new();
    for arg in spec.args {
        let Some(value) = obj.get(arg.name) else {
            continue;
        };
        if value.is_null() {
            continue;
        }
        match arg.flag {
            None => positionals.push(value_to_arg_string(value)),
            Some(flag) => {
                if arg.ty == "boolean" {
                    let b = value
                        .as_bool()
                        .ok_or_else(|| format!("argument '{}' must be boolean", arg.name))?;
                    match arg.default {
                        Some("false") => {
                            if b {
                                argv.push(flag.to_string());
                            }
                        }
                        _ => {
                            argv.push(flag.to_string());
                            argv.push(b.to_string());
                        }
                    }
                } else {
                    argv.push(flag.to_string());
                    argv.push(value_to_arg_string(value));
                }
            }
        }
    }
    argv.extend(positionals);
    Ok(argv)
}

/// Canonical `"<group> <command>"` path used for policy matching.
fn command_path(cli: &Cli) -> Option<String> {
    let path = match &cli.command {
        Commands::Fs { cmd } => match cmd {
            FsCommands::Tree { .. } => "fs tree",
            FsCommands::Read { .. } => "fs read",
            FsCommands::Write { .. } => "fs write",
            FsCommands::Edit { .. } => "fs edit",
            FsCommands::Patch { .. } => "fs patch",
            FsCommands::Search { .. } => "fs search",
            FsCommands::Find { .. } => "fs find",
            FsCommands::Git { .. } => "fs git",
        },
        Commands::Memory { cmd } => match cmd {
            MemoryCommands::Store { .. } => "memory store",
            MemoryCommands::Recall { .. } => "memory recall",
            MemoryCommands::Search { .. } => "memory search",
            MemoryCommands::Stats { .. } => "memory stats",
            MemoryCommands::Update { .. } => "memory update",
            MemoryCommands::Forget { .. } => "memory forget",
            MemoryCommands::Quantize { .. } => "memory quantize",
            MemoryCommands::Evaluate { .. } => "memory evaluate",
            MemoryCommands::ExtractStore { .. } => "memory extract-store",
        },
        Commands::Hindsight { cmd } => match cmd {
            HindsightCommands::Advice { .. } => "hindsight advice",
            HindsightCommands::Store { .. } => "hindsight store",
            HindsightCommands::Reflect { .. } => "hindsight reflect",
        },
        Commands::Knowledge { cmd } => match cmd {
            KnowledgeCommands::Index { .. } => "knowledge index",
            KnowledgeCommands::Reindex { .. } => "knowledge reindex",
            KnowledgeCommands::Search { .. } => "knowledge search",
            KnowledgeCommands::Stats { .. } => "knowledge stats",
            KnowledgeCommands::Forget { .. } => "knowledge forget",
        },
        Commands::Skill { cmd } => match cmd {
            SkillCommands::Register { .. } => "skill register",
            SkillCommands::Recall { .. } => "skill recall",
            SkillCommands::List { .. } => "skill list",
            SkillCommands::Load { .. } => "skill load",
            SkillCommands::Retrieve { .. } => "skill retrieve",
            SkillCommands::LoadRegistry { .. } => "skill load-registry",
            SkillCommands::Update { .. } => "skill update",
            SkillCommands::Delete { .. } => "skill delete",
        },
        Commands::Sys { cmd } => match cmd {
            SysCommands::Info => "sys info",
            SysCommands::Env { .. } => "sys env",
            SysCommands::Hash { .. } => "sys hash",
            SysCommands::Validate { .. } => "sys validate",
            SysCommands::Sanitize { .. } => "sys sanitize",
            SysCommands::Audit { .. } => "sys audit",
        },
        Commands::Net { cmd } => match cmd {
            NetCommands::Check { .. } => "net check",
            NetCommands::Fetch { .. } => "net fetch",
        },
        Commands::Bridge { cmd } => match cmd {
            BridgeCommands::Mikrotik { cmd } => match cmd {
                MikrotikCommands::Identity { .. } => "bridge mikrotik identity",
                MikrotikCommands::Interfaces { .. } => "bridge mikrotik interfaces",
                MikrotikCommands::IpAddresses { .. } => "bridge mikrotik ip-addresses",
                MikrotikCommands::Resource { .. } => "bridge mikrotik resource",
                MikrotikCommands::Ping { .. } => "bridge mikrotik ping",
                MikrotikCommands::Rest { .. } => "bridge mikrotik rest",
                MikrotikCommands::Ssh { .. } => "bridge mikrotik ssh",
                MikrotikCommands::Export { .. } => "bridge mikrotik export",
            },
            BridgeCommands::Telegram { cmd } => match cmd {
                TelegramCommands::Send { .. } => "bridge telegram send",
                TelegramCommands::Updates { .. } => "bridge telegram updates",
            },
            BridgeCommands::Gmail { cmd } => match cmd {
                GmailCommands::List { .. } => "bridge gmail list",
                GmailCommands::Get { .. } => "bridge gmail get",
                GmailCommands::Send { .. } => "bridge gmail send",
            },
        },
        Commands::Doc { cmd } => match cmd {
            DocCommands::Extract { .. } => "doc extract",
            DocCommands::Render { .. } => "doc render",
        },
        Commands::Doctor => "doctor",
        Commands::List { .. } | Commands::Describe { .. } | Commands::Call { .. } => return None,
    };
    Some(path.to_string())
}

/// Record a mutating operation in `<MCP_ROOT>/logs/audit.log` with the same
/// action names and metadata shape as the `octofs_*` MCP handlers.
fn audit_mutation(
    cfg: &config::Config,
    tool: &str,
    path: &str,
    root: Option<&str>,
    result: &Value,
) {
    let success = result.get("status").and_then(|v| v.as_str()) == Some("ok");
    let mut metadata = serde_json::Map::new();
    metadata.insert("root".to_string(), json!(root));
    if success {
        for key in AUDIT_DETAIL_KEYS {
            if let Some(value) = result.get(*key) {
                metadata.insert((*key).to_string(), value.clone());
            }
        }
    } else {
        metadata.insert(
            "error".to_string(),
            json!(result.get("error").and_then(|v| v.as_str())),
        );
    }
    let outcome = if success { "success" } else { "error" };
    let _ = audit::append(
        &cfg.mcp_root,
        tool,
        path,
        outcome,
        Some(Value::Object(metadata)),
    );
}

fn audit_stateful(
    cfg: &config::Config,
    action: &str,
    resource: &str,
    result: &Result<Value, String>,
) {
    let (outcome, metadata) = match result {
        Ok(_) => ("success", json!({})),
        Err(err) => ("error", json!({ "error": err })),
    };
    let _ = audit::append(&cfg.mcp_root, action, resource, outcome, Some(metadata));
}

#[allow(clippy::too_many_arguments)]
async fn stateful_call(
    http: &reqwest::Client,
    cfg: &config::Config,
    _backend_cfg: &backend::BackendConfig,
    backend_name: &str,
    base_url: &str,
    tool: &str,
    arguments: Value,
    mutating: bool,
    audit_action: Option<&str>,
    audit_resource: &str,
) -> Result<Value, String> {
    if mutating && cfg.read_only {
        return Err("Server is in read-only mode".to_string());
    }
    let result = backend::call(http, backend_name, base_url, tool, arguments).await;
    if let Some(action) = audit_action {
        audit_stateful(cfg, action, audit_resource, &result);
    }
    result
}

fn print_value(value: &Value, format: Format) {
    match format {
        Format::Json => match serde_json::to_string(value) {
            Ok(s) => println!("{s}"),
            Err(e) => eprintln!("{{\"status\":\"error\",\"error\":\"{e}\"}}"),
        },
        Format::Text => print_text(value),
    }
}

fn print_text(value: &Value) {
    if let Some(content) = value.get("content").and_then(|v| v.as_str()) {
        println!("{content}");
        return;
    }
    if let Some(output) = value.get("output").and_then(|v| v.as_str()) {
        print!("{output}");
        if !output.ends_with('\n') {
            println!();
        }
        return;
    }
    if let Some(entries) = value.get("entries").and_then(|v| v.as_array()) {
        for entry in entries {
            let path = entry.get("path").and_then(|v| v.as_str()).unwrap_or("");
            let kind = entry.get("type").and_then(|v| v.as_str()).unwrap_or("");
            println!("{kind}\t{path}");
        }
        return;
    }
    if let Some(matches) = value.get("matches").and_then(|v| v.as_array()) {
        for m in matches {
            match m {
                Value::String(s) => println!("{s}"),
                other => println!("{other}"),
            }
        }
        return;
    }
    if let Some(err) = value.get("error").and_then(|v| v.as_str()) {
        eprintln!("error: {err}");
        return;
    }
    if let Some(commands) = value.get("commands").and_then(|v| v.as_array()) {
        for c in commands {
            let name = c.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let summary = c.get("summary").and_then(|v| v.as_str()).unwrap_or("");
            println!("{name}\t{summary}");
        }
        return;
    }
    if let Some(args) = value.get("args").and_then(|v| v.as_array()) {
        let name = value.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let summary = value.get("summary").and_then(|v| v.as_str()).unwrap_or("");
        println!("{name} — {summary}");
        for a in args {
            let flag = a.get("flag").and_then(|v| v.as_str()).unwrap_or("");
            let aname = a.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let ty = a.get("type").and_then(|v| v.as_str()).unwrap_or("");
            let req = a.get("required").and_then(|v| v.as_bool()).unwrap_or(false);
            let def = a.get("default").and_then(|v| v.as_str());
            let desc = a.get("description").and_then(|v| v.as_str()).unwrap_or("");
            let label = if flag.is_empty() { aname } else { flag };
            let req_s = if req { "required" } else { "optional" };
            match def {
                Some(d) => println!("  {label} <{ty}> ({req_s}, default {d}) — {desc}"),
                None => println!("  {label} <{ty}> ({req_s}) — {desc}"),
            }
        }
        if let Some(examples) = value.get("examples").and_then(|v| v.as_array()) {
            println!("Examples:");
            for e in examples {
                if let Some(s) = e.as_str() {
                    println!("  {s}");
                }
            }
        }
        return;
    }
    match serde_json::to_string_pretty(value) {
        Ok(s) => println!("{s}"),
        Err(_) => println!("{value}"),
    }
}

fn arg_to_json(arg: &registry::ArgSpec) -> Value {
    json!({
        "name": arg.name,
        "type": arg.ty,
        "required": arg.required,
        "default": arg.default,
        "flag": arg.flag,
        "positional": arg.flag.is_none(),
        "description": arg.description,
    })
}

fn spec_to_json(spec: &registry::CommandSpec, include_args: bool) -> Value {
    let mut obj = json!({
        "name": format!("{} {}", spec.group, spec.command),
        "group": spec.group,
        "command": spec.command,
        "summary": spec.summary,
        "mutating": spec.mutating,
        "permission": if spec.mutating { "write" } else { "read" },
        "schema_version": registry::SCHEMA_VERSION,
    });
    if include_args {
        obj["args"] = Value::Array(spec.args.iter().map(arg_to_json).collect());
    }
    obj
}

fn list_value(group: Option<&str>) -> Result<Value, String> {
    let mut commands = Vec::new();
    for spec in registry::COMMANDS {
        if let Some(g) = group {
            if spec.group != g {
                continue;
            }
        }
        commands.push(spec_to_json(spec, true));
    }
    if commands.is_empty() {
        return Err(format!("Unknown group: {}", group.unwrap_or("")));
    }
    Ok(json!({
        "status": "ok",
        "schema_version": registry::SCHEMA_VERSION,
        "command_count": commands.len(),
        "commands": commands,
    }))
}

fn describe_value(query: &str) -> Result<Value, String> {
    let spec = registry::resolve(query)?;
    let mut value = spec_to_json(spec, true);
    value["output"] = json!({
        "success_fields": spec.output_fields,
        "error_fields": ["status", "error"],
    });
    value["exit_codes"] = json!({
        "0": "success",
        "1": "tool error",
        "2": "usage error",
    });
    value["examples"] = json!(spec.examples);
    Ok(value)
}

async fn doctor_value(http: &reqwest::Client, cfg: &backend::BackendConfig) -> Value {
    let mut checks = Vec::new();
    for (name, url) in [
        ("memory", &cfg.memory_url),
        ("knowledge", &cfg.knowledge_url),
        ("skills", &cfg.skills_url),
        ("gmail", &cfg.gmail_url),
        ("telegram", &cfg.telegram_url),
        ("mikrotik", &cfg.mikrotik_url),
        ("document", &cfg.document_url),
    ] {
        let start = Instant::now();
        let result = backend::health(http, name, url).await;
        let latency_ms = start.elapsed().as_millis() as u64;
        checks.push(json!({
            "backend": name,
            "url": url,
            "reachable": result.is_ok(),
            "latency_ms": latency_ms,
            "error": result.err(),
        }));
    }
    let timeout = Duration::from_secs_f64(cfg.timeout_seconds.max(0.1));
    for (name, url) in [("core", &cfg.core_url), ("octofs", &cfg.octofs_url)] {
        let start = Instant::now();
        let result = backend::tcp_health(name, url, timeout).await;
        let latency_ms = start.elapsed().as_millis() as u64;
        checks.push(json!({
            "backend": name,
            "url": url,
            "reachable": result.is_ok(),
            "latency_ms": latency_ms,
            "error": result.err(),
        }));
    }
    let all_ok = checks.iter().all(|c| c["reachable"] == true);
    json!({
        "status": if all_ok { "ok" } else { "degraded" },
        "backends": checks,
    })
}

/// Print the engine result and exit: 0 on success, 1 on tool error.
fn emit(result: Result<Value, String>, format: Format) -> ! {
    match result {
        Ok(value) => {
            print_value(&value, format);
            exit(0);
        }
        Err(err) => {
            let value = json!({ "status": "error", "error": err });
            print_value(&value, format);
            exit(1);
        }
    }
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    let format = if cli.json { Format::Json } else { cli.format };
    let mut cfg = config::load();
    if cli.read_only {
        cfg.read_only = true;
    }
    let policy_path = cli.policy.clone().or_else(|| {
        let default = cfg.mcp_root.join("config").join("cli_anything_policy.json");
        if default.exists() {
            Some(default.to_string_lossy().into_owned())
        } else {
            None
        }
    });
    let policy = match policy::Policy::load(
        policy_path.as_deref().map(std::path::Path::new),
        cli.agent.as_deref(),
    ) {
        Ok(policy) => policy,
        Err(err) => emit(Err(err), format),
    };
    if policy.agent_policy.read_only {
        cfg.read_only = true;
    }
    if let Some(dirs) = &policy.agent_policy.allowed_directories {
        cfg.allowed_directories = dirs.iter().map(std::path::PathBuf::from).collect();
    }
    let backend_cfg = backend::BackendConfig::from_env();
    let http = match backend::client(backend_cfg.timeout_seconds) {
        Ok(client) => client,
        Err(err) => emit(Err(err), format),
    };

    if let Commands::Call {
        namespace,
        operation,
        arguments,
    } = &cli.command
    {
        let argv = match build_argv(namespace, operation, arguments.clone()) {
            Ok(argv) => argv,
            Err(err) => emit(Err(err), format),
        };
        let mut parsed = match Cli::try_parse_from(argv) {
            Ok(parsed) => parsed,
            Err(err) => emit(Err(format!("invalid arguments: {err}")), format),
        };
        parsed.force = cli.force;
        parsed.agent = cli.agent.clone();
        parsed.policy = cli.policy.clone();
        dispatch(parsed, format, cfg, backend_cfg, http, &policy).await;
        return;
    }
    dispatch(cli, format, cfg, backend_cfg, http, &policy).await;
}

async fn dispatch(
    cli: Cli,
    format: Format,
    cfg: config::Config,
    backend_cfg: backend::BackendConfig,
    http: reqwest::Client,
    policy: &policy::Policy,
) {
    if let Some(command) = command_path(&cli) {
        if let Err(err) = policy.check_command(&command, cli.force) {
            emit(Err(err), format);
        }
    }
    match cli.command {
        Commands::Call { .. } => {
            emit(Err("nested call is not allowed".to_string()), format);
        }
        Commands::Bridge { cmd } => match cmd {
            BridgeCommands::Mikrotik { cmd } => match cmd {
                MikrotikCommands::Identity { overrides } => {
                    let args = mikrotik_rest_args(&overrides);
                    let result = stateful_call(
                        &http,
                        &cfg,
                        &backend_cfg,
                        "mikrotik",
                        &backend_cfg.mikrotik_url,
                        "mikrotik_get_identity",
                        args,
                        false,
                        None,
                        "identity",
                    )
                    .await;
                    emit(result, format);
                }
                MikrotikCommands::Interfaces { overrides } => {
                    let args = mikrotik_rest_args(&overrides);
                    let result = stateful_call(
                        &http,
                        &cfg,
                        &backend_cfg,
                        "mikrotik",
                        &backend_cfg.mikrotik_url,
                        "mikrotik_get_interfaces",
                        args,
                        false,
                        None,
                        "interfaces",
                    )
                    .await;
                    emit(result, format);
                }
                MikrotikCommands::IpAddresses { overrides } => {
                    let args = mikrotik_rest_args(&overrides);
                    let result = stateful_call(
                        &http,
                        &cfg,
                        &backend_cfg,
                        "mikrotik",
                        &backend_cfg.mikrotik_url,
                        "mikrotik_get_ip_addresses",
                        args,
                        false,
                        None,
                        "ip-addresses",
                    )
                    .await;
                    emit(result, format);
                }
                MikrotikCommands::Resource { overrides } => {
                    let args = mikrotik_rest_args(&overrides);
                    let result = stateful_call(
                        &http,
                        &cfg,
                        &backend_cfg,
                        "mikrotik",
                        &backend_cfg.mikrotik_url,
                        "mikrotik_get_system_resource",
                        args,
                        false,
                        None,
                        "resource",
                    )
                    .await;
                    emit(result, format);
                }
                MikrotikCommands::Ping {
                    host,
                    count,
                    overrides,
                } => {
                    let mut args = mikrotik_rest_args(&overrides);
                    args["host"] = json!(&host);
                    args["count"] = json!(count);
                    let result = stateful_call(
                        &http,
                        &cfg,
                        &backend_cfg,
                        "mikrotik",
                        &backend_cfg.mikrotik_url,
                        "mikrotik_ping",
                        args,
                        false,
                        None,
                        &host,
                    )
                    .await;
                    emit(result, format);
                }
                MikrotikCommands::Rest {
                    path,
                    method,
                    params,
                    json_body,
                    overrides,
                } => {
                    let mutating = !method.eq_ignore_ascii_case("GET");
                    let result = match (
                        parse_optional_json(params, "params"),
                        parse_optional_json(json_body, "json-body"),
                    ) {
                        (Ok(params), Ok(json_body)) => {
                            let mut args = mikrotik_rest_args(&overrides);
                            args["path"] = json!(&path);
                            args["method"] = json!(&method);
                            args["params"] = json!(params);
                            args["json_body"] = json!(json_body);
                            stateful_call(
                                &http,
                                &cfg,
                                &backend_cfg,
                                "mikrotik",
                                &backend_cfg.mikrotik_url,
                                "mikrotik_run_rest",
                                args,
                                mutating,
                                Some("cli_bridge_mikrotik_rest"),
                                &path,
                            )
                            .await
                        }
                        (Err(err), _) | (_, Err(err)) => Err(err),
                    };
                    emit(result, format);
                }
                MikrotikCommands::Ssh {
                    command,
                    timeout,
                    overrides,
                } => {
                    let mut args = mikrotik_ssh_args(&overrides);
                    args["command"] = json!(&command);
                    args["timeout"] = json!(timeout);
                    let result = stateful_call(
                        &http,
                        &cfg,
                        &backend_cfg,
                        "mikrotik",
                        &backend_cfg.mikrotik_url,
                        "mikrotik_ssh_command",
                        args,
                        true,
                        Some("cli_bridge_mikrotik_ssh"),
                        &command,
                    )
                    .await;
                    emit(result, format);
                }
                MikrotikCommands::Export { overrides } => {
                    let args = mikrotik_ssh_args(&overrides);
                    let result = stateful_call(
                        &http,
                        &cfg,
                        &backend_cfg,
                        "mikrotik",
                        &backend_cfg.mikrotik_url,
                        "mikrotik_export_config",
                        args,
                        false,
                        None,
                        "export",
                    )
                    .await;
                    emit(result, format);
                }
            },
            BridgeCommands::Telegram { cmd } => match cmd {
                TelegramCommands::Send { text, chat_id } => {
                    let args = json!({ "text": &text, "chat_id": &chat_id });
                    let result = stateful_call(
                        &http,
                        &cfg,
                        &backend_cfg,
                        "telegram",
                        &backend_cfg.telegram_url,
                        "telegram_send_message",
                        args,
                        true,
                        Some("cli_bridge_telegram_send"),
                        chat_id.as_deref().unwrap_or("default"),
                    )
                    .await;
                    emit(result, format);
                }
                TelegramCommands::Updates { limit } => {
                    let args = json!({ "limit": limit });
                    let result = stateful_call(
                        &http,
                        &cfg,
                        &backend_cfg,
                        "telegram",
                        &backend_cfg.telegram_url,
                        "telegram_get_updates",
                        args,
                        false,
                        None,
                        "updates",
                    )
                    .await;
                    emit(result, format);
                }
            },
            BridgeCommands::Gmail { cmd } => match cmd {
                GmailCommands::List { max_results, query } => {
                    let args = json!({ "max_results": max_results, "query": query });
                    let result = stateful_call(
                        &http,
                        &cfg,
                        &backend_cfg,
                        "gmail",
                        &backend_cfg.gmail_url,
                        "gmail_list_messages",
                        args,
                        false,
                        None,
                        "list",
                    )
                    .await;
                    emit(result, format);
                }
                GmailCommands::Get { message_id } => {
                    let args = json!({ "message_id": &message_id });
                    let result = stateful_call(
                        &http,
                        &cfg,
                        &backend_cfg,
                        "gmail",
                        &backend_cfg.gmail_url,
                        "gmail_get_message",
                        args,
                        false,
                        None,
                        &message_id,
                    )
                    .await;
                    emit(result, format);
                }
                GmailCommands::Send { to, subject, body } => {
                    let result = match read_payload(body, "body") {
                        Ok(body) => {
                            let args = json!({ "to": &to, "subject": subject, "body": body });
                            stateful_call(
                                &http,
                                &cfg,
                                &backend_cfg,
                                "gmail",
                                &backend_cfg.gmail_url,
                                "gmail_send_message",
                                args,
                                true,
                                Some("cli_bridge_gmail_send"),
                                &to,
                            )
                            .await
                        }
                        Err(err) => Err(err),
                    };
                    emit(result, format);
                }
            },
        },
        Commands::Doc { cmd } => match cmd {
            DocCommands::Extract {
                file_path,
                start_page,
                end_page,
            } => {
                let args = json!({
                    "file_path": &file_path,
                    "start_page": start_page,
                    "end_page": end_page,
                });
                let result = stateful_call(
                    &http,
                    &cfg,
                    &backend_cfg,
                    "document",
                    &backend_cfg.document_url,
                    "document_extract_text",
                    args,
                    false,
                    None,
                    &file_path,
                )
                .await;
                emit(result, format);
            }
            DocCommands::Render {
                file_path,
                page_number,
                zoom,
            } => {
                let args = json!({
                    "file_path": &file_path,
                    "page_number": page_number,
                    "zoom": zoom,
                });
                let result = stateful_call(
                    &http,
                    &cfg,
                    &backend_cfg,
                    "document",
                    &backend_cfg.document_url,
                    "document_view_page",
                    args,
                    false,
                    None,
                    &file_path,
                )
                .await;
                emit(result, format);
            }
        },
        Commands::List { group } => {
            emit(list_value(group.as_deref()), format);
        }
        Commands::Describe { command } => {
            let query = command.join(" ");
            emit(describe_value(&query), format);
        }
        Commands::Doctor => {
            let value = doctor_value(&http, &backend_cfg).await;
            emit(Ok(value), format);
        }
        Commands::Fs { cmd } => match cmd {
            FsCommands::Tree {
                path,
                root,
                max_depth,
                include_hidden,
                max_entries,
            } => {
                let result = engine::tree::tree(
                    &cfg,
                    path.as_deref().unwrap_or("."),
                    root.as_deref(),
                    max_depth,
                    include_hidden,
                    max_entries,
                );
                emit(result, format);
            }
            FsCommands::Read {
                path,
                root,
                start_line,
                end_line,
                max_chars,
            } => {
                let result = engine::read::read(
                    &cfg,
                    &path,
                    root.as_deref(),
                    start_line,
                    end_line,
                    max_chars,
                );
                emit(result, format);
            }
            FsCommands::Write {
                path,
                content,
                root,
            } => {
                let result = read_payload(content, "content")
                    .and_then(|c| engine::write::write(&cfg, &path, &c, root.as_deref()));
                let value = result
                    .as_ref()
                    .cloned()
                    .unwrap_or_else(|e| json!({ "status": "error", "error": e }));
                audit_mutation(&cfg, "octofs_write", &path, root.as_deref(), &value);
                emit(result, format);
            }
            FsCommands::Edit {
                path,
                old_text,
                new_text,
                root,
                replace_all,
            } => {
                let result = engine::edit::edit(
                    &cfg,
                    &path,
                    &old_text,
                    &new_text,
                    root.as_deref(),
                    replace_all,
                );
                let value = result
                    .as_ref()
                    .cloned()
                    .unwrap_or_else(|e| json!({ "status": "error", "error": e }));
                audit_mutation(&cfg, "octofs_edit", &path, root.as_deref(), &value);
                emit(result, format);
            }
            FsCommands::Patch { path, patch, root } => {
                let result = read_payload(patch, "patch")
                    .and_then(|p| engine::patch::patch(&cfg, &path, &p, root.as_deref()));
                let value = result
                    .as_ref()
                    .cloned()
                    .unwrap_or_else(|e| json!({ "status": "error", "error": e }));
                audit_mutation(&cfg, "octofs_patch", &path, root.as_deref(), &value);
                emit(result, format);
            }
            FsCommands::Search {
                pattern,
                path,
                root,
                glob,
                case_sensitive,
                max_results,
                include_hidden,
            } => {
                let result = engine::search::search(
                    &cfg,
                    &pattern,
                    &path,
                    root.as_deref(),
                    &glob,
                    case_sensitive,
                    max_results,
                    include_hidden,
                );
                emit(result, format);
            }
            FsCommands::Find {
                pattern,
                path,
                root,
                max_results,
                include_hidden,
            } => {
                let result = engine::find::find(
                    &cfg,
                    &pattern,
                    &path,
                    root.as_deref(),
                    max_results,
                    include_hidden,
                );
                emit(result, format);
            }
            FsCommands::Git {
                root,
                subcommand,
                ref_name,
                path,
                limit,
                staged,
            } => {
                let result = engine::git::git(
                    &cfg,
                    &root,
                    &subcommand,
                    ref_name.as_deref(),
                    path.as_deref(),
                    limit,
                    staged,
                )
                .await;
                emit(result, format);
            }
        },
        Commands::Memory { cmd } => match cmd {
            MemoryCommands::Store {
                namespace,
                content,
                category,
                memory_type,
                validation_status,
                source_task_id,
                tags,
                importance,
                summary,
                project,
                source,
                expires_in_days,
            } => {
                let result = match read_payload(content, "content") {
                    Ok(content) => {
                        let args = json!({
                            "namespace": &namespace,
                            "content": content,
                            "category": category,
                            "memory_type": memory_type,
                            "validation_status": validation_status,
                            "source_task_id": source_task_id,
                            "tags": tags,
                            "importance": importance,
                            "summary": summary,
                            "project": project,
                            "source": source,
                            "expires_in_days": expires_in_days,
                        });
                        stateful_call(
                            &http,
                            &cfg,
                            &backend_cfg,
                            "memory",
                            &backend_cfg.memory_url,
                            "memory_store",
                            args,
                            true,
                            Some("cli_memory_store"),
                            &namespace,
                        )
                        .await
                    }
                    Err(err) => Err(err),
                };
                emit(result, format);
            }
            MemoryCommands::Recall {
                namespace,
                query,
                limit,
                category,
                project,
                min_importance,
            } => {
                let args = json!({
                    "namespace": &namespace,
                    "query": query,
                    "limit": limit,
                    "category": category,
                    "project": project,
                    "min_importance": min_importance,
                });
                let result = stateful_call(
                    &http,
                    &cfg,
                    &backend_cfg,
                    "memory",
                    &backend_cfg.memory_url,
                    "memory_recall",
                    args,
                    false,
                    None,
                    &namespace,
                )
                .await;
                emit(result, format);
            }
            MemoryCommands::Search {
                namespace,
                tags,
                category,
                project,
                since_days,
                limit,
            } => {
                let args = json!({
                    "namespace": &namespace,
                    "tags": tags,
                    "category": category,
                    "project": project,
                    "since_days": since_days,
                    "limit": limit,
                });
                let result = stateful_call(
                    &http,
                    &cfg,
                    &backend_cfg,
                    "memory",
                    &backend_cfg.memory_url,
                    "memory_search",
                    args,
                    false,
                    None,
                    &namespace,
                )
                .await;
                emit(result, format);
            }
            MemoryCommands::Stats { namespace } => {
                let args = json!({ "namespace": &namespace });
                let result = stateful_call(
                    &http,
                    &cfg,
                    &backend_cfg,
                    "memory",
                    &backend_cfg.memory_url,
                    "memory_stats",
                    args,
                    false,
                    None,
                    namespace.as_deref().unwrap_or("all"),
                )
                .await;
                emit(result, format);
            }
            MemoryCommands::Update {
                namespace,
                id,
                updates,
            } => {
                let result = match read_json_payload(updates, "updates") {
                    Ok(updates) => {
                        let args = json!({
                            "namespace": &namespace,
                            "id": id,
                            "updates": updates,
                        });
                        stateful_call(
                            &http,
                            &cfg,
                            &backend_cfg,
                            "memory",
                            &backend_cfg.memory_url,
                            "memory_update",
                            args,
                            true,
                            Some("cli_memory_update"),
                            &namespace,
                        )
                        .await
                    }
                    Err(err) => Err(err),
                };
                emit(result, format);
            }
            MemoryCommands::Forget { namespace, id } => {
                let args = json!({ "namespace": &namespace, "id": id });
                let result = stateful_call(
                    &http,
                    &cfg,
                    &backend_cfg,
                    "memory",
                    &backend_cfg.memory_url,
                    "memory_forget",
                    args,
                    true,
                    Some("cli_memory_forget"),
                    &namespace,
                )
                .await;
                emit(result, format);
            }
            MemoryCommands::Quantize {
                namespace,
                id,
                level,
            } => {
                let args = json!({ "namespace": &namespace, "id": id, "level": level });
                let result = stateful_call(
                    &http,
                    &cfg,
                    &backend_cfg,
                    "memory",
                    &backend_cfg.memory_url,
                    "memory_quantize",
                    args,
                    true,
                    Some("cli_memory_quantize"),
                    &namespace,
                )
                .await;
                emit(result, format);
            }
            MemoryCommands::Evaluate {
                namespace,
                id,
                new_status,
            } => {
                let args = json!({
                    "namespace": &namespace,
                    "id": id,
                    "new_status": new_status,
                });
                let result = stateful_call(
                    &http,
                    &cfg,
                    &backend_cfg,
                    "memory",
                    &backend_cfg.memory_url,
                    "memory_evaluate",
                    args,
                    true,
                    Some("cli_memory_evaluate"),
                    &namespace,
                )
                .await;
                emit(result, format);
            }
            MemoryCommands::ExtractStore {
                namespace,
                conversation,
                category,
                project,
            } => {
                let result = match read_payload(conversation, "conversation") {
                    Ok(conversation) => {
                        let args = json!({
                            "namespace": &namespace,
                            "conversation_text": conversation,
                            "category": category,
                            "project": project,
                        });
                        stateful_call(
                            &http,
                            &cfg,
                            &backend_cfg,
                            "memory",
                            &backend_cfg.memory_url,
                            "memory_extract_and_store",
                            args,
                            true,
                            Some("cli_memory_extract_store"),
                            &namespace,
                        )
                        .await
                    }
                    Err(err) => Err(err),
                };
                emit(result, format);
            }
        },
        Commands::Hindsight { cmd } => match cmd {
            HindsightCommands::Advice { task, limit } => {
                let args = json!({ "current_task": &task, "limit": limit });
                let result = stateful_call(
                    &http,
                    &cfg,
                    &backend_cfg,
                    "memory",
                    &backend_cfg.memory_url,
                    "hindsight_search_advice",
                    args,
                    false,
                    None,
                    &task,
                )
                .await;
                emit(result, format);
            }
            HindsightCommands::Store {
                task,
                action,
                outcome,
                success,
            } => {
                let args = json!({
                    "task_description": &task,
                    "action_taken": action,
                    "outcome": outcome,
                    "success": success,
                });
                let result = stateful_call(
                    &http,
                    &cfg,
                    &backend_cfg,
                    "memory",
                    &backend_cfg.memory_url,
                    "hindsight_store_experience",
                    args,
                    true,
                    Some("cli_hindsight_store"),
                    &task,
                )
                .await;
                emit(result, format);
            }
            HindsightCommands::Reflect {
                experience_id,
                lesson,
                advice,
            } => {
                let args = json!({
                    "experience_id": &experience_id,
                    "lesson": lesson,
                    "advice_for_future": advice,
                });
                let result = stateful_call(
                    &http,
                    &cfg,
                    &backend_cfg,
                    "memory",
                    &backend_cfg.memory_url,
                    "hindsight_reflect_and_learn",
                    args,
                    true,
                    Some("cli_hindsight_reflect"),
                    &experience_id,
                )
                .await;
                emit(result, format);
            }
        },
        Commands::Knowledge { cmd } => match cmd {
            KnowledgeCommands::Index {
                project,
                root,
                max_files,
            } => {
                let args = json!({
                    "project": &project,
                    "root": root,
                    "max_files": max_files,
                });
                let result = stateful_call(
                    &http,
                    &cfg,
                    &backend_cfg,
                    "knowledge",
                    &backend_cfg.knowledge_url,
                    "knowledge_index",
                    args,
                    true,
                    Some("cli_knowledge_index"),
                    &project,
                )
                .await;
                emit(result, format);
            }
            KnowledgeCommands::Reindex {
                project,
                root,
                max_files,
            } => {
                let args = json!({
                    "project": &project,
                    "root": root,
                    "max_files": max_files,
                });
                let result = stateful_call(
                    &http,
                    &cfg,
                    &backend_cfg,
                    "knowledge",
                    &backend_cfg.knowledge_url,
                    "knowledge_reindex",
                    args,
                    true,
                    Some("cli_knowledge_reindex"),
                    &project,
                )
                .await;
                emit(result, format);
            }
            KnowledgeCommands::Search {
                query,
                project,
                limit,
            } => {
                let args = json!({
                    "query": query,
                    "project": &project,
                    "limit": limit,
                });
                let result = stateful_call(
                    &http,
                    &cfg,
                    &backend_cfg,
                    "knowledge",
                    &backend_cfg.knowledge_url,
                    "knowledge_search",
                    args,
                    false,
                    None,
                    project.as_deref().unwrap_or("all"),
                )
                .await;
                emit(result, format);
            }
            KnowledgeCommands::Stats { project } => {
                let args = json!({ "project": &project });
                let result = stateful_call(
                    &http,
                    &cfg,
                    &backend_cfg,
                    "knowledge",
                    &backend_cfg.knowledge_url,
                    "knowledge_stats",
                    args,
                    false,
                    None,
                    project.as_deref().unwrap_or("all"),
                )
                .await;
                emit(result, format);
            }
            KnowledgeCommands::Forget { project } => {
                let args = json!({ "project": &project });
                let result = stateful_call(
                    &http,
                    &cfg,
                    &backend_cfg,
                    "knowledge",
                    &backend_cfg.knowledge_url,
                    "knowledge_forget_project",
                    args,
                    true,
                    Some("cli_knowledge_forget"),
                    &project,
                )
                .await;
                emit(result, format);
            }
        },
        Commands::Skill { cmd } => match cmd {
            SkillCommands::Register {
                name,
                description,
                prompt_template,
                namespace,
                category,
                triggers,
                tools_required,
                examples,
                skill_version,
            } => {
                let result = match read_payload(prompt_template, "prompt-template") {
                    Ok(prompt_template) => {
                        let args = json!({
                            "name": &name,
                            "description": description,
                            "prompt_template": prompt_template,
                            "namespace": namespace,
                            "category": category,
                            "triggers": triggers,
                            "tools_required": tools_required,
                            "examples": examples,
                            "version": skill_version,
                        });
                        stateful_call(
                            &http,
                            &cfg,
                            &backend_cfg,
                            "skills",
                            &backend_cfg.skills_url,
                            "skill_register",
                            args,
                            true,
                            Some("cli_skill_register"),
                            &name,
                        )
                        .await
                    }
                    Err(err) => Err(err),
                };
                emit(result, format);
            }
            SkillCommands::Recall {
                query,
                namespace,
                limit,
            } => {
                let args = json!({
                    "query": query,
                    "namespace": &namespace,
                    "limit": limit,
                });
                let result = stateful_call(
                    &http,
                    &cfg,
                    &backend_cfg,
                    "skills",
                    &backend_cfg.skills_url,
                    "skill_recall",
                    args,
                    false,
                    None,
                    namespace.as_deref().unwrap_or("all"),
                )
                .await;
                emit(result, format);
            }
            SkillCommands::List {
                namespace,
                category,
                limit,
            } => {
                let args = json!({
                    "namespace": &namespace,
                    "category": category,
                    "limit": limit,
                });
                let result = stateful_call(
                    &http,
                    &cfg,
                    &backend_cfg,
                    "skills",
                    &backend_cfg.skills_url,
                    "skill_list",
                    args,
                    false,
                    None,
                    namespace.as_deref().unwrap_or("all"),
                )
                .await;
                emit(result, format);
            }
            SkillCommands::Load { name, namespace } => {
                let args = json!({ "name": &name, "namespace": namespace });
                let result = stateful_call(
                    &http,
                    &cfg,
                    &backend_cfg,
                    "skills",
                    &backend_cfg.skills_url,
                    "skill_load",
                    args,
                    false,
                    None,
                    &name,
                )
                .await;
                emit(result, format);
            }
            SkillCommands::Retrieve { name, namespace } => {
                let args = json!({ "name": &name, "namespace": namespace });
                let result = stateful_call(
                    &http,
                    &cfg,
                    &backend_cfg,
                    "skills",
                    &backend_cfg.skills_url,
                    "skill_load",
                    args,
                    false,
                    None,
                    &name,
                )
                .await;
                emit(result, format);
            }
            SkillCommands::LoadRegistry { registry_dir } => {
                let args = json!({ "registry_dir": &registry_dir });
                let result = stateful_call(
                    &http,
                    &cfg,
                    &backend_cfg,
                    "skills",
                    &backend_cfg.skills_url,
                    "skill_load_registry",
                    args,
                    true,
                    Some("cli_skill_load_registry"),
                    registry_dir.as_deref().unwrap_or("skills"),
                )
                .await;
                emit(result, format);
            }
            SkillCommands::Update {
                name,
                namespace,
                updates,
            } => {
                let result = match read_json_payload(updates, "updates") {
                    Ok(updates) => {
                        let args = json!({
                            "name": &name,
                            "namespace": namespace,
                            "updates": updates,
                        });
                        stateful_call(
                            &http,
                            &cfg,
                            &backend_cfg,
                            "skills",
                            &backend_cfg.skills_url,
                            "skill_update",
                            args,
                            true,
                            Some("cli_skill_update"),
                            &name,
                        )
                        .await
                    }
                    Err(err) => Err(err),
                };
                emit(result, format);
            }
            SkillCommands::Delete { name, namespace } => {
                let args = json!({ "name": &name, "namespace": namespace });
                let result = stateful_call(
                    &http,
                    &cfg,
                    &backend_cfg,
                    "skills",
                    &backend_cfg.skills_url,
                    "skill_delete",
                    args,
                    true,
                    Some("cli_skill_delete"),
                    &name,
                )
                .await;
                emit(result, format);
            }
        },
        Commands::Sys { cmd } => match cmd {
            SysCommands::Info => emit(Ok(system::get_system_info()), format),
            SysCommands::Env { name } => emit(Ok(system::get_env_variable(&name)), format),
            SysCommands::Hash { text, algorithm } => {
                let result = security::hash_string(&text, &algorithm)
                    .map(|hash| json!({ "status": "ok", "hash": hash }));
                emit(result, format);
            }
            SysCommands::Validate {
                value,
                schema_type,
                max_length,
            } => emit(
                Ok(security::validate_input(&value, &schema_type, max_length)),
                format,
            ),
            SysCommands::Sanitize { text, max_length } => {
                let sanitized = security::sanitize_string(&text, max_length);
                emit(
                    Ok(json!({ "status": "ok", "sanitized": sanitized })),
                    format,
                );
            }
            SysCommands::Audit {
                action,
                resource,
                result,
                metadata,
            } => {
                let mut metadata = match metadata {
                    Some(raw) => match read_json_payload(Some(raw), "metadata") {
                        Ok(value) => Some(value),
                        Err(err) => emit(Err(err), format),
                    },
                    None => None,
                };
                if let Some(value) = &mut metadata {
                    policy.redact(value);
                }
                let outcome = mcp_core_rs::audit::append(
                    &cfg.mcp_root,
                    &action,
                    &resource,
                    &result,
                    metadata,
                );
                emit(
                    outcome.map(|id| json!({ "status": "ok", "id": id })),
                    format,
                );
            }
        },
        Commands::Net { cmd } => match cmd {
            NetCommands::Check { url, timeout } => {
                let result = web::check_url_status(&url, timeout).await;
                emit(result, format);
            }
            NetCommands::Fetch {
                url,
                extract_text,
                timeout,
                max_chars,
            } => {
                let result = web::fetch_url(&url, extract_text, timeout, max_chars).await;
                emit(result, format);
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    fn collect_clap_paths(cmd: &clap::Command, prefix: &str, out: &mut Vec<String>) {
        for sub in cmd.get_subcommands() {
            let name = sub.get_name();
            if name == "help" {
                continue;
            }
            let path = format!("{prefix} {name}");
            let has_subs = sub.get_subcommands().any(|s| s.get_name() != "help");
            if has_subs {
                collect_clap_paths(sub, &path, out);
            } else {
                out.push(path);
            }
        }
    }

    #[test]
    fn registry_matches_clap_commands_and_args() {
        let cmd = Cli::command();
        let mut clap_names: Vec<String> = Vec::new();
        for group in cmd.get_subcommands() {
            let group_name = group.get_name();
            if group_name == "help" {
                continue;
            }
            if !group.get_subcommands().any(|s| s.get_name() != "help") {
                continue;
            }
            collect_clap_paths(group, group_name, &mut clap_names);
        }
        let mut reg_names: Vec<String> = registry::COMMANDS
            .iter()
            .map(|c| format!("{} {}", c.group, c.command))
            .collect();
        clap_names.sort();
        reg_names.sort();
        assert_eq!(clap_names, reg_names);

        for spec in registry::COMMANDS {
            let mut sub = cmd
                .find_subcommand(spec.group)
                .expect("group exists in clap");
            for token in spec.command.split_whitespace() {
                sub = sub.find_subcommand(token).expect("command exists in clap");
            }
            let mut clap_args: Vec<String> = sub
                .get_arguments()
                .filter(|a| a.get_id() != "help" && a.get_id() != "version")
                .map(|a| {
                    a.get_long()
                        .map(|l| format!("--{l}"))
                        .unwrap_or_else(|| a.get_id().to_string())
                })
                .collect();
            let mut reg_args: Vec<String> = spec
                .args
                .iter()
                .map(|a| {
                    a.flag
                        .map(|f| f.to_string())
                        .unwrap_or_else(|| a.name.to_string())
                })
                .collect();
            clap_args.sort();
            reg_args.sort();
            assert_eq!(
                clap_args, reg_args,
                "arg mismatch for {} {}",
                spec.group, spec.command
            );
        }
    }

    #[test]
    fn describe_resolves_aliases_and_rejects_unknown() {
        assert_eq!(registry::resolve("fs tree").unwrap().command, "tree");
        assert_eq!(registry::resolve("fs.tree").unwrap().command, "tree");
        assert_eq!(registry::resolve("fs:read").unwrap().command, "read");
        assert_eq!(registry::resolve("tree").unwrap().command, "tree");
        assert!(registry::resolve("fs nope").is_err());
        assert!(registry::resolve("nope").is_err());
    }

    #[test]
    fn list_and_describe_shapes() {
        let list = list_value(Some("fs")).unwrap();
        assert_eq!(list["status"], "ok");
        assert_eq!(list["command_count"], 8);
        assert_eq!(list["commands"].as_array().unwrap().len(), 8);

        let desc = describe_value("fs write").unwrap();
        assert_eq!(desc["name"], "fs write");
        assert_eq!(desc["mutating"], true);
        assert_eq!(desc["permission"], "write");
        assert_eq!(desc["schema_version"], "1");
        assert!(desc["args"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["name"] == "content"));
        assert!(desc["output"]["success_fields"]
            .as_array()
            .unwrap()
            .contains(&json!("bytes")));
        assert!(describe_value("fs nope").is_err());
    }
}
