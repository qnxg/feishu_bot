use std::sync::Arc;

use async_trait::async_trait;
use bot_core::feishu::client::FeishuClient;
use bot_rabbitmq::QueueMessageHandler;

use crate::{message, service::FeedbackService};

pub(super) struct FeedbackRelay {
    pub service: Arc<FeedbackService>,
    pub feishu_client: FeishuClient,
    pub chat_id: String,
}

#[async_trait]
impl QueueMessageHandler for FeedbackRelay {
    async fn handle(&mut self, data: &[u8]) -> anyhow::Result<()> {
        let feedback_id = message::parse_feedback_id(data)?;
        let yqwork = &self.service.yqwork;
        let detail = yqwork.get_feedback_detail_with_retry(feedback_id).await;
        let content = message::feedback_content(
            feedback_id,
            detail,
            yqwork.get_feedback_replies_with_retry(feedback_id),
            &mut self.feishu_client,
        )
        .await?;
        let receipt = self
            .feishu_client
            .send_message(&self.chat_id, &content)
            .await?;

        // 详情和告警都保存消息关联，处理成功后由消费循环 ACK。
        self.service
            .storage
            .save_feedback_message(&self.chat_id, &receipt.message_id, feedback_id)
            .await?;
        tracing::info!(message_id = %receipt.message_id, feedback_id, "反馈消息发送并关联完成");
        Ok(())
    }
}
