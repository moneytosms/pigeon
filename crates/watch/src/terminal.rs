//! Where an agent runs, so the owner can jump to it: pane ids the hook finds
//! in its own environment, never window titles or screen content.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// Programs a jump may run, per kind of pane.
const PROGRAMS: [(&str, &[&str]); 3] = [
    ("orca", &["orca", "orca-ide", "orca-dev"]),
    ("herdr", &["herdr"]),
    ("tmux", &["tmux"]),
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pane {
    pub kind: String,
    pub id: String,
    /// The program that owns the pane, as the hook's own PATH finds it.
    pub bin: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub socket: Option<String>,
}

/// Panes from the outside in, and the macOS app around them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Terminal {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub panes: Vec<Pane>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
}

fn path_ok(p: &str) -> bool {
    p.len() <= 1024 && Path::new(p).is_absolute() && !p.chars().any(char::is_control)
}

/// Ids are passed as arguments, so none may look like an option.
fn pane_id(s: &str) -> bool {
    s.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '%')
        && super::valid_id(s.trim_start_matches('%'), 128)
}

fn app_id(s: &str) -> bool {
    s.starts_with(|c: char| c.is_ascii_alphanumeric()) && super::valid_id(s, 128)
}

impl Pane {
    fn valid(&self) -> bool {
        let name = Path::new(&self.bin).file_name().and_then(|n| n.to_str());
        PROGRAMS
            .iter()
            .any(|(k, names)| *k == self.kind && name.is_some_and(|n| names.contains(&n)))
            && pane_id(&self.id)
            && path_ok(&self.bin)
            && self.socket.as_deref().is_none_or(path_ok)
    }
}

impl Terminal {
    /// Read the panes from a hook's environment.
    pub fn from_env(var: impl Fn(&str) -> Option<String>) -> Option<Self> {
        let find = |name: &str| {
            std::env::split_paths(&var("PATH")?)
                .map(|d: PathBuf| d.join(name))
                .find(|p| p.is_file())
                .and_then(|p| p.to_str().map(str::to_owned))
        };
        let pane = |kind: &str, id: Option<String>, bin: Option<String>, socket| {
            let p = Pane {
                kind: kind.into(),
                id: id?,
                bin: bin?,
                socket,
            };
            p.valid().then_some(p)
        };
        let panes: Vec<Pane> = [
            pane(
                "orca",
                var("ORCA_TERMINAL_HANDLE"),
                var("ORCA_CLI_COMMAND")
                    .filter(|p| path_ok(p))
                    .or_else(|| find("orca-ide"))
                    .or_else(|| find("orca")),
                None,
            ),
            pane(
                "herdr",
                var("HERDR_PANE_ID"),
                find("herdr"),
                var("HERDR_SOCKET_PATH"),
            ),
            pane(
                "tmux",
                var("TMUX_PANE"),
                find("tmux"),
                // TMUX is "socket,pid,session".
                var("TMUX").and_then(|t| t.split(',').next().map(str::to_owned)),
            ),
        ]
        .into_iter()
        .flatten()
        .collect();
        let app = var("__CFBundleIdentifier").filter(|a| app_id(a));
        (!panes.is_empty() || app.is_some()).then_some(Terminal { panes, app })
    }

    pub(crate) fn from_value(v: &Value) -> Result<Self, String> {
        serde_json::from_value::<Terminal>(v.clone())
            .ok()
            .filter(|t| {
                t.panes.len() <= PROGRAMS.len()
                    && t.panes.iter().all(Pane::valid)
                    && t.app.as_deref().is_none_or(app_id)
            })
            .ok_or_else(|| "invalid".into())
    }

    pub(crate) fn to_value(&self) -> Value {
        json!(self)
    }
}
