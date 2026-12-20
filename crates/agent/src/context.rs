//! What one agent may reach: the workspaces, servers and export folders, and whether it may commit at all.
//!
//! The command line's `call` is unrestricted by default (a request may name any workspace, server or new file, as
//! every other sam-scheduler command may). The MCP server is restricted to what was registered (`--workspace`,
//! `--server`, `--out-dir`, `--read-only`), so tool arguments name projects by ID and cannot point SAM elsewhere.
use crate::error::{AgentError, Code};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The registered reach of a restricted context.
#[derive(Clone, Debug, Default)]
pub struct Scope {
    pub workspaces: Vec<PathBuf>,
    pub servers: Vec<String>,
    pub out_dirs: Vec<PathBuf>,
    /// No Commit of any kind (Previews and reads still work).
    pub read_only: bool,
    /// Folders a restricted agent may read files from (import files, an SQLite database, an alias book), besides
    /// its export folders.
    pub in_dirs: Vec<PathBuf>,
    /// Database hosts a restricted agent may read (SQL Server HOST or HOST:PORT; an entry without a port allows any).
    pub hosts: Vec<String>,
    /// Where scratch folders go (export Previews build their files there). Left out: the first export folder, else
    /// the folder beside the file or workspace concerned; never the system temp folder.
    pub scratch: Option<PathBuf>,
}

/// Where one request goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TargetSpec {
    Workspace(PathBuf),
    Server(String),
}

/// How many Previews a long-running context (the MCP server) keeps so a Commit may leave the request out.
const REMEMBERED_PREVIEWS: usize = 64;

/// A transport can keep previews across requests without keeping a bearer token.
#[derive(Clone, Default)]
pub struct PreviewCache(std::sync::Arc<Mutex<Vec<(String, String, Value)>>>);

type ClientFactory = Box<dyn Fn() -> Result<sam_lan_client::Client, String> + Send + Sync>;

pub struct Context {
    bound: Option<ClientFactory>,
    scope: Scope,
    restricted: bool,
    /// (fingerprint, operation, the Preview's request): newest last.
    previews: PreviewCache,
}

impl Context {
    /// The command line's default: a request may name any workspace, server or new output file.
    pub fn unrestricted(read_only: bool) -> Self {
        Self { scope: Scope { read_only, ..Scope::default() }, restricted: false, bound: None, previews: PreviewCache::default() }
    }

    /// `unrestricted`, keeping the scope's read-only flag and scratch folder (the command line's options that do not
    /// narrow what a request may name).
    pub fn unrestricted_with(scope: Scope) -> Self {
        let scope = Scope { read_only: scope.read_only, scratch: scope.scratch, ..Scope::default() };
        Self { scope, restricted: false, bound: None, previews: PreviewCache::default() }
    }

    /// Only what is registered: workspaces, servers and export folders are fixed here, never by a request.
    pub fn restricted(mut scope: Scope) -> Self {
        scope.workspaces = scope.workspaces.iter().map(|path| canonical(path)).collect();
        scope.out_dirs = scope.out_dirs.iter().map(|path| canonical(path)).collect();
        scope.in_dirs = scope.in_dirs.iter().map(|path| canonical(path)).collect();
        scope.hosts = scope.hosts.iter().map(|host| host.trim().to_ascii_lowercase()).collect();
        scope.servers = scope.servers.iter().map(|origin| normal_origin(origin)).collect();
        Self { scope, restricted: true, bound: None, previews: PreviewCache::default() }
    }

    /// HTTP calls only ever open the server that received them. No local sign-in fallback.
    pub fn remote(origin: String, read_only: bool, previews: PreviewCache,
        open: impl Fn() -> Result<sam_lan_client::Client, String> + Send + Sync + 'static,
) -> Self {
        Self { bound: Some(Box::new(open)), previews,
..Self::restricted(Scope { servers: vec![origin], read_only, ..Scope::default() }) }
    }

    pub(crate) fn client(&self, origin: &str) -> Result<sam_lan_client::Client, String> {
        match &self.bound {
            Some(open) if self.scope.servers.iter().any(|s| s == origin) => open(),
            Some(_) => Err("This connection is for another server.".into()),
            None => sam_lan_client::Client::from_saved_session(origin),
        }
    }

    pub fn scope(&self) -> &Scope {
        &self.scope
    }
    pub fn is_restricted(&self) -> bool {
        self.restricted
    }
    pub fn read_only(&self) -> bool {
        self.scope.read_only
    }

    /// The target a request names, checked against the registered reach. With neither named, a restricted context
    /// with exactly one registered target uses it.
    pub fn resolve_target(&self, workspace: Option<&str>, server: Option<&str>) -> Result<TargetSpec, AgentError> {
        match (workspace, server) {
            (Some(_), Some(_)) => Err(AgentError::invalid("Name either a workspace or a server, not both.")),
            (Some(path), None) => {
                if self.bound.is_some() {
                    return Err(AgentError::new(Code::NotAllowed, "This agent can only use the shared server."));
                }
                let path = canonical(Path::new(path));
                if self.restricted && !self.scope.workspaces.iter().any(|allowed| same_path(allowed, &path)) {
                    return Err(AgentError::new(Code::NotAllowed, format!(
                        "The workspace {} is not one this agent was given. Registered: {}.",
                        path.display(), list(self.scope.workspaces.iter().map(|p| p.display().to_string())),
)));
                }
                Ok(TargetSpec::Workspace(path))
            }
            (None, Some(origin)) => {
                let origin = normal_origin(origin);
                if self.restricted && !self.scope.servers.contains(&origin) {
                    return Err(AgentError::new(Code::NotAllowed, format!(
                        "The server {origin} is not one this agent was given. Registered: {}.",
                        list(self.scope.servers.iter().cloned()),
)));
                }
                Ok(TargetSpec::Server(origin))
            }
            (None, None) => match (self.restricted, self.scope.workspaces.as_slice(), self.scope.servers.as_slice()) {
                (true, [only], []) => Ok(TargetSpec::Workspace(only.clone())),
                (true, [], [only]) => Ok(TargetSpec::Server(only.clone())),
                _ => Err(AgentError::invalid("Name the workspace (a .sam/.db file path) or the server (its https origin).")),
            },
        }
    }

    /// The new file an export writes: inside a registered export folder when restricted (a relative name goes into
    /// the first one), never an existing file (outputs are create-only).
    pub fn output_path(&self, file: &str) -> Result<PathBuf, AgentError> {
        self.output_path_of(file, None)
    }

    /// [`Self::output_path`] for a tool that makes only certain file types: a restricted agent's file name must be a
    /// plain file name ending in one of `extensions` (written without the dot, for example `"xer"`).
    pub fn output_path_ext(&self, file: &str, extensions: &[&str]) -> Result<PathBuf, AgentError> {
        self.output_path_of(file, Some(extensions))
    }

    fn output_path_of(&self, file: &str, extensions: Option<&[&str]>) -> Result<PathBuf, AgentError> {
        let given = Path::new(file);
        let path = if self.restricted {
            let Some(first) = self.scope.out_dirs.first() else {
                return Err(AgentError::new(Code::NotAllowed, "No export folder was registered for this agent (--out-dir), so it cannot write files."));
            };
            let joined = if given.is_absolute() { given.to_path_buf() } else { first.join(given) };
            let parent = joined.parent().map(canonical).ok_or_else(|| AgentError::invalid("Name a file, not a folder."))?;
            let name = joined.file_name().ok_or_else(|| AgentError::invalid("Name a file, not a folder."))?;
            if !self.scope.out_dirs.iter().any(|dir| parent.starts_with(dir)) {
                return Err(AgentError::new(Code::NotAllowed, format!(
                    "{} is outside the export folders this agent was given: {}.",
                    joined.display(), list(self.scope.out_dirs.iter().map(|p| p.display().to_string())),
)));
            }
            check_file_name(name, extensions)?;
            parent.join(name)
        } else {
            // The same name check the command line makes (device names, a colon after the drive, hidden direction characters).
            sam_domain::safe_files::check_output_path(given).map_err(AgentError::invalid)?;
            given.to_path_buf()
        };
        if path.exists() {
            return Err(AgentError::new(Code::FileExists, format!("{} already exists. Outputs are create-only; choose a new name.", path.display())));
        }
        if path.parent().is_some_and(|parent| !parent.as_os_str().is_empty() && !parent.is_dir()) {
            return Err(AgentError::invalid(format!("The folder of {} does not exist.", path.display())));
        }
        Ok(path)
    }

    /// A file the agent reads (an import file, an SQLite database, an alias book). It must exist. A restricted
    /// agent reads only inside its read folders or its export folders; a bare name goes into the first read folder.
    pub fn input_path(&self, file: &str) -> Result<PathBuf, AgentError> {
        let given = Path::new(file);
        let path = if self.restricted {
            let folders: Vec<&PathBuf> = self.scope.in_dirs.iter().chain(&self.scope.out_dirs).collect();
            let Some(first) = folders.first() else {
                return Err(AgentError::new(Code::NotAllowed, "No read folder was registered for this agent (--in-dir), so it cannot read files."));
            };
            let joined = if given.is_absolute() { given.to_path_buf() } else { first.join(given) };
            let real = canonical(&joined);
            if !folders.iter().any(|dir| real.starts_with(dir)) {
                return Err(AgentError::new(Code::NotAllowed, format!(
                    "{} is outside the folders this agent may read: {}.",
                    joined.display(), list(folders.iter().map(|p| p.display().to_string())),
)));
            }
            real
        } else {
            given.to_path_buf()
        };
        if !path.is_file() {
            return Err(AgentError::new(Code::NotFound, format!("No file {}.", path.display())));
        }
        Ok(path)
    }

    /// A database host the agent reads (HOST or HOST:PORT). A restricted agent reads only its registered hosts.
    pub fn check_host(&self, host: &str) -> Result<(), AgentError> {
        if !self.restricted {
            return Ok(());
        }
        let host = host.trim().to_ascii_lowercase();
        let name = host.split([':', ',']).next().unwrap_or_default();
        let allowed = self.scope.hosts.iter().any(|entry| *entry == host || (!entry.contains([':', ',']) && entry == name));
        if allowed {
            Ok(())
        } else {
            Err(AgentError::new(Code::NotAllowed, format!(
                "The host {host} is not one this agent was given (--host). Registered: {}.", list(self.scope.hosts.iter().cloned()),
)))
        }
    }

    /// A scratch folder that removes itself when dropped, on the same drive as the work: the registered scratch
    /// folder, else the first export folder, else the folder of `near` (the output file or the workspace concerned).
    /// Never the system temp folder.
    pub fn scratch(&self, near: &Path) -> Result<Scratch, AgentError> {
        if self.bound.is_some() {
            return Err(AgentError::new(Code::NotAllowed, "A remote agent cannot create files on the server."));
        }
        let base = match (&self.scope.scratch, self.scope.out_dirs.first()) {
            (Some(dir), _) => dir.clone(),
            (None, Some(dir)) => dir.clone(),
            (None, None) if near.is_dir() => near.to_path_buf(),
            (None, None) => match near.parent() {
                Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
                _ => std::env::current_dir().map_err(|e| AgentError::new(Code::IoError, format!("No folder for scratch files: {e}")))?,
            },
        };
        Scratch::new(&base.join(".sam-agent-scratch"))
    }

    pub(crate) fn remember_preview(&self, fingerprint: &str, op: &str, request: &Value) {
        let Ok(mut previews) = self.previews.0.lock() else { return };
        previews.retain(|(known, _, _)| known != fingerprint);
        previews.push((fingerprint.to_owned(), op.to_owned(), request.clone()));
        if previews.len() > REMEMBERED_PREVIEWS {
            let excess = previews.len() - REMEMBERED_PREVIEWS;
            previews.drain(..excess);
        }
    }

    /// The operation and request of a Preview this context made, by its fingerprint.
    pub(crate) fn recall_preview(&self, fingerprint: &str) -> Option<(String, Value)> {
        let previews = self.previews.0.lock().ok()?;
        previews.iter().rev().find(|(known, _, _)| known == fingerprint).map(|(_, op, request)| (op.clone(), request.clone()))
    }

    pub(crate) fn forget_preview(&self, fingerprint: &str) {
        if let Ok(mut previews) = self.previews.0.lock() {
            previews.retain(|(known, _, _)| known != fingerprint);
        }
    }
}

/// The real path when the file or folder exists (so two spellings of one workspace match), else the path as given.
pub(crate) fn canonical(path: &Path) -> PathBuf {
    let real = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    // Windows names a canonical drive path \\?\D:\...; results show it as D:\... (a UNC path keeps its form).
    let plain = real.to_str().and_then(|text| text.strip_prefix(r"\\?\"))
.filter(|rest| rest.as_bytes().get(1) == Some(&b':'))
.map(PathBuf::from);
    plain.unwrap_or(real)
}

fn same_path(a: &Path, b: &Path) -> bool {
    if cfg!(windows) {
        a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy())
    } else {
        a == b
    }
}

pub(crate) fn normal_origin(origin: &str) -> String {
    origin.trim().trim_end_matches('/').to_ascii_lowercase()
}

fn list(items: impl Iterator<Item = String>) -> String {
    let items: Vec<_> = items.collect();
    if items.is_empty() { "none".into() } else { items.join(", ") }
}

/// A scratch folder that removes itself (and its parent `.sam-agent-scratch` folder when that is left empty).
pub struct Scratch {
    path: PathBuf,
}

impl Scratch {
    fn new(root: &Path) -> Result<Self, AgentError> {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        loop {
            let path = root.join(format!("{}-{stamp}-{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
            std::fs::create_dir_all(root).map_err(|e| AgentError::new(Code::IoError, format!("{}: {e}", root.display())))?;
            match std::fs::create_dir(&path) {
                Ok(()) => return Ok(Self { path }),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(AgentError::new(Code::IoError, format!("{}: {e}", path.display()))),
            }
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
        if let Some(root) = self.path.parent() {
            // Removed only when empty: another scratch folder of a concurrent call keeps it.
            let _ = std::fs::remove_dir(root);
        }
    }
}

/// A file name an agent may create: plain letters, digits and ordinary punctuation, no characters Windows reserves, not
/// a device name, and (when the tool makes only some file types) ending in one of `extensions`.
fn check_file_name(name: &std::ffi::OsStr, extensions: Option<&[&str]>) -> Result<(), AgentError> {
    let Some(text) = name.to_str() else {
        return Err(AgentError::invalid("The file name must be plain text. Use letters, digits, spaces, dashes, underscores and dots."));
    };
    let bad_char = text.chars().find(|c| c.is_control() || "<>:\"/\\|?*".contains(*c));
    if let Some(c) = bad_char {
        return Err(AgentError::invalid(format!("The file name {text:?} has the character {c:?}, which a file name cannot hold. Use letters, digits, spaces, dashes, underscores and dots.")));
    }
    if text.chars().count() > 120 || text.ends_with('.') || text.ends_with(' ') || text.starts_with(' ') {
        return Err(AgentError::invalid(format!("The file name {text:?} is not a plain file name (at most 120 characters, no space at either end, no dot at the end). Choose a shorter, simpler name.")));
    }
    let stem = text.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((stem.starts_with("COM") || stem.starts_with("LPT")) && stem.len() == 4 && stem.as_bytes()[3].is_ascii_digit());
    if reserved {
        return Err(AgentError::invalid(format!("{text:?} is a name Windows reserves for a device. Choose another file name.")));
    }
    // The shared name check (hidden text-direction characters, device names written in other ways, trailing dots).
    sam_domain::safe_files::check_name(text).map_err(AgentError::invalid)?;
    if let Some(allowed) = extensions {
        let extension = Path::new(text).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        if !allowed.iter().any(|a| a.eq_ignore_ascii_case(&extension)) {
            let words = allowed.iter().map(|a| format!(".{a}")).collect::<Vec<_>>().join(", ");
            return Err(AgentError::invalid(format!("This tool writes only {words} files, so the file {text:?} cannot be created. Name the file with {words} at the end.")));
        }
    }
    Ok(())
}
