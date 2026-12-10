use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use crate::message::{IncomingMessage, MessageContent, MessageReceipt};
#[derive(Serialize)]
pub struct SendMessageRequest {
    pub receive_id: String, // 接收者 ID
    pub msg_type: String,   // 消息类型
    pub content: String,    // 消息内容的 JSON 字符串
}

#[derive(Deserialize)]
pub struct SendMessageResponse {
    pub code: i32,                    // 飞书业务结果码
    pub msg: String,                  // 本次接口调用的结果说明
    pub data: Option<MessageReceipt>, // 返回的消息数据；
}

// 更新消息
#[derive(Deserialize)]
pub struct UpdateMessageResponse {
    pub code: i32,   // 业务结果
    pub msg: String, // 结果说明
}

// 构造请求
pub fn build_text_request(chat_id: &str, text: &str) -> anyhow::Result<SendMessageRequest> {
    if chat_id.trim().is_empty() {
        anyhow::bail!("群id为空!");
    }

    let send_str = if text.trim().is_empty() {
        "[反馈正文为空]"
    } else {
        text
    };

    let text_content = MessageContent::Text {
        text: send_str.to_string(),
    };

    Ok(SendMessageRequest {
        receive_id: chat_id.to_string(),
        msg_type: "text".to_string(),
        content: serde_json::to_string(&text_content)?,
    })
}

// 发送文字消息
pub async fn send_text(
    client: &Client,
    access_token: &str,
    chat_id: &str,
    text: &str,
) -> anyhow::Result<MessageReceipt> {
    let content = MessageContent::Text {
        text: text.to_owned(),
    };
    send_message(client, access_token, chat_id, &content).await
}

// 构造不同类型的消息请求
pub fn build_message_request(
    chat_id: &str,
    content: &MessageContent,
) -> anyhow::Result<SendMessageRequest> {
    if let MessageContent::Text { text } = content {
        return build_text_request(chat_id, text);
    }
    if chat_id.trim().is_empty() {
        anyhow::bail!("群id为空!");
    }
    let msg_type = match content {
        MessageContent::Text { .. } => "text",
        MessageContent::Image { .. } => "image",
        MessageContent::Card(_) => "interactive",
    };
    Ok(SendMessageRequest {
        receive_id: chat_id.to_owned(),
        msg_type: msg_type.to_owned(),
        content: serde_json::to_string(content)?,
    })
}

// 发送消息
pub async fn send_message(
    client: &Client,
    access_token: &str,
    chat_id: &str,
    content: &MessageContent,
) -> anyhow::Result<MessageReceipt> {
    let request = build_message_request(chat_id, content)?;

    // 发送
    let post_response = client
        .post("https://open.feishu.cn/open-apis/im/v1/messages?receive_id_type=chat_id")
        .bearer_auth(access_token)
        .json(&request)
        .send()
        .await?
        .error_for_status()?;

    // 解析响应
    let send_message_response = post_response.json::<SendMessageResponse>().await?;

    if send_message_response.code != 0 {
        anyhow::bail!(
            "消息发送失败，错误码{}，原因{}",
            send_message_response.code,
            send_message_response.msg
        );
    }

    // 从响应中取出消息回执
    let message_receipt = match send_message_response.data {
        Some(receipt) => {
            if receipt.message_id.trim().is_empty() {
                anyhow::bail!("响应id为空");
            }
            receipt
        }
        None => {
            anyhow::bail!("响应缺少data");
        }
    };

    Ok(message_receipt)
}

pub async fn reply_message(
    client: &Client,
    access_token: &str,
    message_id: &str,
    content: &MessageContent,
) -> anyhow::Result<MessageReceipt> {
    if message_id.trim().is_empty() {
        anyhow::bail!("回复消息时目标消息id为空");
    }
    // 判断消息类型
    let msg_type = match content {
        MessageContent::Image { .. } => "image",
        MessageContent::Text { .. } => "text",
        MessageContent::Card(_) => "interactive",
    };

    // 序列化MessageContent
    let content_json = serde_json::to_string(content)?;

    // 序列化正文
    let text_request = serde_json::json!({
        "msg_type": msg_type,
        "content": content_json,
    });

    // 构造地址
    let url = format!("https://open.feishu.cn/open-apis/im/v1/messages/{message_id}/reply");

    // 发送消息
    let post_response = client
        .post(url)
        .bearer_auth(access_token)
        .json(&text_request)
        .send()
        .await?
        .error_for_status()?;

    // 解析响应
    let send_message_response = post_response.json::<SendMessageResponse>().await?;

    if send_message_response.code != 0 {
        anyhow::bail!(
            "回复消息发送失败，错误码{}，原因{}",
            send_message_response.code,
            send_message_response.msg
        );
    }

    // 从响应中取出消息回执
    let message_receipt = match send_message_response.data {
        Some(receipt) => {
            if receipt.message_id.trim().is_empty() {
                anyhow::bail!("响应id为空");
            }
            receipt
        }
        None => {
            anyhow::bail!("响应缺少data");
        }
    };

    Ok(message_receipt)
}

pub async fn update_card(
    client: &Client,
    access_token: &str,
    message_id: &str,
    card: &Value,
) -> anyhow::Result<()> {
    if message_id.trim().is_empty() {
        anyhow::bail!("更新卡片时目标消息id为空");
    }

    // 序列化卡片内容
    let content = serde_json::to_string(card)?;
    // 序列化请求正文
    let request = serde_json::json!({
        "content": content
    });

    let url = format!("https://open.feishu.cn/open-apis/im/v1/messages/{message_id}");

    let response = client
        .patch(url)
        .bearer_auth(access_token)
        .json(&request)
        .send()
        .await?
        .error_for_status()?;

    // 解析响应
    let update_message_response = response.json::<UpdateMessageResponse>().await?;

    if update_message_response.code != 0 {
        anyhow::bail!(
            "卡片更新发送失败，错误码{}，原因{}",
            update_message_response.code,
            update_message_response.msg
        );
    }

    Ok(())
}
