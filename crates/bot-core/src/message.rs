use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Deserialize)]
pub struct MessageReceipt {
    pub message_id: String, // 飞书为本次发送生成的聊天消息 ID
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
pub enum MessageContent {
    Text { text: String },
    Image { image_key: String },
    Card(Value),
}

// 收到的文字消息
pub struct IncomingMessage {
    pub message_id: String,                // 原消息id
    pub chat_id: String,                   // 所在群id
    pub sender_open_id: String,            // 发送者id
    pub text: String,                      // 正文
    pub parent_message_id: Option<String>, // 被回复时引用的消息的id
}
