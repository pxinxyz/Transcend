//! Language Server Protocol (LSP) Engine
//!
//! Exposes compiler-backed semantic intelligence (definitions, references,
//! type hover, compiler diagnostics) with instant Tree-sitter fallback.

pub mod bridge;
pub mod distiller;
pub mod fallback;
pub mod installer;
pub mod pool;
pub mod protocol;
pub mod registry;
pub mod session;

use std::fs;
use std::path::Path;
use transcend_protocol::{
    LspDefinitionRequest, LspDefinitionResponse, LspDiagnosticsRequest, LspDiagnosticsResponse,
    LspHoverRequest, LspHoverResponse, LspInstallRequest, LspInstallResponse, LspReferencesRequest,
    LspReferencesResponse, LspStatusRequest, LspStatusResponse,
};

use crate::{CoreError, NativeEngine};
use bridge::SymbolCoordinateBridge;
use fallback::HeuristicFallback;
use pool::LspSessionPool;

/// How long to keep retrying a definition query while the server is still indexing.
///
/// rust-analyzer can need tens of seconds on a cold clone. Waiting is strictly better
/// than answering from a textual heuristic, because the caller asked for a
/// compiler-resolved result and the response says which engine produced it.
const COLD_START_GRACE: std::time::Duration = std::time::Duration::from_secs(90);

/// Delay between retries inside the cold-start window.
const COLD_START_POLL_INTERVAL: std::time::Duration = std::time::Duration::from_secs(3);

/// The central LSP Engine coordinating sessions, coordinate translation, and fallback.
#[derive(Clone, Default)]
pub struct LspEngine {
    pool: LspSessionPool,
}

impl LspEngine {
    pub fn new() -> Self {
        Self {
            pool: LspSessionPool::new(),
        }
    }

    async fn target(
        path: &Path,
        symbol: Option<String>,
        line: Option<usize>,
        character: Option<usize>,
    ) -> Result<(Option<(u32, u32)>, Option<String>), CoreError> {
        let file = path.to_owned();
        tokio::task::spawn_blocking(move || {
            let content = fs::read_to_string(&file).unwrap_or_default();
            let position = SymbolCoordinateBridge::resolve_position(
                &file,
                &content,
                symbol.as_deref(),
                line,
                character,
            )
            .ok();
            let name = symbol
                .filter(|s| !s.rsplit("::").next().unwrap_or_default().trim().is_empty())
                .or_else(|| {
                    position.and_then(|pos| {
                        SymbolCoordinateBridge::identifier_at(&content, pos).map(str::to_owned)
                    })
                });
            (position, name)
        })
        .await
        .map_err(|e| CoreError::General(e.to_string()))
    }

    async fn fallback<T: Send + 'static>(
        engine: &NativeEngine,
        path: &Path,
        name: Option<String>,
        operation: impl FnOnce(&NativeEngine, &Path, &str) -> T + Send + 'static,
    ) -> Result<T, CoreError> {
        let name = name.ok_or_else(|| {
            CoreError::InvalidInput(
                "Provide a symbol or a position on an identifier for the heuristic fallback".into(),
            )
        })?;
        let engine = engine.clone();
        let file = path.to_owned();
        tokio::task::spawn_blocking(move || operation(&engine, &file, &name))
            .await
            .map_err(|e| CoreError::General(e.to_string()))
    }

    /// Go to compiler-resolved definition, falling back to Tree-sitter heuristic.
    pub async fn goto_definition(
        &self,
        engine: &NativeEngine,
        req: &LspDefinitionRequest,
    ) -> Result<LspDefinitionResponse, CoreError> {
        let file_path = Path::new(&req.path);
        let (pos, name) =
            Self::target(file_path, req.symbol.clone(), req.line, req.character).await?;

        if let Some((line_0, col_0)) = pos
            && let Ok(Some((session, _))) = self.pool.get_or_spawn(file_path).await
        {
            let engine_label = format!("lsp:{}", session.binary_name);

            // First attempt: on a warm server this is the only one.
            if let Ok(targets) = session.goto_definition(file_path, line_0, col_0).await
                && !targets.is_empty()
            {
                return Ok(LspDefinitionResponse {
                    targets,
                    engine: engine_label,
                });
            }

            // A cold server returns nothing until it has indexed the project, and an
            // empty answer is indistinguishable from "no definition". Retry for a
            // bounded window so the first query after a fresh clone still gets compiler
            // precision instead of silently degrading to the textual heuristic.
            let deadline = tokio::time::Instant::now() + COLD_START_GRACE;
            while !session.is_closed()
                && !session.is_warmed()
                && tokio::time::Instant::now() < deadline
            {
                tokio::time::sleep(COLD_START_POLL_INTERVAL).await;
                if let Ok(targets) = session.goto_definition(file_path, line_0, col_0).await
                    && !targets.is_empty()
                {
                    return Ok(LspDefinitionResponse {
                        targets,
                        engine: engine_label,
                    });
                }
            }
        }

        // 3. Fallback to Tree-sitter heuristic
        Self::fallback(engine, file_path, name, HeuristicFallback::goto_definition).await
    }

    /// Find compiler-resolved references and call sites across the workspace.
    pub async fn find_references(
        &self,
        engine: &NativeEngine,
        req: &LspReferencesRequest,
    ) -> Result<LspReferencesResponse, CoreError> {
        let file_path = Path::new(&req.path);
        let limit = req.limit.unwrap_or(50);
        let include_decl = req.include_declaration.unwrap_or(false);
        let (pos, name) =
            Self::target(file_path, req.symbol.clone(), req.line, req.character).await?;

        if let Some((line_0, col_0)) = pos
            && let Ok(Some((session, _))) = self.pool.get_or_spawn(file_path).await
            && let Ok((references, total_found, truncated)) = session
                .find_references(file_path, line_0, col_0, include_decl, limit)
                .await
            && !references.is_empty()
        {
            return Ok(LspReferencesResponse {
                total_found,
                references,
                truncated,
                engine: format!("lsp:{}", session.binary_name),
            });
        }

        Self::fallback(engine, file_path, name, move |engine, path, name| {
            HeuristicFallback::find_references(engine, path, name, include_decl, limit)
        })
        .await
    }

    /// Inspect inferred type signature and documentation.
    pub async fn hover(
        &self,
        engine: &NativeEngine,
        req: &LspHoverRequest,
    ) -> Result<LspHoverResponse, CoreError> {
        let file_path = Path::new(&req.path);
        let (pos, name) =
            Self::target(file_path, req.symbol.clone(), req.line, req.character).await?;

        if let Some((line_0, col_0)) = pos
            && let Ok(Some((session, _))) = self.pool.get_or_spawn(file_path).await
            && let Ok((signature, documentation, span)) =
                session.hover(file_path, line_0, col_0).await
            && (signature.is_some() || documentation.is_some())
        {
            return Ok(LspHoverResponse {
                signature,
                documentation,
                span,
                engine: format!("lsp:{}", session.binary_name),
            });
        }

        Self::fallback(engine, file_path, name, HeuristicFallback::hover).await
    }

    /// Retrieve active compiler diagnostics for file or workspace.
    pub async fn diagnostics(
        &self,
        engine: &NativeEngine,
        req: &LspDiagnosticsRequest,
    ) -> Result<LspDiagnosticsResponse, CoreError> {
        let workspace_root = engine.get_workspace();

        // 1. If path is provided, attempt to auto-warm / spawn the language server for that
        //    file. Diagnostics arrive as notifications, so the debounce below only gives a
        //    warm server a moment to publish.
        let mut lsp_verdict_usable = true;
        if let Some(ref path_str) = req.path {
            let file_path = Path::new(path_str);
            if file_path.exists()
                && let Ok(Some((session, _profile))) = self.pool.get_or_spawn(file_path).await
            {
                let _ = session.ensure_document_open(file_path).await;
                // Bounded debounce to allow a warm server to publish diagnostics.
                tokio::time::sleep(tokio::time::Duration::from_millis(200)).await;

                // An empty cache is only a verdict if the server has finished indexing.
                // While it is cold, "no diagnostics yet" is not "no problems", and treating
                // it as one let lsp_diagnostics report a file as clean while `cargo check`
                // found real errors in it. Report no verdict so the compiler fallback below
                // can answer instead of inventing a clean bill of health.
                if !session.is_warmed()
                    && !session.has_cached_diagnostics(req.path.as_deref()).await
                {
                    lsp_verdict_usable = false;
                }
            }
        }

        let active_sessions = self.pool.active_sessions().await;
        // Whether any language server actually answered. An empty result from a live server is
        // a verdict ("this file is clean"), which is a completely different thing from "no
        // server was available" -- conflating the two let the `cargo check` fallback replace a
        // correct clean result with errors from unrelated files in the same workspace.
        let lsp_consulted = !active_sessions.is_empty();
        let mut all_diags = Vec::new();

        for session in active_sessions {
            let res = session
                .get_diagnostics(req.path.as_deref(), req.severity)
                .await;
            all_diags.extend(res.diagnostics);
        }

        // 2. Use the native compiler JSON fallback when no language server was available, OR
        //    when a server was consulted but had not finished indexing. In the second case an
        //    empty result carries no information, so answering with it would be a confident
        //    false negative; the compiler can answer the same question honestly.
        if !lsp_consulted || !lsp_verdict_usable {
            let path_filter = req.path.clone();
            let sev_filter = req.severity;
            let root = workspace_root.clone();
            let fallback_diags = tokio::task::spawn_blocking(move || {
                HeuristicFallback::compiler_diagnostics(&root, path_filter.as_deref(), sev_filter)
            })
            .await
            .unwrap_or_default();

            all_diags.extend(fallback_diags);
        }

        let total_count = all_diags.len();
        let mut severity_breakdown = std::collections::BTreeMap::new();
        for d in &all_diags {
            let s = match d.severity {
                transcend_protocol::DiagnosticSeverity::Error => "error",
                transcend_protocol::DiagnosticSeverity::Warning => "warning",
                transcend_protocol::DiagnosticSeverity::Information => "information",
                transcend_protocol::DiagnosticSeverity::Hint => "hint",
            };
            *severity_breakdown.entry(s.to_string()).or_insert(0) += 1;
        }

        Ok(LspDiagnosticsResponse {
            total_count,
            diagnostics: all_diags,
            severity_breakdown,
        })
    }

    /// Check current installation status and recipes for language servers.
    pub async fn status(&self, req: &LspStatusRequest) -> Result<LspStatusResponse, CoreError> {
        installer::LspInstaller::check_status(req).await
    }

    /// Automatically install a language server using host package managers.
    pub async fn install(&self, req: &LspInstallRequest) -> Result<LspInstallResponse, CoreError> {
        installer::LspInstaller::install(req).await
    }
}
