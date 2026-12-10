use bot_core::message::IncomingMessage;

use crate::{storage::FeedbackStorage, yqwork::client::YqworkClient};

// 创建服务，用于集中提供反馈业务需要的能力
pub struct FeedbackService {
    pub(crate) yqwork: YqworkClient,
    pub(crate) storage: FeedbackStorage,
}

impl FeedbackService {
    pub fn new(yqwork: YqworkClient, storage: FeedbackStorage) -> Self {
        FeedbackService { yqwork, storage }
    }

    // 返回指令指定的反馈ID,优先使用用户引用的消息所关联的反馈ID
    pub async fn resolve_feedback_id(
        &self,
        message: &IncomingMessage,
        args: &str,
    ) -> anyhow::Result<Option<u32>> {
        match message.parent_message_id.as_deref() {
            // 判断指令是否引用了之前的消息
            Some(message_id) => {
                // 搜索该引用关联的反馈id
                let feedback_id = self
                    .storage
                    .find_feedback_id(message.chat_id.as_str(), message_id)
                    .await?;

                if let Some(id) = feedback_id {
                    return Ok(Some(id));
                }
            }
            None => {}
        }
        Ok(args.trim().parse::<u32>().ok())
    }

    // 将潜在的快捷回复解析为正文
    pub async fn resolve_fast_reply_content(
        &self,
        content: &str,
    ) -> anyhow::Result<Option<String>> {
        let candidate = content.trim();

        match candidate.strip_prefix('#') {
            Some(id) => {
                // id 不为空且不包含空格
                if !id.is_empty() && !id.chars().any(char::is_whitespace) {
                    let content_result = self.storage.find_fast_reply(id).await;
                    return content_result;
                }
            }
            None => {}
        }
        Ok(Some(content.to_string()))
    }
}
