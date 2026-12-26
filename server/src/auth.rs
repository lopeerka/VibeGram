use crate::db::now;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use argon2::password_hash::{PasswordHash, PasswordVerifier, SaltString};
use argon2::{Argon2, PasswordHasher};
use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use jsonwebtoken::{DecodingKey, EncodingKey, Header, Validation};
use rand::Rng;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Claims {
    pub sub: String,
    /// Идентификатор сессии: отзыв сессии сразу делает access-токен недействительным.
    pub sid: String,
    pub exp: i64,
    pub iat: i64,
    pub jti: String,
}

pub fn hash_password(pw: &str) -> ApiResult<String> {
    let salt = SaltString::generate(&mut rand::thread_rng());
    Argon2::default()
        .hash_password(pw.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| ApiError::Internal(e.to_string()))
}
pub fn verify_password(pw: &str, hash: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(hash) else {
        return false;
    };
    Argon2::default()
        .verify_password(pw.as_bytes(), &parsed)
        .is_ok()
}
pub fn sha256_hex(s: &str) -> String {
    hex::encode(Sha256::digest(s.as_bytes()))
}
pub fn random_token() -> String {
    let b: [u8; 32] = rand::thread_rng().gen();
    hex::encode(b)
}
pub fn random_code() -> String {
    format!("{:06}", rand::thread_rng().gen_range(0..1_000_000))
}
pub fn make_access(state: &AppState, user_id: &str, session_id: &str) -> ApiResult<String> {
    let now = chrono::Utc::now().timestamp();
    let claims = Claims {
        sub: user_id.to_string(),
        sid: session_id.to_string(),
        exp: now + state.cfg.access_ttl_secs,
        iat: now,
        jti: uuid::Uuid::new_v4().to_string(),
    };
    jsonwebtoken::encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(state.cfg.jwt_secret.as_bytes()),
    )
    .map_err(|e| ApiError::Internal(e.to_string()))
}
pub fn verify_access(state: &AppState, token: &str) -> ApiResult<Claims> {
    let mut v = Validation::default();
    v.validate_exp = true;
    jsonwebtoken::decode::<Claims>(
        token,
        &DecodingKey::from_secret(state.cfg.jwt_secret.as_bytes()),
        &v,
    )
    .map(|d| d.claims)
    .map_err(|_| ApiError::Unauthorized)
}

/// Сессия существует, не отозвана и не истекла.
pub async fn session_active(state: &AppState, user_id: &str, session_id: &str) -> bool {
    let row: Option<(i64,)> = sqlx::query_as(
        "SELECT COUNT(*) FROM sessions WHERE id=? AND user_id=? AND revoked=0 AND expires_at>=?",
    )
    .bind(session_id)
    .bind(user_id)
    .bind(now())
    .fetch_optional(&state.pool)
    .await
    .ok()
    .flatten();
    row.is_some_and(|x| x.0 > 0)
}

/// Авторизованный пользователь (extractor): Bearer access-token + живая сессия.
#[derive(Debug, Clone)]
pub struct Auth(pub String);
impl FromRequestParts<AppState> for Auth {
    type Rejection = ApiError;
    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let claims = claims_from_parts(parts, state).await?;
        Ok(Auth(claims.sub))
    }
}

/// То же, что Auth, но с идентификатором текущей сессии (для списка устройств).
#[derive(Debug, Clone)]
pub struct SessionAuth {
    pub user_id: String,
    pub session_id: String,
}
impl FromRequestParts<AppState> for SessionAuth {
    type Rejection = ApiError;
    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let claims = claims_from_parts(parts, state).await?;
        Ok(SessionAuth {
            user_id: claims.sub,
            session_id: claims.sid,
        })
    }
}

async fn claims_from_parts(parts: &Parts, state: &AppState) -> ApiResult<Claims> {
    let hdr = parts
        .headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .ok_or(ApiError::Unauthorized)?;
    let token = hdr.strip_prefix("Bearer ").ok_or(ApiError::Unauthorized)?;
    let claims = verify_access(state, token)?;
    if !session_active(state, &claims.sub, &claims.sid).await {
        return Err(ApiError::Unauthorized);
    }
    Ok(claims)
}
