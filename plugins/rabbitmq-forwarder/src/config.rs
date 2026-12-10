use serde::Deserialize;

#[derive(Deserialize, Clone)]
pub struct RabbitMqConfig {
    pub url: String,
    pub queue: String,
    #[serde(default)]
    pub message_format: QueueMessageFormat,
}

#[derive(Deserialize, Default, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum QueueMessageFormat {
    #[default]
    Text,
    Feedback,
}
