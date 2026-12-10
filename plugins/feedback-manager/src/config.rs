use serde::Deserialize;

#[derive(Deserialize, Clone)]
pub struct YqworkConfig {
    pub base_url: String,
    pub user_id: u32,
    pub jwt_secret: String,
}
