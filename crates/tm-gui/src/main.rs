//! Terramesh desktop app (Tauri 2). The UI lives in `ui/`; this side runs the
//! `terramesh` command line as a child process with `--progress`, relays its
//! events, serves the generated files to the 3D preview and stores settings.
//! No generation logic lives here (docs/architecture.md, ADR 0010).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

use serde::Deserialize;
use tauri::{Emitter, Manager, State};

/// The running generation, if any, and the folder the preview may read.
#[derive(Default)]
struct AppState {
    child: Mutex<Option<Child>>,
    preview_dir: Arc<Mutex<Option<PathBuf>>>,
}

#[derive(Debug, Deserialize)]
struct GenerateRequest {
    /// min_lon, min_lat, max_lon, max_lat
    bbox: [f64; 4],
    out: String,
    profile: String,
    quality: String,
    /// Style TOML; empty for the built-in defaults.
    style: String,
}

/// The command line: next to this executable, else `TERRAMESH_BIN`, else PATH.
fn cli_path() -> PathBuf {
    let name = if cfg!(windows) {
        "terramesh.exe"
    } else {
        "terramesh"
    };
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let p = dir.join(name);
        if p.is_file() {
            return p;
        }
    }
    std::env::var_os("TERRAMESH_BIN")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(name))
}

fn no_window(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let _ = cmd;
}

/// Settings folder: `TERRAMESH_CONFIG_DIR`, else the OS config dir.
fn config_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("TERRAMESH_CONFIG_DIR") {
        return PathBuf::from(d);
    }
    dirs::config_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("terramesh")
}

#[tauri::command]
fn default_style() -> &'static str {
    include_str!("../../../assets/styles/default.toml")
}

#[tauri::command]
fn default_out_dir() -> String {
    dirs::document_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(std::env::temp_dir)
        .join("Terramesh")
        .to_string_lossy()
        .into_owned()
}

#[tauri::command]
fn load_settings() -> serde_json::Value {
    std::fs::read(config_dir().join("gui.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or(serde_json::json!({}))
}

#[tauri::command]
fn save_settings(settings: serde_json::Value) -> Result<(), String> {
    let dir = config_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let bytes = serde_json::to_vec_pretty(&settings).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("gui.json"), bytes).map_err(|e| e.to_string())
}

#[tauri::command]
fn generate(req: GenerateRequest, app: tauri::AppHandle, state: State<AppState>) -> Result<(), String> {
    let mut slot = state.child.lock().map_err(|e| e.to_string())?;
    if slot.is_some() {
        return Err("a level is already being generated".into());
    }
    let out = PathBuf::from(&req.out);
    std::fs::create_dir_all(&out).map_err(|e| format!("cannot create {}: {e}", out.display()))?;
    let [a, b, c, d] = req.bbox;
    let mut cmd = Command::new(cli_path());
    cmd.args([
        "generate",
        "--progress",
        "--bbox",
        &format!("{a:.6},{b:.6},{c:.6},{d:.6}"),
    ])
    .arg("--out")
    .arg(&out)
    .args(["--profile", &req.profile, "--quality", &req.quality]);
    if !req.style.trim().is_empty() {
        let p = out.join("style.toml");
        std::fs::write(&p, &req.style).map_err(|e| e.to_string())?;
        cmd.arg("--style").arg(p);
    }
    cmd.stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(Stdio::null());
    no_window(&mut cmd);
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("cannot start {}: {e}", cli_path().display()))?;
    let stdout = child.stdout.take().expect("piped");
    let stderr = child.stderr.take().expect("piped");
    *slot = Some(child);
    drop(slot);

    let app2 = app.clone();
    std::thread::spawn(move || {
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            let _ = app2.emit("log", strip_ansi(&line));
        }
    });
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            match serde_json::from_str::<serde_json::Value>(&line) {
                Ok(v) if v.get("event").is_some() => {
                    let _ = app.emit("progress", v);
                }
                _ => {
                    let _ = app.emit("log", line);
                }
            }
        }
        // Output closed: the process has ended (or was cancelled).
        let state = app.state::<AppState>();
        let status = state
            .child
            .lock()
            .ok()
            .and_then(|mut c| c.take())
            .and_then(|mut c| c.wait().ok());
        let ok = status.is_some_and(|s| s.success());
        if ok && let Ok(mut p) = state.preview_dir.lock() {
            *p = Some(out.clone());
        }
        let _ = app.emit("finished", serde_json::json!({"ok": ok, "out": out}));
    });
    Ok(())
}

fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\u{1b}' {
            for d in it.by_ref() {
                if d.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[tauri::command]
fn cancel(state: State<AppState>) {
    if let Ok(mut c) = state.child.lock()
        && let Some(child) = c.as_mut()
    {
        let _ = child.kill();
    }
}

/// Files of a finished level for the preview: `level.glb` or the tiles.
#[tauri::command]
fn level_files(out: String, state: State<AppState>) -> Result<serde_json::Value, String> {
    let dir = PathBuf::from(&out);
    if let Ok(mut p) = state.preview_dir.lock() {
        *p = Some(dir.clone());
    }
    let manifest: serde_json::Value = std::fs::read(dir.join("manifest.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .ok_or_else(|| format!("no manifest.json in {out}"))?;
    Ok(manifest)
}

#[tauri::command]
fn open_folder(path: String) -> Result<(), String> {
    let opener = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    Command::new(opener)
        .arg(&path)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Serve `level://localhost/<relative path>` from the current preview folder only.
fn serve(dir: &Path, rel: &str) -> tauri::http::Response<Vec<u8>> {
    let rel = percent_decode(rel.trim_start_matches('/'));
    let bad = rel.split(['/', '\\']).any(|p| p == ".." || p.contains(':'));
    let file = (!bad).then(|| std::fs::read(dir.join(&rel)).ok()).flatten();
    match file {
        Some(b) => tauri::http::Response::builder()
            .header("Access-Control-Allow-Origin", "*")
            .header("Content-Type", "application/octet-stream")
            .body(b)
            .expect("response"),
        None => tauri::http::Response::builder()
            .status(404)
            .body(Vec::new())
            .expect("response"),
    }
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let Ok(v) = u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or(""), 16)
        {
            out.push(v);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn main() {
    let state = AppState::default();
    let preview = state.preview_dir.clone();
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(state)
        .register_asynchronous_uri_scheme_protocol("level", move |_ctx, req, responder| {
            let dir = preview.lock().ok().and_then(|d| d.clone());
            let rel = req.uri().path().to_string();
            std::thread::spawn(move || {
                let resp = match dir {
                    Some(d) => serve(&d, &rel),
                    None => tauri::http::Response::builder()
                        .status(404)
                        .body(Vec::new())
                        .expect("response"),
                };
                responder.respond(resp);
            });
        })
        .invoke_handler(tauri::generate_handler![
            default_style,
            default_out_dir,
            load_settings,
            save_settings,
            generate,
            cancel,
            level_files,
            open_folder
        ])
        .run(tauri::generate_context!())
        .expect("error while running Terramesh");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serve_rejects_paths_outside_the_folder() {
        let dir = std::env::temp_dir();
        assert_eq!(serve(&dir, "/../secret.txt").status(), 404);
        assert_eq!(serve(&dir, "/%2e%2e/secret.txt").status(), 404);
        assert_eq!(serve(&dir, "/C:/Windows/win.ini").status(), 404);
    }

    #[test]
    fn ansi_codes_are_removed() {
        assert_eq!(strip_ansi("\u{1b}[2mterramesh\u{1b}[0m: ok"), "terramesh: ok");
    }
}
