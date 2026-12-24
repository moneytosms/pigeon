//! The menu bar icon: who needs you, with Allow and Deny, while the window is
//! closed. macOS only.
use serde_json::{Value, json};
use std::{thread, time::Duration};
use tauri::menu::{IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Manager, Wry, tray::TrayIconBuilder};

const EVERY: Duration = Duration::from_secs(3);
/// What fits in a menu. A longer request is answered in the window, where all
/// of it can be read.
const MAX_LINES: usize = 12;
const MAX_WIDTH: usize = 100;
const MAX_AGENTS: usize = 12;

/// One line of the menu: `id` empty for plain text.
#[derive(Clone, Debug, PartialEq)]
struct Line {
    id: String,
    text: String,
}

#[derive(Clone, Debug, PartialEq)]
struct Entry {
    title: String,
    lines: Vec<Line>,
}

fn line(id: impl Into<String>, text: impl Into<String>) -> Line {
    Line {
        id: id.into(),
        text: text.into(),
    }
}

/// Agents that need the owner, each with what it waits for and what to do.
fn entries(view: &Value) -> Vec<Entry> {
    let mut out = Vec::new();
    for a in view["agents"].as_array().into_iter().flatten() {
        if a["needs_you"] != true {
            continue;
        }
        let key = a["key"].as_str().unwrap_or("");
        let name = a["name"].as_str().unwrap_or("An agent");
        let asks = a["asks"].as_array().map(Vec::as_slice).unwrap_or(&[]);
        let mut tail = vec![];
        if a["terminal"] == true {
            tail.push(line(format!("focus {key}"), "Show Terminal"));
        }
        tail.push(line("open", "Open in Pigeon"));
        if asks.is_empty() {
            let why = a["why"].as_str().unwrap_or("It needs you");
            let mut lines = vec![line("", why.chars().take(MAX_WIDTH).collect::<String>())];
            lines.extend(tail.clone());
            out.push(Entry {
                title: name.into(),
                lines,
            });
        }
        for ask in asks {
            let text = ask["text"].as_str().unwrap_or("");
            let id = ask["id"].as_u64().unwrap_or(0);
            let fits = ask["cut"] == false
                && text.lines().count() <= MAX_LINES
                && text.lines().all(|l| l.chars().count() <= MAX_WIDTH);
            let mut lines: Vec<Line> = if fits {
                text.lines().map(|l| line("", l)).collect()
            } else {
                vec![line("", "Too long to show here")]
            };
            if fits {
                lines.push(line(format!("allow {id} {key}"), "Allow"));
            }
            lines.push(line(format!("deny {id} {key}"), "Deny"));
            lines.extend(tail.clone());
            out.push(Entry {
                title: format!("{name}: {}", ask["tool"].as_str().unwrap_or("permission")),
                lines,
            });
        }
    }
    out.truncate(MAX_AGENTS);
    out
}

/// The owner request behind a menu item, if it is one.
fn request(id: &str) -> Option<Value> {
    let (verb, rest) = id.split_once(' ')?;
    match verb {
        "focus" => Some(json!({"op":"watch_focus","key":rest})),
        "allow" | "deny" => {
            let (n, key) = rest.split_once(' ')?;
            Some(json!({"op":"watch_control","key":key,"action":verb,"id":n.parse::<u64>().ok()?}))
        }
        _ => None,
    }
}

fn menu(app: &AppHandle, found: Option<&[Entry]>) -> tauri::Result<Menu<Wry>> {
    // `&` marks a shortcut letter in menu text unless doubled.
    let item = |l: &Line| {
        MenuItem::with_id(
            app,
            l.id.as_str(),
            l.text.replace('&', "&&"),
            !l.id.is_empty(),
            None::<&str>,
        )
    };
    let menu = Menu::new(app)?;
    match found {
        None => menu.append(&item(&line("", "Pigeon isn’t running"))?)?,
        Some([]) => menu.append(&item(&line("", "No agent needs you"))?)?,
        Some(all) => {
            for e in all {
                let items = e
                    .lines
                    .iter()
                    .map(item)
                    .collect::<tauri::Result<Vec<_>>>()?;
                let refs: Vec<&dyn IsMenuItem<Wry>> = items.iter().map(|i| i as _).collect();
                let title = e.title.replace('&', "&&");
                menu.append(&Submenu::with_items(app, title, true, &refs)?)?;
            }
        }
    }
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    menu.append(&item(&line("open", "Open Pigeon"))?)?;
    menu.append(&item(&line("quit", "Quit Pigeon"))?)?;
    Ok(menu)
}

pub fn show(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("workspace") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

pub fn start(app: &AppHandle) -> tauri::Result<()> {
    let tray = TrayIconBuilder::with_id("pigeon")
        .icon_templated(tauri::include_image!("icons/menubar.png"))
        .tooltip("Pigeon")
        .menu(&menu(app, Some(&[]))?)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => show(app),
            "quit" => app.exit(0),
            id => {
                if let Some(req) = request(id) {
                    thread::spawn(move || super::workspace::owner(&req));
                }
            }
        })
        .build(app)?;
    let app = app.clone();
    thread::spawn(move || {
        let mut shown = Some(vec![]);
        loop {
            let found = super::workspace::owner(&json!({"op":"watch"}))
                .ok()
                .map(|v| entries(&v));
            // Replacing the menu closes it, so only when something changed.
            if found != shown
                && let Ok(next) = menu(&app, found.as_deref())
            {
                let n = found.as_ref().map_or(0, Vec::len);
                let _ = tray.set_menu(Some(next));
                let _ = tray.set_title((n > 0).then(|| n.to_string()));
                shown = found;
            }
            thread::sleep(EVERY);
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(ask: Value) -> Value {
        json!({"agents":[
            {"key":"claude:s","name":"Aster","needs_you":true,"terminal":true,"asks":[ask]},
            {"key":"claude:t","name":"Birch","needs_you":true,"why":"Turn failed","asks":[]},
            {"key":"claude:u","name":"Cedar","needs_you":false,"asks":[]},
        ]})
    }

    #[test]
    fn a_request_is_allowed_here_only_when_all_of_it_shows() {
        let text = "make a && make b\ncwd: /w";
        let all = entries(&view(json!({"id":7,"tool":"Bash","text":text,"cut":false})));
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].title, "Aster: Bash");
        let shown: Vec<&str> = all[0].lines.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(
            shown,
            [
                "make a && make b",
                "cwd: /w",
                "Allow",
                "Deny",
                "Show Terminal",
                "Open in Pigeon"
            ]
        );
        assert_eq!(all[1].lines[0].text, "Turn failed");
        assert_eq!(all[1].lines.len(), 2);

        for ask in [
            json!({"id":7,"tool":"Bash","text":"ls","cut":true}),
            json!({"id":7,"tool":"Bash","text":"x".repeat(MAX_WIDTH + 1),"cut":false}),
            json!({"id":7,"tool":"Bash","text":"x\n".repeat(MAX_LINES + 1),"cut":false}),
        ] {
            let all = entries(&view(ask));
            assert!(all[0].lines.iter().all(|l| l.text != "Allow"));
            assert!(all[0].lines.iter().any(|l| l.text == "Deny"));
        }
    }

    #[test]
    fn menu_items_become_typed_owner_requests() {
        assert_eq!(
            request("allow 7 claude:s").unwrap(),
            json!({"op":"watch_control","key":"claude:s","action":"allow","id":7})
        );
        assert_eq!(
            request("focus claude:s").unwrap(),
            json!({"op":"watch_focus","key":"claude:s"})
        );
        for id in ["", "open", "allow claude:s", "stop 7 claude:s"] {
            assert!(request(id).is_none(), "{id}");
        }
    }
}
