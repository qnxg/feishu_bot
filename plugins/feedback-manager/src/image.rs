use bot_core::{feishu::client::FeishuClient, message::MessageContent};
use bot_yqwork::FeedbackDetail;

pub async fn feedback_image_content(
    feishu_client: &mut FeishuClient,
    feedback: &FeedbackDetail,
) -> anyhow::Result<MessageContent> {
    match feedback_image_key(feishu_client, feedback).await? {
        Some(image_key) => Ok(MessageContent::Image { image_key }),
        None => Ok(MessageContent::Text {
            text: "该反馈没有附加图片".to_string(),
        }),
    }
}

pub(crate) async fn feedback_image_key(
    feishu_client: &mut FeishuClient,
    feedback: &FeedbackDetail,
) -> anyhow::Result<Option<String>> {
    let Some(url) = feedback.img_url.as_deref() else {
        return Ok(None);
    };

    let image_data = feishu_client.download_image(url).await?;
    let image_key = feishu_client.upload_image(image_data).await?;
    Ok(Some(image_key))
}
