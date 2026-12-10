mod card;
pub mod config;
mod message;
mod relay;
mod task;

use bot_core::config::FeishuConfig;
use bot_core::feishu::client::FeishuClient;
use bot_core::plugin::{Plugin, PluginRegistrar};
use bot_feedback_common::FeedbackMessageStore;

use crate::config::RabbitMqConfig;
use crate::task::RabbitMqForwardTask;

pub struct RabbitMqForwarderPlugin {
    config: RabbitMqConfig,
    feishu_config: FeishuConfig,
    chat_id: String,
    storage: FeedbackMessageStore,
}

impl RabbitMqForwarderPlugin {
    pub fn new(
        config: RabbitMqConfig,
        feishu_config: FeishuConfig,
        chat_id: String,
        storage: FeedbackMessageStore,
    ) -> Self {
        RabbitMqForwarderPlugin {
            config,
            feishu_config,
            chat_id,
            storage,
        }
    }
}

impl Plugin for RabbitMqForwarderPlugin {
    fn id(&self) -> &'static str {
        "rabbitmq_forwarder"
    }

    fn register(&self, registrar: &mut PluginRegistrar<'_>) -> anyhow::Result<()> {
        // 为后台任务准备独立客户端和运行资源
        let feishu_client = FeishuClient::new(self.feishu_config.clone())?;

        let task = RabbitMqForwardTask::new(
            self.config.clone(),
            feishu_client,
            self.chat_id.clone(),
            self.storage.clone(),
        );

        registrar.tasks.register(Box::new(task))
    }
}
