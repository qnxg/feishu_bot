use async_trait::async_trait;
use bot_core::feishu::client::FeishuClient;
use bot_feedback_common::FeedbackMessageStore;
use bot_rabbitmq::QueueMessageHandler;
use bot_yqwork::YqworkClient;
use tokio_util::sync::CancellationToken;

use crate::config::RabbitMqConfig;
use crate::message;

#[derive(Clone)]
pub(super) enum RelayMode {
    Text,
    Feedback(YqworkClient),
}

// 将队列消息转为飞书消息，保留文本与反馈两种处理模式
struct RelayHandler<'a> {
    feishu_client: &'a mut FeishuClient,
    chat_id: &'a str,
    storage: &'a FeedbackMessageStore,
    mode: &'a RelayMode,
}

#[async_trait]
impl QueueMessageHandler for RelayHandler<'_> {
    async fn handle(&mut self, data: &[u8]) -> anyhow::Result<()> {
        let (content, feedback_id) = match self.mode {
            RelayMode::Text => (message::text_content(data)?, None),
            RelayMode::Feedback(yqwork) => {
                let feedback_id = message::parse_feedback_id(data)?;
                let detail = yqwork.get_feedback_detail_with_retry(feedback_id).await;
                (
                    message::feedback_content(feedback_id, detail)?,
                    Some(feedback_id),
                )
            }
        };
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
    mode: &RelayMode,
) -> anyhow::Result<()> {
    let mut handler = RelayHandler {
        feishu_client,
        chat_id,
        storage,
        mode,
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
