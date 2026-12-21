pub mod card;
pub mod commands;
pub mod image;
pub mod interaction;
mod message;
mod relay;
pub mod service;
pub mod storage;
mod task;

use std::sync::Arc;

use bot_core::config::FeishuConfig;
use bot_core::feishu::client::FeishuClient;
use bot_core::plugin::{Plugin, PluginRegistrar};
use bot_rabbitmq::RabbitMqConfig;

use crate::service::FeedbackService;

pub struct FeedbackRelayConfig {
    pub rabbitmq: RabbitMqConfig,
    pub feishu: FeishuConfig,
    pub chat_id: String,
}

pub struct FeedbackManagerPlugin {
    relay_config: Option<FeedbackRelayConfig>,
    service: Arc<FeedbackService>,
}

impl FeedbackManagerPlugin {
    pub fn new(service: Arc<FeedbackService>, relay_config: Option<FeedbackRelayConfig>) -> Self {
        FeedbackManagerPlugin {
            service,
            relay_config,
        }
    }
}

impl Plugin for FeedbackManagerPlugin {
    fn id(&self) -> &'static str {
        "feedback_manager"
    }

    fn register(&self, registrar: &mut PluginRegistrar<'_>) -> anyhow::Result<()> {
        commands::register_commands(registrar.commands, self.id(), Arc::clone(&self.service))?;

        interaction::register_card_actions(
            registrar.card_actions,
            self.id(),
            Arc::clone(&self.service),
        )?;

        if let Some(relay_config) = &self.relay_config {
            let handler = relay::FeedbackRelay {
                service: Arc::clone(&self.service),
                feishu_client: FeishuClient::new(relay_config.feishu.clone())?,
                chat_id: relay_config.chat_id.clone(),
            };
            registrar.tasks.register(Box::new(task::FeedbackRelayTask {
                rabbitmq_config: relay_config.rabbitmq.clone(),
                handler,
            }))?;
        }

        Ok(())
    }
}
