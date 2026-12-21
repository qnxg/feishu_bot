use async_trait::async_trait;
use serde_json::Value;

use crate::{
    access::ChatAccessPolicy, admin_storage::AdminStorage, feishu::client::FeishuClient,
    message::MessageContent,
};

pub struct IncomingCardAction {
    pub event_id: String,          // 点击事件的唯一id
    pub message_id: String,        // 卡片消息id
    pub chat_id: String,           // 卡片所在群聊id
    pub sender_open_id: String,    // 点击按钮的用户id
    pub action: String,            // 路由名称
    pub value: Value,              // 按钮携带的完整JSON
    pub form_value: Option<Value>, // 按钮传递的表单数据
}

pub struct CardActionContext<'a> {
    pub event: &'a IncomingCardAction,
    pub feishu_client: &'a mut FeishuClient,
}

#[async_trait]
pub trait CardActionHandler: Send + Sync {
    fn name(&self) -> &'static str;

    fn admin_only(&self) -> bool {
        false
    }

    async fn handle(&self, ctx: &mut CardActionContext<'_>) -> anyhow::Result<()>;
}

// 保存卡片处理器及其所属插件
pub struct RegisteredCardAction {
    pub plugin_id: &'static str,
    pub handler: Box<dyn CardActionHandler>,
}

pub struct CardActionRegistry {
    registered_actions: Vec<RegisteredCardAction>,
}

impl CardActionRegistry {
    pub fn new() -> Self {
        CardActionRegistry {
            registered_actions: vec![],
        }
    }

    pub fn find(&self, name: &str) -> Option<&RegisteredCardAction> {
        for entry in &self.registered_actions {
            if entry.handler.name() == name {
                return Some(entry);
            }
        }
        None
    }

    pub fn register(
        &mut self,
        plugin_id: &'static str,
        handler: Box<dyn CardActionHandler>,
    ) -> anyhow::Result<()> {
        if self.find(handler.name()).is_some() {
            anyhow::bail!("卡片动作名称冲突：{}", handler.name());
        } else {
            self.registered_actions
                .push(RegisteredCardAction { plugin_id, handler });
            Ok(())
        }
    }
}

pub async fn execute_card_action(
    registry: &CardActionRegistry,
    feishu_client: &mut FeishuClient,
    event: &IncomingCardAction,
    access_policy: &ChatAccessPolicy,
    admin_storage: &AdminStorage,
) -> anyhow::Result<()> {
    let mut ctx = CardActionContext {
        event,
        feishu_client,
    };

    match registry.find(&event.action) {
        Some(entry) => {
            // 旧卡片同样按当前群的插件权限检查
            if !access_policy.allows_plugin(&event.chat_id, entry.plugin_id) {
                let content = MessageContent::Text {
                    text: "当前群未获准使用该插件".to_string(),
                };
                ctx.feishu_client
                    .reply_message(&event.message_id, &content)
                    .await?;
                return Ok(());
            }

            if entry.handler.admin_only() && !admin_storage.is_admin(&event.sender_open_id).await? {
                let content = MessageContent::Text {
                    text: "该操作仅限管理员使用".to_string(),
                };
                ctx.feishu_client
                    .reply_message(&event.message_id, &content)
                    .await?;
                return Ok(());
            }

            entry.handler.handle(&mut ctx).await?;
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
