//! Безопасная работа с медиа: белые списки расширений/MIME, проверка сигнатур.
//! Файлы раздаются только как безопасные типы; SVG/HTML/JS не принимаются.

pub const MAX_UPLOAD: usize = 25 * 1024 * 1024;
pub const MAX_AVATAR: usize = 5 * 1024 * 1024;

/// Расширение -> MIME. Всё, чего нет в таблице, не принимается.
fn mime_for_ext(ext: &str) -> Option<&'static str> {
    Some(match ext {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "mp3" => "audio/mpeg",
        "ogg" | "oga" => "audio/ogg",
        "wav" => "audio/wav",
        "m4a" | "aac" => "audio/mp4",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "pdf" => "application/pdf",
        "txt" | "md" | "csv" | "log" => "text/plain; charset=utf-8",
        "doc" => "application/msword",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xls" => "application/vnd.ms-excel",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "ppt" => "application/vnd.ms-powerpoint",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "zip" => "application/zip",
        "rar" => "application/vnd.rar",
        "7z" => "application/x-7z-compressed",
        "gz" => "application/gzip",
        "tar" => "application/x-tar",
        "epub" => "application/epub+zip",
        _ => return None,
    })
}

pub fn is_image_ext(ext: &str) -> bool {
    matches!(ext, "jpg" | "jpeg" | "png" | "gif" | "webp")
}
pub fn is_audio_ext(ext: &str) -> bool {
    matches!(ext, "mp3" | "ogg" | "oga" | "wav" | "m4a" | "aac" | "webm")
}
pub fn is_video_ext(ext: &str) -> bool {
    matches!(ext, "mp4" | "webm" | "mov")
}

pub fn mime_for_name(name: &str) -> Option<&'static str> {
    let ext = ext_of_name(name)?;
    mime_for_ext(&ext)
}

pub fn ext_of_name(name: &str) -> Option<String> {
    // Для URL отбрасываем query/fragment, затем путь и расширение.
    let clean = name.split(['?', '#']).next().unwrap_or(name);
    let base = clean.rsplit(['/', '\\']).next().unwrap_or(clean);
    let (_, ext) = base.rsplit_once('.')?;
    let ext = ext.to_ascii_lowercase();
    if ext.is_empty() || ext.len() > 8 || !ext.chars().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    Some(ext)
}

/// Имя файла для показа: без пути, управляющих символов и ограниченной длины.
pub fn sanitize_original_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name).trim();
    let clean: String = base
        .chars()
        .filter(|c| !c.is_control() && *c != '\u{202e}' && *c != '\u{202d}')
        .take(180)
        .collect();
    let clean = clean.trim().to_string();
    if clean.is_empty() {
        "file".into()
    } else {
        clean
    }
}

/// Определяет реальный формат картинки по сигнатуре (для аватаров).
pub fn detect_image(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    if bytes.len() >= 3 && bytes[..3] == [0xFF, 0xD8, 0xFF] {
        return Some(("jpg", "image/jpeg"));
    }
    if bytes.len() >= 8 && bytes[..8] == [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A] {
        return Some(("png", "image/png"));
    }
    if bytes.len() >= 6 && (&bytes[..6] == b"GIF87a" || &bytes[..6] == b"GIF89a") {
        return Some(("gif", "image/gif"));
    }
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some(("webp", "image/webp"));
    }
    None
}

pub fn is_allowed_mime(mime: &str) -> bool {
    matches!(
        mime,
        "image/jpeg"
            | "image/png"
            | "image/gif"
            | "image/webp"
            | "audio/mpeg"
            | "audio/ogg"
            | "audio/wav"
            | "audio/mp4"
            | "video/mp4"
            | "video/webm"
            | "video/quicktime"
            | "application/pdf"
            | "text/plain; charset=utf-8"
            | "application/msword"
            | "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
            | "application/vnd.ms-excel"
            | "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
            | "application/vnd.ms-powerpoint"
            | "application/vnd.openxmlformats-officedocument.presentationml.presentation"
            | "application/zip"
            | "application/vnd.rar"
            | "application/x-7z-compressed"
            | "application/gzip"
            | "application/x-tar"
            | "application/epub+zip"
    )
}

/// Если файл заявлен как картинка, его сигнатура должна совпадать с расширением.
pub fn image_bytes_match_ext(ext: &str, bytes: &[u8]) -> bool {
    let Some((detected, _)) = detect_image(bytes) else {
        return false;
    };
    match ext {
        "jpg" | "jpeg" => detected == "jpg",
        other => detected == other,
    }
}

pub fn is_valid_media_filename(fname: &str) -> bool {
    !fname.is_empty()
        && fname.len() <= 160
        && !fname.contains(['/', '\\', '\0'])
        && fname
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        && mime_for_name(fname).is_some()
}

/// Проверяет ссылку на медиа: локальный /media/<безопасное имя> или https URL.
pub fn is_safe_media_ref(url: &str) -> bool {
    if let Some(name) = url.strip_prefix("/media/") {
        return is_valid_media_filename(name);
    }
    url.starts_with("https://")
        && url.len() <= 2048
        && !url.chars().any(char::is_whitespace)
        && !url.chars().any(char::is_control)
}

/// Локальный URL: возвращает имя файла, если это /media/<имя>.
pub fn local_media_name(url: &str) -> Option<&str> {
    url.strip_prefix("/media/")
        .filter(|name| is_valid_media_filename(name))
}

/// Ссылка на аватар: локальный медиафайл-картинка или https.
pub fn is_safe_avatar_ref(url: &str) -> bool {
    if let Some(name) = url.strip_prefix("/media/") {
        return is_valid_media_filename(name)
            && ext_of_name(name).is_some_and(|ext| is_image_ext(&ext));
    }
    url.starts_with("https://")
        && url.len() <= 2048
        && !url.chars().any(char::is_whitespace)
        && !url.chars().any(char::is_control)
}

/// Разрешён ли тип медиа для конкретного вида сообщения.
pub fn kind_accepts_media(kind: &str, url: &str) -> bool {
    if !is_safe_media_ref(url) {
        return false;
    }
    let Some(ext) = ext_of_name(url) else {
        // Внешние https-ссылки без расширения допускаем только для файлов.
        return kind == "file";
    };
    match kind {
        "photo" => is_image_ext(&ext),
        "voice" => is_audio_ext(&ext),
        "video_note" => is_video_ext(&ext),
        "file" => true,
        _ => false,
    }
}

/// MIME для отдачи файла по расширению (без доверия исходному заголовку).
pub fn serve_mime(fname: &str) -> (&'static str, bool) {
    if let Some(mime) = mime_for_name(fname) {
        // Картинки/аудио/видео можно показывать inline; документы — только скачиванием.
        let inline =
            mime.starts_with("image/") || mime.starts_with("audio/") || mime.starts_with("video/");
        (mime, inline)
    } else {
        ("application/octet-stream", false)
    }
}

/// Удаляет локальный медиафайл по URL `/media/<имя>`.
/// Вызывать только после проверки, что на файл больше нет ссылок в БД.
pub async fn remove_local_media(upload_dir: &str, url: Option<&str>) {
    let Some(url) = url else { return };
    let Some(name) = local_media_name(url) else {
        return;
    };
    let path = std::path::Path::new(upload_dir).join(name);
    let _ = tokio::fs::remove_file(path).await;
}

/// Удаляет локальный файл аватара пользователя (`ava_*`).
/// Вызывать только после проверки ссылок в БД и успешного обновления профиля.
pub async fn cleanup_avatar_file(upload_dir: &str, url: Option<&str>) {
    let Some(url) = url else { return };
    let Some(name) = local_media_name(url) else {
        return;
    };
    if !name.starts_with("ava_") {
        return;
    }
    remove_local_media(upload_dir, Some(url)).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowlist_rejects_active_content() {
        for name in ["x.html", "x.htm", "x.svg", "x.js", "x.mjs", "x.php"] {
            assert!(!is_valid_media_filename(name), "{name} must be rejected");
        }
        for name in ["x.png", "x.webm", "x.pdf"] {
            assert!(is_valid_media_filename(name), "{name} must be accepted");
        }
        assert!(!is_valid_media_filename("../x.png"));
        assert!(!is_valid_media_filename("a/b.png"));
    }

    #[test]
    fn media_kind_matches_extension() {
        assert!(kind_accepts_media("photo", "/media/a.png"));
        assert!(!kind_accepts_media("photo", "/media/a.pdf"));
        assert!(kind_accepts_media("voice", "/media/a.webm"));
        assert!(kind_accepts_media("video_note", "/media/a.webm"));
        assert!(!kind_accepts_media("video_note", "/media/a.mp3"));
        assert!(kind_accepts_media("file", "/media/a.pdf"));
        assert!(!kind_accepts_media("file", "javascript:alert(1)"));
        assert!(!kind_accepts_media("file", "/media/x.html"));
        assert!(!is_safe_avatar_ref("/media/x.pdf"));
        assert!(is_safe_avatar_ref("/media/ava_1.png"));
    }

    #[test]
    fn image_magic_must_match_extension() {
        let png = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0];
        assert!(image_bytes_match_ext("png", &png));
        assert!(!image_bytes_match_ext("jpg", &png));
        assert!(!image_bytes_match_ext("png", b"<svg></svg>"));
        assert!(!image_bytes_match_ext("png", b""));
    }

    #[tokio::test]
    async fn cleanup_removes_only_avatar_files() {
        let dir = std::env::temp_dir().join(format!("vg-media-test-{}", uuid::Uuid::new_v4()));
        tokio::fs::create_dir_all(&dir).await.expect("mkdir");
        let dir_s = dir.to_string_lossy().to_string();
        let avatar = dir.join("ava_1.png");
        let other = dir.join("other.png");
        tokio::fs::write(&avatar, b"x").await.expect("write avatar");
        tokio::fs::write(&other, b"x").await.expect("write other");

        cleanup_avatar_file(&dir_s, Some("/media/ava_1.png")).await;
        assert!(!avatar.exists(), "old avatar must be removed");

        cleanup_avatar_file(&dir_s, Some("/media/other.png")).await;
        assert!(other.exists(), "non-avatar media must be kept");

        cleanup_avatar_file(&dir_s, Some("https://example.com/ava_2.png")).await;
        let _ = tokio::fs::remove_dir_all(&dir).await;
    }
}
