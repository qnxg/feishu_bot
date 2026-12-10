use async_trait::async_trait;
use bot_core::feishu::client::FeishuClient;
use bot_feedback_common::FeedbackMessageStore;
use bot_rabbitmq::QueueMessageHandler;
use tokio_util::sync::CancellationToken;

use crate::config::{QueueMessageFormat, RabbitMqConfig};
use crate::message;

// 将队列消息转为飞书消息，保留文本与反馈两种处理模式
struct RelayHandler<'a> {
    feishu_client: &'a mut FeishuClient,
    chat_id: &'a str,
    storage: &'a FeedbackMessageStore,
    message_format: QueueMessageFormat,
}

#[async_trait]
impl QueueMessageHandler for RelayHandler<'_> {
    async fn handle(&mut self, data: &[u8]) -> anyhow::Result<()> {
        let (content, feedback_id) = message::prepare_message(data, self.message_format)?;
        let receipt = self
            .feishu_client
            .send_message(self.chat_id, &content)
            .await?;

        // 反馈关联保存成功后，消费循环才能 ACK
        if let Some(feedback_id) = feedback_id {
            self.storage
                .save_feedback_message(self.chat_id, &receipt.message_id, feedback_id)
                .await?;
        }
        tracing::info!(
            message_id = %receipt.message_id,
            feedback_id = ?feedback_id,
            "队列消息发送并关联完成"
        );
        Ok(())
    }
}

// 完整消费生命周期由通用队列库执行
pub(super) async fn run(
    config: &RabbitMqConfig,
    feishu_client: &mut FeishuClient,
    chat_id: &str,
    shutdown: &CancellationToken,
    storage: &FeedbackMessageStore,
) -> anyhow::Result<()> {
    let mut handler = RelayHandler {
        feishu_client,
        chat_id,
        storage,
        message_format: config.message_format,
    };
    bot_rabbitmq::run(
        &config.url,
        &config.queue,
        "feishu_bot_relay",
        &mut handler,
        shutdown,
    )
    .await
}
