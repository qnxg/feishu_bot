use async_trait::async_trait;
use serde_json::Value;

use crate::{feishu::client::FeishuClient, message::MessageContent};

pub struct IncomingCardAction {
    pub event_id: String,       // 点击事件的唯一id
    pub message_id: String,     // 卡片消息id
    pub chat_id: String,        // 卡片所在群聊id
    pub sender_open_id: String, // 点击按钮的用户id
    pub action: String,         // 路由名称
    pub value: Value,           // 按钮携带的完整JSON
}

pub struct CardActionContext<'a> {
    pub event: &'a IncomingCardAction,
    pub feishu_client: &'a mut FeishuClient,
}

#[async_trait]
pub trait CardActionHandler: Send + Sync {
    fn name(&self) -> &'static str;

    async fn handle(&self, ctx: &mut CardActionContext<'_>) -> anyhow::Result<()>;
}

pub struct CardActionRegistry {
    handlers: Vec<Box<dyn CardActionHandler>>,
}

impl CardActionRegistry {
    pub fn new() -> Self {
        CardActionRegistry { handlers: vec![] }
    }

    pub fn find(&self, name: &str) -> Option<&dyn CardActionHandler> {
        for handler in &self.handlers {
            if handler.name() == name {
                return Some(handler.as_ref());
            }
        }
        None
    }

    pub fn register(&mut self, handler: Box<dyn CardActionHandler>) -> anyhow::Result<()> {
        if self.find(handler.name()).is_some() {
            anyhow::bail!("卡片动作名称冲突：{}", handler.name());
        } else {
            self.handlers.push(handler);
            Ok(())
        }
    }
}

pub async fn execute_card_action(
    registry: &CardActionRegistry,
    feishu_client: &mut FeishuClient,
    event: &IncomingCardAction,
) -> anyhow::Result<()> {
    let mut ctx = CardActionContext {
        event,
        feishu_client,
    };

    match registry.find(&event.action) {
        Some(handler) => {
            handler.handle(&mut ctx).await?;
        }
        None => {
            let content = MessageContent::Text {
                text: "该卡片操作暂不可用，请重新获取卡片或联系管理员".to_string(),
            };
            ctx.feishu_client
                .reply_message(&event.message_id, &content)
                .await?;
        }
    }

    Ok(())
}
