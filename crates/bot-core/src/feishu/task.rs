use async_trait::async_trait;
use tokio_util::sync::CancellationToken;

use crate::access::ChatAccessPolicy;
use crate::admin_storage::AdminStorage;
use crate::command::CommandRegistry;
use crate::config::FeishuConfig;
use crate::event_storage::EventStorage;
use crate::interaction::CardActionRegistry;
use crate::task::BackgroundTask;

use super::event;

// 框架事件任务接管完成注册的指令和卡片处理器
// 这里的任务指的是飞书的监听任务，不要和 src/task.rs 里的任务搞混了
pub struct FeishuEventTask {
    feishu_config: FeishuConfig,
    storage: EventStorage,
    command_registry: CommandRegistry,
    card_registry: CardActionRegistry,
    access_policy: ChatAccessPolicy,
    admin_storage: AdminStorage,
}

impl FeishuEventTask {
    pub fn new(
        feishu_config: FeishuConfig,
        storage: EventStorage,
        command_registry: CommandRegistry,
        card_registry: CardActionRegistry,
        access_policy: ChatAccessPolicy,
        admin_storage: AdminStorage,
    ) -> Self {
        FeishuEventTask {
            feishu_config,
            storage,
            command_registry,
            card_registry,
            access_policy,
            admin_storage,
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
            &self.storage,
            &self.command_registry,
            &self.card_registry,
            &self.access_policy,
            &self.admin_storage,
        )
        .await
    }
}
