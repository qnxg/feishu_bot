use async_trait::async_trait;
use bot_core::feishu::client::FeishuClient;
use bot_rabbitmq::QueueMessageHandler;

use crate::message;

pub(super) struct TextRelay {
    pub feishu_client: FeishuClient,
    pub chat_id: String,
}

#[async_trait]
impl QueueMessageHandler for TextRelay {
    async fn handle(&mut self, data: &[u8]) -> anyhow::Result<()> {
        let content = message::text_content(data)?;
        self.feishu_client
            .send_message(&self.chat_id, &content)
            .await?;
        Ok(())
    }
}
