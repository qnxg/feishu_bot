mod card;
pub mod config;
mod message;
mod relay;
mod task;

use anyhow::Context;
use bot_core::config::FeishuConfig;
use bot_core::feishu::client::FeishuClient;
use bot_core::plugin::{Plugin, PluginRegistrar};
use bot_feedback_common::FeedbackMessageStore;
use bot_yqwork::YqworkClient;

use crate::config::{QueueMessageFormat, RabbitMqConfig};
use crate::relay::RelayMode;
use crate::task::RabbitMqForwardTask;

pub struct RabbitMqForwarderPlugin {
    config: RabbitMqConfig,
    feishu_config: FeishuConfig,
    chat_id: String,
    storage: FeedbackMessageStore,
    mode: RelayMode,
}

impl RabbitMqForwarderPlugin {
    pub fn new(
        config: RabbitMqConfig,
        feishu_config: FeishuConfig,
        chat_id: String,
        storage: FeedbackMessageStore,
        yqwork: Option<YqworkClient>,
    ) -> anyhow::Result<Self> {
        let mode = match config.message_format {
            QueueMessageFormat::Text => RelayMode::Text,
            QueueMessageFormat::Feedback => {
                RelayMode::Feedback(yqwork.context("反馈转发缺少工作台客户端")?)
            }
        };
        Ok(RabbitMqForwarderPlugin {
            config,
            feishu_config,
            chat_id,
            storage,
            mode,
        })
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
            self.mode.clone(),
        );

        registrar.tasks.register(Box::new(task))
    }
}
