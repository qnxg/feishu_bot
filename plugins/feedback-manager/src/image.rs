use bot_core::{feishu::client::FeishuClient, message::MessageContent};

use crate::yqwork::models::FeedbackDetail;

pub async fn feedback_image_content(
    feishu_client: &mut FeishuClient,
    feedback: &FeedbackDetail,
) -> anyhow::Result<MessageContent> {
    match feedback.img_url.as_deref() {
        Some(url) => {
            let image_data = feishu_client.download_image(url).await?;
            let image_key = feishu_client.upload_image(image_data).await?;

            Ok(MessageContent::Image { image_key })
        }
        None => Ok(MessageContent::Text {
            text: "该反馈没有附加图片".to_string(),
        }),
    }
}
