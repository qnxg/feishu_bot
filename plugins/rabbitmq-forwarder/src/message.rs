use bot_core::feishu::message::MessageContent;
use bot_yqwork::FeedbackDetail;
use serde::Deserialize;

use super::card;

#[derive(Deserialize)]
struct FeedbackNotification {
    id: u32,
}

pub(super) fn text_content(data: &[u8]) -> anyhow::Result<MessageContent> {
    Ok(MessageContent::Text {
        text: std::str::from_utf8(data)?.to_owned(),
    })
}

pub(super) fn parse_feedback_id(data: &[u8]) -> anyhow::Result<u32> {
    let feedback: FeedbackNotification = serde_json::from_slice(data)?;
    Ok(feedback.id)
}

// 取详情失败时仍发送明确的告警卡片
pub(super) fn feedback_content(
    feedback_id: u32,
    detail: anyhow::Result<Option<FeedbackDetail>>,
) -> anyhow::Result<MessageContent> {
    let card = match detail {
        Ok(Some(feedback)) if feedback.id == feedback_id => card::feedback_notification_card(
            feedback_id,
            feedback.stu_id.as_deref(),
            &feedback.desc,
            feedback.img_url.is_some(),
        ),
        Ok(Some(feedback)) => {
            tracing::warn!(
                feedback_id,
                returned_id = feedback.id,
                "工作台返回了其他反馈"
            );
            card::feedback_failure_card(feedback_id, "工作台返回的反馈编号与通知不一致。")
        }
        Ok(None) => {
            tracing::warn!(feedback_id, "工作台未找到反馈");
            card::feedback_failure_card(feedback_id, "工作台未找到这条反馈。")
        }
        Err(error) => {
            tracing::error!(feedback_id, error = %format_args!("{error:#}"), "读取工作台反馈详情失败");
            card::feedback_failure_card(feedback_id, "无法读取工作台反馈详情，请检查机器人日志。")
        }
    }?;
    Ok(MessageContent::Card(card))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_preserves_json_as_text() -> anyhow::Result<()> {
        let text = r#"{"id":5313,"desc":"普通文本中的JSON"}"#;
        let body = text_content(text.as_bytes())?;
        assert!(matches!(body, MessageContent::Text { text: body } if body == text));
        Ok(())
    }

    #[test]
    fn accepts_id_only_and_legacy_queue_payloads() -> anyhow::Result<()> {
        assert_eq!(parse_feedback_id(br#"{"id":5313}"#)?, 5313);
        assert_eq!(
            parse_feedback_id(r#"{"id":5313,"desc":"旧队列描述"}"#.as_bytes())?,
            5313
        );
        Ok(())
    }

    fn workbench_feedback(image_url: Option<&str>) -> anyhow::Result<FeedbackDetail> {
        Ok(serde_json::from_value(serde_json::json!({
            "id": 5313,
            "stuId": "20260001",
            "desc": "第一行\n第二行",
            "imgUrl": image_url,
            "status": 0,
            "createdAt": "2026-12-16T12:00:00",
            "updatedAt": "2026-12-16T12:00:00"
        }))?)
    }

    #[test]
    fn feedback_notification_uses_workbench_detail() -> anyhow::Result<()> {
        let detail = workbench_feedback(Some("https://example.invalid/test.png"))?;
        let body = feedback_content(5313, Ok(Some(detail)))?;
        let MessageContent::Card(card) = body else {
            panic!("反馈通知应生成为卡片");
        };
        assert_eq!(card["header"]["title"]["content"], "收到新的反馈 #5313");
        assert_eq!(card["body"]["elements"][0]["content"], "学号：20260001");
        assert_eq!(
            card["body"]["elements"][1]["content"],
            "**描述**\n第一行\n第二行\n\n（含有图片）"
        );
        let elements = card["body"]["elements"].as_array().unwrap();
        assert_eq!(elements.len(), 3);
        assert_eq!(elements[2]["text"]["content"], "查看最新详情");
        assert_eq!(
            elements[2]["behaviors"][0]["value"],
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
    fn feedback_without_image_only_shows_description_and_detail_link() -> anyhow::Result<()> {
        let body = feedback_content(5313, Ok(Some(workbench_feedback(None)?)))?;
        let MessageContent::Card(card) = body else {
            panic!("反馈通知应生成为卡片");
        };
        assert_eq!(
            card["body"]["elements"][1]["content"],
            "**描述**\n第一行\n第二行"
        );
        assert_eq!(
            card["body"]["elements"][2]["text"]["content"],
            "查看最新详情"
        );
        Ok(())
    }

    #[test]
    fn workbench_failure_generates_alert_with_detail_button() -> anyhow::Result<()> {
        for (detail, expected_reason) in [
            (Ok(None), "工作台未找到这条反馈。"),
            (
                Err(anyhow::anyhow!("模拟工作台连接失败")),
                "无法读取工作台反馈详情，请检查机器人日志。",
            ),
        ] {
            let MessageContent::Card(card) = feedback_content(5313, detail)? else {
                panic!("查询失败应生成为告警卡片");
            };
            assert_eq!(card["header"]["template"], "red");
            assert_eq!(
                card["header"]["title"]["content"],
                "反馈 #5313 · 工作台查询失败"
            );
            assert_eq!(card["body"]["elements"][0]["content"], expected_reason);
            assert_eq!(
                card["body"]["elements"][2]["behaviors"][0]["value"],
                serde_json::json!({"action": "feedback_detail", "feedback_id": 5313})
            );
        }
        Ok(())
    }

    #[test]
    fn invalid_feedback_is_not_treated_as_plain_text() {
        for payload in [
            serde_json::json!({"desc": "缺少id"}),
            serde_json::json!({"id": "5313"}),
            serde_json::json!({"id": u64::from(u32::MAX) + 1, "desc": "id超出范围"}),
        ] {
            assert!(parse_feedback_id(&serde_json::to_vec(&payload).unwrap()).is_err());
        }
    }
}
