use bot_core::feishu::message::MessageContent;
use serde::Deserialize;

use super::card;
use crate::config::QueueMessageFormat;

#[derive(Deserialize)]
struct FeedbackNotification {
    id: u64,
    desc: String,
    stu_id: Option<String>,
    img_url: Option<String>,
}

// 将队列消息转换为发送内容和反馈关联id
pub(super) fn prepare_message(
    data: &[u8],
    format: QueueMessageFormat,
) -> anyhow::Result<(MessageContent, Option<u32>)> {
    match format {
        QueueMessageFormat::Text => Ok((
            MessageContent::Text {
                text: std::str::from_utf8(data)?.to_owned(),
            },
            None,
        )),
        QueueMessageFormat::Feedback => {
            let feedback: FeedbackNotification = serde_json::from_slice(data)?;
            let feedback_id = u32::try_from(feedback.id)?;
            let card = card::feedback_notification_card(
                feedback_id,
                feedback.stu_id.as_deref(),
                &feedback.desc,
                feedback.img_url.is_some(),
            )?;
            Ok((MessageContent::Card(card), Some(feedback_id)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_does_not_create_feedback_mapping() -> anyhow::Result<()> {
        let text = r#"{"id":5313,"desc":"普通文本中的JSON"}"#;
        let (body, feedback_id) = prepare_message(text.as_bytes(), QueueMessageFormat::Text)?;
        assert!(matches!(body, MessageContent::Text { text: body } if body == text));
        assert_eq!(feedback_id, None);
        Ok(())
    }

    #[test]
    fn feedback_notification_preserves_id_and_body() -> anyhow::Result<()> {
        let payload = serde_json::json!({
            "id": 5313,
            "stu_id": "20260001",
            "desc": "第一行\n第二行",
            "img_url": "https://example.com/test.png",
        });
        let (body, feedback_id) =
            prepare_message(&serde_json::to_vec(&payload)?, QueueMessageFormat::Feedback)?;
        assert_eq!(feedback_id, Some(5313));
        let MessageContent::Card(card) = body else {
            panic!("反馈通知应生成为卡片");
        };
        assert_eq!(card["header"]["title"]["content"], "收到新的反馈 #5313");
        assert_eq!(card["body"]["elements"][0]["content"], "学号：20260001");
        assert_eq!(
            card["body"]["elements"][1]["content"],
            "**描述**\n第一行\n第二行\n\n（含有图片）"
        );
        let image_button = &card["body"]["elements"][2];
        assert_eq!(image_button["disabled"], false);
        assert_eq!(
            image_button["behaviors"][0]["value"],
            serde_json::json!({"action": "feedback_image", "feedback_id": 5313})
        );
        assert_eq!(
            card["body"]["elements"][3]["behaviors"][0]["value"],
            serde_json::json!({"action": "feedback_detail", "feedback_id": 5313})
        );
        // 检查发送类型和卡片正文的编码
        let request = bot_core::feishu::message::build_message_request(
            "test-chat",
            &MessageContent::Card(card.clone()),
        )?;
        assert_eq!(request.msg_type, "interactive");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&request.content)?,
            card
        );
        Ok(())
    }

    #[test]
    fn feedback_without_image_disables_image_button() -> anyhow::Result<()> {
        let payload = br#"{"id":5313,"desc":"test"}"#;
        let (body, feedback_id) = prepare_message(payload, QueueMessageFormat::Feedback)?;
        assert_eq!(feedback_id, Some(5313));
        let MessageContent::Card(card) = body else {
            panic!("反馈通知应生成为卡片");
        };
        assert_eq!(card["body"]["elements"][0]["content"], "学号：未提供");
        assert_eq!(card["body"]["elements"][2]["disabled"], true);
        assert_eq!(
            card["body"]["elements"][2]["text"]["content"],
            "（未提供图片）"
        );
        Ok(())
    }

    #[test]
    fn invalid_feedback_is_not_treated_as_plain_text() {
        for payload in [
            serde_json::json!({"desc": "缺少id"}),
            serde_json::json!({"id": u64::from(u32::MAX) + 1, "desc": "id超出范围"}),
        ] {
            assert!(
                prepare_message(
                    &serde_json::to_vec(&payload).unwrap(),
                    QueueMessageFormat::Feedback,
                )
                .is_err()
            );
        }
    }
}
