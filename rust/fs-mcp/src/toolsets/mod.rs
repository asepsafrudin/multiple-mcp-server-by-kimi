//! Toolset selection, shared state, and the MCP handler type.

pub mod compat;
pub mod core;
pub mod octofs;

use std::sync::Arc;

use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::model::{CallToolResult, ContentBlock};
use serde_json::Value;

use crate::config::Config;

/// Named tool groups exposed by `--toolset`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Toolset {
    All,
    Octofs,
    Core,
    Compat,
}

impl Toolset {
    pub fn parse(value: &str) -> Option<Toolset> {
        match value.trim().to_ascii_lowercase().as_str() {
            "all" => Some(Toolset::All),
            "octofs" => Some(Toolset::Octofs),
            "core" => Some(Toolset::Core),
            "compat" => Some(Toolset::Compat),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Toolset::All => "all",
            Toolset::Octofs => "octofs",
            Toolset::Core => "core",
            Toolset::Compat => "compat",
        }
    }
}

/// Process-wide state shared by every handler clone.
pub struct AppState {
    pub config: Config,
    pub toolset: Toolset,
    pub enabled_tools: Option<Vec<String>>,
}

#[derive(Clone)]
pub struct FsTools {
    pub state: Arc<AppState>,
}

pub fn ok_json(value: Value) -> CallToolResult {
    CallToolResult::success(vec![ContentBlock::text(value.to_string())])
}

pub fn ok_text(text: impl Into<String>) -> CallToolResult {
    CallToolResult::success(vec![ContentBlock::text(text)])
}

pub fn tool_err(message: impl Into<String>) -> CallToolResult {
    CallToolResult::error(vec![ContentBlock::text(message)])
}

impl FsTools {
    /// Build the router for this instance's toolset, applying `--enabled-tools`.
    pub fn build_router(&self) -> ToolRouter<Self> {
        let mut router: ToolRouter<Self> = match self.state.toolset {
            Toolset::All => {
                let mut merged = octofs::router();
                merged.merge(core::router());
                merged
            }
            Toolset::Octofs => octofs::router(),
            Toolset::Core => core::router(),
            // Compat tools live on `CompatTools` (name collisions with core).
            Toolset::Compat => ToolRouter::new(),
        };
        if let Some(enabled) = &self.state.enabled_tools {
            let to_disable: Vec<_> = router
                .list_all()
                .into_iter()
                .map(|t| t.name)
                .filter(|name| !enabled.iter().any(|e| e == name.as_ref()))
                .collect();
            for name in to_disable {
                router.disable_route(name);
            }
        }
        router
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::test_config;
    use std::collections::BTreeSet;

    fn names_for(toolset: Toolset, enabled: Option<Vec<&str>>) -> Vec<String> {
        let (_dir, cfg) = test_config("router");
        let state = Arc::new(AppState {
            config: cfg,
            toolset,
            enabled_tools: enabled.map(|list| list.into_iter().map(String::from).collect()),
        });
        let mut names: Vec<String> = if toolset == Toolset::Compat {
            compat::CompatTools { state }
                .build_router()
                .list_all()
                .into_iter()
                .map(|t| t.name.to_string())
                .collect()
        } else {
            FsTools { state }
                .build_router()
                .list_all()
                .into_iter()
                .map(|t| t.name.to_string())
                .collect()
        };
        names.sort();
        names
    }

    #[test]
    fn parses_toolsets() {
        assert_eq!(Toolset::parse("octofs"), Some(Toolset::Octofs));
        assert_eq!(Toolset::parse(" ALL "), Some(Toolset::All));
        assert_eq!(Toolset::parse("core"), Some(Toolset::Core));
        assert_eq!(Toolset::parse("compat"), Some(Toolset::Compat));
        assert_eq!(Toolset::parse("bogus"), None);
        assert_eq!(Toolset::Octofs.as_str(), "octofs");
    }

    #[test]
    fn router_counts_per_toolset() {
        assert_eq!(names_for(Toolset::Octofs, None).len(), 8);
        assert_eq!(names_for(Toolset::Core, None).len(), 9);
        let compat = names_for(Toolset::Compat, None);
        assert_eq!(compat.len(), 24);
        let compat_unique: BTreeSet<&String> = compat.iter().collect();
        assert_eq!(compat_unique.len(), 24);
        assert!(compat.contains(&"zip_directory".to_string()));
        let all = names_for(Toolset::All, None);
        assert_eq!(all.len(), 17);
        let unique: BTreeSet<&String> = all.iter().collect();
        assert_eq!(unique.len(), 17);
        assert!(all.contains(&"octofs_tree".to_string()));
        assert!(all.contains(&"read_file".to_string()));
        assert!(all.contains(&"list_allowed_directories".to_string()));
    }

    #[test]
    fn enabled_tools_filters_merged_router() {
        let names = names_for(Toolset::All, Some(vec!["octofs_read", "read_file"]));
        assert_eq!(
            names,
            vec!["octofs_read".to_string(), "read_file".to_string()]
        );
        let core_only = names_for(Toolset::Core, Some(vec!["get_file_info"]));
        assert_eq!(core_only, vec!["get_file_info".to_string()]);
    }
}
