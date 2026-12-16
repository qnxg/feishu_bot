use jsonwebtoken::{EncodingKey, Header};
use serde::Serialize;

use crate::config::YqworkConfig;

// 定义载荷
#[derive(Serialize)]
struct Claims {
    id: u32,  // 工作台用户id
    exp: u64, // 到期时的Unix秒数
}

pub fn generate_token(yqwork_config: &YqworkConfig) -> anyhow::Result<String> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs();

    let claims = Claims {
        id: yqwork_config.user_id,
        exp: now + 24 * 60 * 60, // 一天后到期
    };

    Ok(jsonwebtoken::encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(yqwork_config.jwt_secret.as_bytes()),
    )?)
}
