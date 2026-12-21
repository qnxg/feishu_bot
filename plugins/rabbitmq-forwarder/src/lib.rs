mod message;
mod relay;
mod task;

use bot_core::config::FeishuConfig;
use bot_core::feishu::client::FeishuClient;
use bot_core::plugin::{Plugin, PluginRegistrar};
use bot_rabbitmq::RabbitMqConfig;

pub struct RabbitMqForwarderPlugin {
    pub rabbitmq_config: RabbitMqConfig,
    pub feishu_config: FeishuConfig,
    pub chat_id: String,
}

impl Plugin for RabbitMqForwarderPlugin {
    fn id(&self) -> &'static str {
        "rabbitmq_forwarder"
    }

    fn register(&self, registrar: &mut PluginRegistrar<'_>) -> anyhow::Result<()> {
        registrar
            .tasks
            .register(Box::new(task::RabbitMqForwardTask {
                rabbitmq_config: self.rabbitmq_config.clone(),
                handler: relay::TextRelay {
                    feishu_client: FeishuClient::new(self.feishu_config.clone())?,
                    chat_id: self.chat_id.clone(),
                },
            }))
    }
}
