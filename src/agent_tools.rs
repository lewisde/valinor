use std::path::{Path, PathBuf};

use serde_json::json;

use crate::llm::{ToolDefinition, ToolFunction};

pub fn tool_definitions() -> Vec<ToolDefinition> {
    vec![
        ToolDefinition {
            kind: "function".into(),
            function: ToolFunction {
                name: "list_files".into(),
                description: "List files and directories under a workspace path. Read-only.".into(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "path": {
                            "type": "string",
                            "description": "Absolute or workspace-relative directory path. Defaults to workspace root."
                        },
                        "max_entries": {
                            "type": "integer",
                            "description": "Maximum entries to return (default 200)."
                        }
                    },
                    "additionalProperties": false
                }),
            },
        },
        ToolDefinition {
            kind: "function".into(),
            function: ToolFunction {
                name: "read_file".into(),
                description: "Read a UTF-8 text file from the workspace. Read-only.".into(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "path": {
                            "type": "string",
                            "description": "Absolute or workspace-relative file path."
                        },
                        "start_line": {
                            "type": "integer",
                            "description": "1-based start line (optional)."
                        },
                        "end_line": {
                            "type": "integer",
                            "description": "1-based inclusive end line (optional)."
                        },
                        "max_chars": {
                            "type": "integer",
                            "description": "Maximum characters to return (default 12000)."
                        }
                    },
                    "required": ["path"],
                    "additionalProperties": false
                }),
            },
        },
        ToolDefinition {
            kind: "function".into(),
            function: ToolFunction {
                name: "search_text".into(),
                description: "Search text in workspace files using ripgrep (rg). Read-only.".into(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "pattern": {
                            "type": "string",
                            "description": "Text/regex pattern to search for."
                        },
                        "path": {
                            "type": "string",
                            "description": "Directory/file path to search (defaults to workspace root)."
                        },
                        "glob": {
                            "type": "string",
                            "description": "Optional glob filter like '*.rs'."
                        },
                        "max_results": {
                            "type": "integer",
                            "description": "Maximum matching lines to return (default 100)."
                        }
                    },
                    "required": ["pattern"],
                    "additionalProperties": false
                }),
            },
        },
        ToolDefinition {
            kind: "function".into(),
            function: ToolFunction {
                name: "git_status".into(),
                description: "Get git status for a workspace repository. Read-only.".into(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "path": {
                            "type": "string",
                            "description": "Workspace/repo path (defaults to workspace root)."
                        }
                    },
                    "additionalProperties": false
                }),
            },
        },
        ToolDefinition {
            kind: "function".into(),
            function: ToolFunction {
                name: "git_diff".into(),
                description: "Get git diff for a workspace repository. Read-only.".into(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "path": {
                            "type": "string",
                            "description": "Workspace/repo path (defaults to workspace root)."
                        },
                        "staged": {
                            "type": "boolean",
                            "description": "Show staged diff (--cached)."
                        },
                        "max_chars": {
                            "type": "integer",
                            "description": "Maximum characters to return (default 12000)."
                        }
                    },
                    "additionalProperties": false
                }),
            },
        },
        ToolDefinition {
            kind: "function".into(),
            function: ToolFunction {
                name: "propose_edit_file".into(),
                description: "Propose an exact text replacement in a file. DOES NOT apply changes; creates a pending proposal the user must Accept or Reject in the UI.".into(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "path": {
                            "type": "string",
                            "description": "Absolute or workspace-relative file path."
                        },
                        "old_string": {
                            "type": "string",
                            "description": "Exact text to find (must match once)."
                        },
                        "new_string": {
                            "type": "string",
                            "description": "Replacement text."
                        },
                        "description": {
                            "type": "string",
                            "description": "Short description of the change."
                        }
                    },
                    "required": ["path", "old_string", "new_string"],
                    "additionalProperties": false
                }),
            },
        },
        ToolDefinition {
            kind: "function".into(),
            function: ToolFunction {
                name: "open_file".into(),
                description: "Open a file in the Valinor editor (optionally at a line).".into(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Absolute or workspace-relative file path." },
                        "line": { "type": "integer", "description": "1-based line number to focus (optional)." }
                    },
                    "required": ["path"],
                    "additionalProperties": false
                }),
            },
        },
        ToolDefinition {
            kind: "function".into(),
            function: ToolFunction {
                name: "list_open_tabs".into(),
                description: "List currently open editor tabs.".into(),
                parameters: json!({
                    "type": "object",
                    "properties": {},
                    "additionalProperties": false
                }),
            },
        },
        ToolDefinition {
            kind: "function".into(),
            function: ToolFunction {
                name: "highlight_lines".into(),
                description: "Highlight/select a line range in an open editor tab (use open_file first if needed).".into(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "File path of an open tab." },
                        "start_line": { "type": "integer", "description": "1-based start line." },
                        "end_line": { "type": "integer", "description": "1-based end line (inclusive). Defaults to start_line." }
                    },
                    "required": ["path", "start_line"],
                    "additionalProperties": false
                }),
            },
        },
    ]
}

#[derive(Debug, Clone)]
pub struct ToolContext {
    pub workspace_roots: Vec<PathBuf>,
}

impl ToolContext {
    pub fn primary_root(&self) -> Option<&Path> {
        self.workspace_roots.first().map(|p| p.as_path())
    }

    pub fn resolve_path(&self, raw: Option<&str>) -> Result<PathBuf, String> {
        let Some(root) = self.primary_root() else {
            return Err("No workspace folder is open.".into());
        };
        let path = match raw.map(str::trim).filter(|s| !s.is_empty()) {
            Some(p) => {
                let p = PathBuf::from(p);
                if p.is_absolute() { p } else { root.join(p) }
            }
            None => root.to_path_buf(),
        };
        let canonical = std::fs::canonicalize(&path)
            .map_err(|e| format!("Failed to resolve path {}: {e}", path.display()))?;
        // Keep access within workspace roots.
        let allowed = self.workspace_roots.iter().any(|r| {
            std::fs::canonicalize(r)
                .map(|rr| canonical.starts_with(&rr))
                .unwrap_or(false)
        });
        if !allowed {
            return Err("Path is outside the workspace.".into());
        }
        Ok(canonical)
    }
}

pub fn execute_tool(name: &str, arguments: &str, ctx: &ToolContext) -> String {
    let args: serde_json::Value = serde_json::from_str(arguments).unwrap_or_else(|_| json!({}));
    let result = match name {
        "list_files" => tool_list_files(&args, ctx),
        "read_file" => tool_read_file(&args, ctx),
        "search_text" => tool_search_text(&args, ctx),
        "git_status" => tool_git_status(&args, ctx),
        "git_diff" => tool_git_diff(&args, ctx),
        _ => Err(format!("Unknown tool: {name}")),
    };
    match result {
        Ok(v) => v,
        Err(e) => format!("ERROR: {e}"),
    }
}

fn tool_list_files(args: &serde_json::Value, ctx: &ToolContext) -> Result<String, String> {
    let path = ctx.resolve_path(args.get("path").and_then(|v| v.as_str()))?;
    let max_entries = args
        .get("max_entries")
        .and_then(|v| v.as_u64())
        .unwrap_or(200) as usize;
    let mut entries = std::fs::read_dir(&path)
        .map_err(|e| format!("Failed to read dir {}: {e}", path.display()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("Failed to read dir entry: {e}"))?;
    entries.sort_by_key(|e| e.file_name());
    let mut out = format!("Directory: {}\n", path.display());
    for entry in entries.into_iter().take(max_entries) {
        let p = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        let meta = entry.metadata().ok();
        let kind = if meta.as_ref().is_some_and(|m| m.is_dir()) {
            "dir"
        } else {
            "file"
        };
        out.push_str(&format!("- [{kind}] {name}\n"));
        let _ = p;
    }
    Ok(out)
}

fn tool_read_file(args: &serde_json::Value, ctx: &ToolContext) -> Result<String, String> {
    let path = ctx.resolve_path(args.get("path").and_then(|v| v.as_str()))?;
    let content = std::fs::read_to_string(&path)
        .map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
    let max_chars = args
        .get("max_chars")
        .and_then(|v| v.as_u64())
        .unwrap_or(12_000) as usize;
    let start_line = args
        .get("start_line")
        .and_then(|v| v.as_u64())
        .map(|v| v as usize);
    let end_line = args
        .get("end_line")
        .and_then(|v| v.as_u64())
        .map(|v| v as usize);

    let lines: Vec<&str> = content.lines().collect();
    let (start_idx, end_idx) = match (start_line, end_line) {
        (Some(s), Some(e)) => (s.saturating_sub(1), e.min(lines.len())),
        (Some(s), None) => (s.saturating_sub(1), lines.len()),
        _ => (0, lines.len()),
    };
    let mut out = format!("File: {}\n", path.display());
    let mut chars = 0usize;
    for (i, line) in lines.iter().enumerate().take(end_idx).skip(start_idx) {
        let line_out = format!("{:>5}: {}\n", i + 1, line);
        chars += line_out.chars().count();
        if chars > max_chars {
            out.push_str("\n[truncated]\n");
            break;
        }
        out.push_str(&line_out);
    }
    Ok(out)
}

fn tool_search_text(args: &serde_json::Value, ctx: &ToolContext) -> Result<String, String> {
    let pattern = args
        .get("pattern")
        .and_then(|v| v.as_str())
        .ok_or("Missing pattern")?;
    let path = ctx.resolve_path(args.get("path").and_then(|v| v.as_str()))?;
    let max_results = args
        .get("max_results")
        .and_then(|v| v.as_u64())
        .unwrap_or(100) as usize;
    let mut cmd = std::process::Command::new("rg");
    cmd.arg("--line-number")
        .arg("--no-heading")
        .arg("--color")
        .arg("never");
    if let Some(glob) = args.get("glob").and_then(|v| v.as_str()) {
        cmd.arg("--glob").arg(glob);
    }
    cmd.arg(pattern).arg(&path);
    let output = cmd.output().map_err(|e| format!("Failed to run rg: {e}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !output.status.success() && output.status.code() != Some(1) {
        return Err(format!("rg error: {}", stderr.trim()));
    }
    let mut out = String::new();
    for (i, line) in stdout.lines().take(max_results).enumerate() {
        out.push_str(line);
        out.push('\n');
        if i + 1 == max_results {
            out.push_str("[truncated]\n");
        }
    }
    if out.is_empty() {
        out.push_str("No matches.\n");
    }
    Ok(out)
}

fn tool_git_status(args: &serde_json::Value, ctx: &ToolContext) -> Result<String, String> {
    let path = ctx.resolve_path(args.get("path").and_then(|v| v.as_str()))?;
    let root = find_git_root(&path).unwrap_or(path);
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(&root)
        .arg("status")
        .arg("--short")
        .arg("--branch")
        .output()
        .map_err(|e| format!("Failed to run git: {e}"))?;
    let mut s = String::from_utf8_lossy(&out.stdout).to_string();
    let err = String::from_utf8_lossy(&out.stderr);
    if !out.status.success() {
        return Err(format!("git status failed: {}", err.trim()));
    }
    if s.trim().is_empty() {
        s.push_str("(clean)\n");
    }
    Ok(s)
}

fn tool_git_diff(args: &serde_json::Value, ctx: &ToolContext) -> Result<String, String> {
    let path = ctx.resolve_path(args.get("path").and_then(|v| v.as_str()))?;
    let root = find_git_root(&path).unwrap_or(path);
    let max_chars = args
        .get("max_chars")
        .and_then(|v| v.as_u64())
        .unwrap_or(12_000) as usize;
    let mut cmd = std::process::Command::new("git");
    cmd.arg("-C").arg(&root).arg("diff");
    if args
        .get("staged")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        cmd.arg("--cached");
    }
    let out = cmd
        .output()
        .map_err(|e| format!("Failed to run git: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "git diff failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let mut s = String::from_utf8_lossy(&out.stdout).to_string();
    if s.trim().is_empty() {
        s = "(no diff)\n".into();
    }
    if s.chars().count() > max_chars {
        s = s.chars().take(max_chars).collect::<String>() + "\n[truncated]\n";
    }
    Ok(s)
}

fn find_git_root(path: &Path) -> Option<PathBuf> {
    let mut cur = if path.is_dir() {
        path.to_path_buf()
    } else {
        path.parent()?.to_path_buf()
    };
    loop {
        if cur.join(".git").exists() {
            return Some(cur);
        }
        if !cur.pop() {
            return None;
        }
    }
}
