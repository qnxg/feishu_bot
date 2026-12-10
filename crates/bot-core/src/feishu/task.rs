use async_trait::async_trait;
use tokio_util::sync::CancellationToken;

use crate::command::CommandRegistry;
use crate::config::FeishuConfig;
use crate::event_storage::EventStorage;
use crate::interaction::CardActionRegistry;
use crate::task::BackgroundTask;

use super::event;

// 框架事件任务接管完成注册的指令和卡片处理器
pub struct FeishuEventTask {
    feishu_config: FeishuConfig,
    target_chat_id: String,
    storage: EventStorage,
    command_registry: CommandRegistry,
    card_registry: CardActionRegistry,
}

impl FeishuEventTask {
    pub fn new(
        feishu_config: FeishuConfig,
        target_chat_id: String,
        storage: EventStorage,
        command_registry: CommandRegistry,
        card_registry: CardActionRegistry,
    ) -> Self {
        FeishuEventTask {
            feishu_config,
            target_chat_id,
            storage,
            command_registry,
            card_registry,
        }
    }
}

#[async_trait]
impl BackgroundTask for FeishuEventTask {
    fn name(&self) -> &'static str {
        "feishu.events"
    }

    async fn run(self: Box<Self>, shutdown: CancellationToken) -> anyhow::Result<()> {
        event::listen(
            &self.feishu_config,
            &shutdown,
            &self.target_chat_id,
            &self.storage,
            &self.command_registry,
            &self.card_registry,
        )
        .await
    }
}
