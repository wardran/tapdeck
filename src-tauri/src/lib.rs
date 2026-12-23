//! The part of Tapdeck that needs the computer itself. Everything musical happens
//! in the webview; this side stores projects, writes the files the user exports
//! and lights up the keyboard (see `keylights`). It also updates the app (see `updates`).
//!
//! Layout inside the app data folder:
//!   projects/<project id>/project.json
//!   projects/<project id>/audio/<file>

mod keylights;
mod updates;

use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

use percent_encoding::percent_decode_str;
use serde_json::Value;
use tauri::{
    ipc::{Channel, InvokeBody, Request, Response},
    AppHandle, Manager, RunEvent, State,
};
use tauri_plugin_dialog::DialogExt;

use keylights::{KeyLights, Route, Status};
use updates::{Update, Updates};

type Res<T> = Result<T, String>;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// Ids and file names become path segments, so only plain names get through.
fn safe(name: &str) -> Res<&str> {
    let ok = !name.is_empty()
        && name.len() <= 80
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'));
    if ok {
        Ok(name)
    } else {
        Err(format!("\"{name}\" is not a valid name"))
    }
}

fn projects_dir(app: &AppHandle) -> Res<PathBuf> {
    let dir = app.path().app_data_dir().map_err(err)?.join("projects");
    fs::create_dir_all(&dir).map_err(err)?;
    Ok(dir)
}

fn project_dir(app: &AppHandle, id: &str) -> Res<PathBuf> {
    Ok(projects_dir(app)?.join(safe(id)?))
}

/// Writes next to the target and renames, so a crash can't leave half a file.
fn write_atomic(path: PathBuf, bytes: &[u8]) -> Res<()> {
    let mut tmp = path.clone().into_os_string();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    fs::write(&tmp, bytes).map_err(err)?;
    fs::rename(&tmp, &path).map_err(err)
}

/// Raw bytes when the platform supports them, a JSON number array otherwise.
fn body_bytes(request: &Request<'_>) -> Res<Vec<u8>> {
    match request.body() {
        InvokeBody::Raw(b) => Ok(b.clone()),
        InvokeBody::Json(v) => serde_json::from_value(v.clone()).map_err(err),
    }
}

fn header(request: &Request<'_>, key: &str) -> Res<String> {
    let raw = request
        .headers()
        .get(key)
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| format!("missing {key}"))?;
    Ok(percent_decode_str(raw).decode_utf8_lossy().into_owned())
}

/// Every project in the folder. A damaged one comes back as the name of its
/// folder, so the window can say that it's there.
fn read_projects(dir: &Path) -> Res<Vec<Value>> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir).map_err(err)?.flatten() {
        if !entry.path().is_dir() {
            continue;
        }
        let read = match fs::read(entry.path().join("project.json")) {
            Ok(text) => serde_json::from_slice(&text).ok(),
            // Never saved, so there is nothing to show.
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            Err(_) => None,
        };
        out.push(read.unwrap_or_else(|| entry.file_name().to_string_lossy().into()));
    }
    Ok(out)
}

/// Deletes audio that neither the saved project nor `keep` mentions.
fn tidy(project: &Path, keep: &[String]) -> Res<()> {
    let saved = fs::read_to_string(project.join("project.json")).map_err(err)?;
    for entry in fs::read_dir(project.join("audio")).map_err(err)?.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !saved.contains(&*name) && !keep.iter().any(|k| *k == name) {
            fs::remove_file(entry.path()).map_err(err)?;
        }
    }
    Ok(())
}

#[tauri::command]
async fn projects_list(app: AppHandle) -> Res<Vec<Value>> {
    read_projects(&projects_dir(&app)?)
}

#[tauri::command]
async fn project_save(app: AppHandle, id: String, json: String) -> Res<()> {
    let dir = project_dir(&app, &id)?;
    fs::create_dir_all(&dir).map_err(err)?;
    write_atomic(dir.join("project.json"), json.as_bytes())
}

#[tauri::command]
async fn project_delete(app: AppHandle, id: String) -> Res<()> {
    let dir = project_dir(&app, &id)?;
    if dir.exists() {
        fs::remove_dir_all(dir).map_err(err)?;
    }
    Ok(())
}

#[tauri::command]
async fn audio_write(app: AppHandle, request: Request<'_>) -> Res<()> {
    let dir = project_dir(&app, &header(&request, "x-project")?)?.join("audio");
    let file = header(&request, "x-file")?;
    let path = dir.join(safe(&file)?);
    fs::create_dir_all(&dir).map_err(err)?;
    write_atomic(path, &body_bytes(&request)?)
}

#[tauri::command]
async fn audio_read(app: AppHandle, id: String, file: String) -> Res<Response> {
    let path = project_dir(&app, &id)?.join("audio").join(safe(&file)?);
    fs::read(path).map(Response::new).map_err(err)
}

#[tauri::command]
async fn audio_tidy(app: AppHandle, id: String, keep: Vec<String>) -> Res<()> {
    tidy(&project_dir(&app, &id)?, &keep)
}

/// Asks where to save, then writes. Returns false when the user cancels.
#[tauri::command]
async fn file_export(app: AppHandle, request: Request<'_>) -> Res<bool> {
    let name = header(&request, "x-name")?;
    let label = header(&request, "x-label")?;
    let ext = name.rsplit('.').next().unwrap_or("bin").to_string();
    let bytes = body_bytes(&request)?;
    let picked = app
        .dialog()
        .file()
        .set_file_name(&name)
        .add_filter(label, &[ext.as_str()])
        .blocking_save_file();
    match picked {
        Some(path) => {
            fs::write(path.into_path().map_err(err)?, bytes).map_err(err)?;
            Ok(true)
        }
        None => Ok(false),
    }
}

#[tauri::command]
async fn projects_path(app: AppHandle) -> Res<String> {
    Ok(projects_dir(&app)?.display().to_string())
}

#[tauri::command]
async fn keylights_start(app: AppHandle, lights: State<'_, KeyLights>, route: Route) -> Res<()> {
    let saved = app.path().app_data_dir().map_err(err)?.join("k617-lighting.bin");
    lights.start(keylights::finder(route, saved));
    Ok(())
}

#[tauri::command]
async fn keylights_stop(lights: State<'_, KeyLights>) -> Res<()> {
    lights.stop();
    Ok(())
}

#[tauri::command]
async fn keylights_frame(lights: State<'_, KeyLights>, request: Request<'_>) -> Res<()> {
    lights.frame(&body_bytes(&request)?)
}

#[tauri::command]
async fn keylights_status(lights: State<'_, KeyLights>) -> Res<Status> {
    Ok(lights.status())
}

/// This version, and whether it can update itself.
#[tauri::command]
fn update_about(app: AppHandle) -> (String, bool) {
    (app.package_info().version.to_string(), updates::supported())
}

/// Runs slow work off the main thread, so the window stays quick.
async fn away<T: Send + 'static>(f: impl FnOnce() -> Res<T> + Send + 'static) -> Res<T> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(err)?
}

#[tauri::command]
async fn update_check(app: AppHandle) -> Res<Option<Update>> {
    away(move || app.state::<Updates>().check(&app.package_info().version.to_string())).await
}

#[tauri::command]
async fn update_download(app: AppHandle, progress: Channel<f64>) -> Res<()> {
    away(move || {
        let folder = app.path().app_cache_dir().map_err(err)?.join("updates");
        app.state::<Updates>().download(&folder, |p| {
            let _ = progress.send(p);
        })
    })
    .await
}

/// Starts the installer and closes the app. The page saves everything first.
#[tauri::command]
async fn update_install(app: AppHandle) -> Res<()> {
    away(move || {
        app.state::<Updates>().install()?;
        app.exit(0);
        Ok(())
    })
    .await
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(KeyLights::default())
        .manage(Updates::default())
        .setup(|app| {
            // On a small or strongly scaled screen the usual size would hang over the edge.
            if let Some(window) = app.get_webview_window("main") {
                if let (Ok(Some(screen)), Ok(size)) = (window.current_monitor(), window.outer_size()) {
                    let room = screen.size();
                    let bar = (60.0 * screen.scale_factor()) as u32;
                    if size.width > room.width || size.height + bar > room.height {
                        let _ = window.maximize();
                    }
                }
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            projects_list,
            project_save,
            project_delete,
            audio_write,
            audio_read,
            audio_tidy,
            file_export,
            projects_path,
            keylights_start,
            keylights_stop,
            keylights_frame,
            keylights_status,
            update_about,
            update_check,
            update_download,
            update_install
        ])
        .build(tauri::generate_context!())
        .expect("Tapdeck could not start")
        .run(|app, event| {
            if let RunEvent::Exit = event {
                app.state::<KeyLights>().stop();
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tapdeck-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn damaged_projects_are_listed_by_folder() {
        let dir = folder("list");
        for (id, text) in [("p-good", r#"{"version":1}"#), ("p-cut", r#"{"version":"#), ("p-empty", ""), ("p-zeros", "\0\0\0")] {
            fs::create_dir(dir.join(id)).unwrap();
            fs::write(dir.join(id).join("project.json"), text).unwrap();
        }
        fs::create_dir_all(dir.join("p-unsaved/audio")).unwrap();
        fs::write(dir.join("stray.txt"), "").unwrap();
        let mut found = read_projects(&dir).unwrap();
        found.sort_by_key(|v| v.to_string());
        assert_eq!(found, [json!("p-cut"), json!("p-empty"), json!("p-zeros"), json!({ "version": 1 })]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn tidying_only_takes_audio_nothing_mentions() {
        let dir = folder("tidy");
        let audio = dir.join("audio");
        fs::create_dir(&audio).unwrap();
        for file in ["s-saved.mp3", "s-kept.wav", "s-gone.wav", "s-gone.wav.tmp"] {
            fs::write(audio.join(file), "x").unwrap();
        }
        // Without a project to compare with, everything stays.
        assert!(tidy(&dir, &[]).is_err());
        assert_eq!(fs::read_dir(&audio).unwrap().count(), 4);

        fs::write(dir.join("project.json"), r#"{"sources":[{"file":"s-saved.mp3"}]}"#).unwrap();
        tidy(&dir, &["s-kept.wav".into()]).unwrap();
        let mut left: Vec<_> = fs::read_dir(&audio).unwrap().flatten().map(|e| e.file_name().into_string().unwrap()).collect();
        left.sort();
        assert_eq!(left, ["s-kept.wav", "s-saved.mp3"]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn names_cannot_leave_the_folder() {
        for bad in ["", "..", ".hidden", "a/b", "a\\b", "../x", "c:x", "naïve"] {
            assert!(safe(bad).is_err(), "{bad} should be refused");
        }
        for good in ["p-1a2b", "song.mp3", "s_01.wav"] {
            assert!(safe(good).is_ok(), "{good} should be accepted");
        }
    }
}
