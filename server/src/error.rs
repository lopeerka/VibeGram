use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("не найдено")]
    NotFound,
    #[error("нет доступа")]
    Forbidden,
    #[error("неверные данные: {0}")]
    BadRequest(String),
    #[error("не авторизован")]
    Unauthorized,
    #[error("конфликт")]
    Conflict(String),
    #[error("слишком много запросов")]
    TooMany,
    #[error("ошибка сервера: {0}")]
    Internal(String),
}
impl From<sqlx::Error> for ApiError {
    fn from(e: sqlx::Error) -> Self {
        match e {
            sqlx::Error::RowNotFound => ApiError::NotFound,
            other => {
                // Дубликаты уникальных полей из SQLite
                let s = other.to_string();
                if s.contains("UNIQUE") || s.contains("unique") || s.contains("duplicate") {
                    ApiError::Conflict("уже занято".into())
                } else {
                    tracing::error!("sqlx: {s}");
                    ApiError::Internal(s)
                }
            }
        }
    }
}
impl From<vibegram_core::ValidationError> for ApiError {
    fn from(e: vibegram_core::ValidationError) -> Self {
        ApiError::BadRequest(e.to_string())
    }
}
impl From<serde_json::Error> for ApiError {
    fn from(e: serde_json::Error) -> Self {
        ApiError::Internal(e.to_string())
    }
}
/// Ошибку уникальности превращаем в 409, остальные ошибки БД — в 500,
/// не теряя причину для логов.
pub fn conflict_or_internal(e: sqlx::Error, message: &str) -> ApiError {
    if let sqlx::Error::Database(db) = &e {
        if db.is_unique_violation() {
            return ApiError::Conflict(message.to_string());
        }
    }
    ApiError::from(e)
}
impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, msg) = match &self {
            ApiError::NotFound => (StatusCode::NOT_FOUND, self.to_string()),
            ApiError::Forbidden => (StatusCode::FORBIDDEN, self.to_string()),
            ApiError::BadRequest(_) => (StatusCode::BAD_REQUEST, self.to_string()),
            ApiError::Unauthorized => (StatusCode::UNAUTHORIZED, self.to_string()),
            ApiError::Conflict(_) => (StatusCode::CONFLICT, self.to_string()),
            ApiError::TooMany => (StatusCode::TOO_MANY_REQUESTS, self.to_string()),
            ApiError::Internal(_) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "внутренняя ошибка".to_string(),
            ),
        };
        (status, Json(json!({ "error": msg }))).into_response()
    }
}
pub type ApiResult<T> = Result<T, ApiError>;
