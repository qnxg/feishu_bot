use async_trait::async_trait;
use bot_core::task::BackgroundTask;
use bot_rabbitmq::RabbitMqConfig;
use tokio_util::sync::CancellationToken;

use crate::relay::TextRelay;

pub(super) struct RabbitMqForwardTask {
    pub rabbitmq_config: RabbitMqConfig,
    pub handler: TextRelay,
}

#[async_trait]
impl BackgroundTask for RabbitMqForwardTask {
    fn name(&self) -> &'static str {
        "rabbitmq_forwarder.relay"
    }

    async fn run(mut self: Box<Self>, shutdown: CancellationToken) -> anyhow::Result<()> {
        bot_rabbitmq::run(
            &self.rabbitmq_config.url,
            &self.rabbitmq_config.queue,
            "feishu_bot_relay",
            &mut self.handler,
            &shutdown,
        )
        .await
    }
}
