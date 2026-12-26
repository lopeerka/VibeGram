//! VibeGram desktop shell (Tauri 2).
//! UI-слой полностью отделён: вся разметка/логика интерфейса — `client/web-ui`
//! (HTML/CSS/JS). Здесь только окно, адрес сервера и чтение/запись
//! refresh-токена в файл `refresh_token.txt` в каталоге данных приложения
//! (на Unix — с правами 0600). Это обычный файл, не системный keyring.
//! В веб-версии тот же UI работает через localStorage.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;
use tauri::Manager;

fn token_path(app: &tauri::AppHandle) -> Option<PathBuf> {
    let dir = app.path().app_data_dir().ok()?;
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir.join("refresh_token.txt"))
}

#[tauri::command]
fn get_server_url() -> String {
    std::env::var("VIBEGRAM_SERVER_URL").unwrap_or_else(|_| "http://127.0.0.1:8080".to_string())
}

/// Сохранить refresh-токен (вне JS-окружения страницы виден только этот API).
#[tauri::command]
fn save_refresh_token(app: tauri::AppHandle, token: String) -> Result<(), String> {
    let p = token_path(&app).ok_or("app_data недоступна")?;
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        // Создаём файл сразу с 0600, чтобы не было окна с umask-правами.
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&p)
            .map_err(|e| e.to_string())?;
        file.write_all(token.as_bytes())
            .map_err(|e| e.to_string())?;
        let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    {
        std::fs::write(&p, &token).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
fn load_refresh_token(app: tauri::AppHandle) -> Option<String> {
    let p = token_path(&app)?;
    std::fs::read_to_string(p)
        .ok()
        .filter(|s| !s.trim().is_empty())
}

#[tauri::command]
fn clear_refresh_token(app: tauri::AppHandle) -> Result<(), String> {
    let p = token_path(&app).ok_or("app_data недоступна")?;
    let _ = std::fs::remove_file(p);
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            get_server_url,
            save_refresh_token,
            load_refresh_token,
            clear_refresh_token
        ])
        .run(tauri::generate_context!())?;
    Ok(())
}
