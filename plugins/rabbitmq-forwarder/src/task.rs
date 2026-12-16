use async_trait::async_trait;
use bot_core::feishu::client::FeishuClient;
use bot_core::task::BackgroundTask;
use bot_feedback_common::FeedbackMessageStore;
use tokio_util::sync::CancellationToken;

use crate::config::RabbitMqConfig;
use crate::relay::{self, RelayMode};

// 一个转发任务，后续交付给任务管理器统一处理
pub(super) struct RabbitMqForwardTask {
    config: RabbitMqConfig,
    feishu_client: FeishuClient,
    chat_id: String,
    storage: FeedbackMessageStore,
    mode: RelayMode,
}

impl RabbitMqForwardTask {
    pub(super) fn new(
        config: RabbitMqConfig,
        feishu_client: FeishuClient,
        chat_id: String,
        storage: FeedbackMessageStore,
        mode: RelayMode,
    ) -> Self {
        RabbitMqForwardTask {
            config,
            feishu_client,
            chat_id,
            storage,
            mode,
        }
    }
}

#[async_trait]
impl BackgroundTask for RabbitMqForwardTask {
    fn name(&self) -> &'static str {
        "rabbitmq_forwarder.relay"
    }

    async fn run(mut self: Box<Self>, shutdown: CancellationToken) -> anyhow::Result<()> {
        relay::run(
            &self.config,
            &mut self.feishu_client,
            &self.chat_id,
            &shutdown,
            &self.storage,
            &self.mode,
        )
        .await
    }
}
