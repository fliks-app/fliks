use crate::http::AppError;

const BCRYPT_COST: u32 = 12;

/// bcrypt at the one cost every stored hash uses (`auth.md` rule 30), off the async threads.
pub async fn hash_password(password: String) -> Result<String, AppError> {
    tokio::task::spawn_blocking(move || bcrypt::hash(password, BCRYPT_COST))
        .await
        .map_err(|e| AppError::internal(e.to_string()))?
        .map_err(|e| AppError::internal(e.to_string()))
}

/// Whether `password` is the one of `hash`, off the async threads; a hash that cannot be read matches nothing.
pub async fn password_matches(password: String, hash: String) -> Result<bool, AppError> {
    tokio::task::spawn_blocking(move || bcrypt::verify(password, &hash).unwrap_or(false))
        .await
        .map_err(|e| AppError::internal(e.to_string()))
}
