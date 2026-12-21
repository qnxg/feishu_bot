use async_trait::async_trait;
use bot_core::task::BackgroundTask;
use bot_rabbitmq::RabbitMqConfig;
use tokio_util::sync::CancellationToken;

use crate::relay::FeedbackRelay;

pub(super) struct FeedbackRelayTask {
    pub rabbitmq_config: RabbitMqConfig,
    pub handler: FeedbackRelay,
}

#[async_trait]
impl BackgroundTask for FeedbackRelayTask {
    fn name(&self) -> &'static str {
        "feedback_manager.relay"
    }

    async fn run(mut self: Box<Self>, shutdown: CancellationToken) -> anyhow::Result<()> {
        bot_rabbitmq::run(
            &self.rabbitmq_config.url,
            &self.rabbitmq_config.queue,
            "feishu_bot_feedback",
            &mut self.handler,
            &shutdown,
        )
        .await
    }
}
