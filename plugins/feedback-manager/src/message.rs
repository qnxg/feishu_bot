use bot_core::feishu::client::FeishuClient;
use bot_core::feishu::message::MessageContent;
use bot_yqwork::{FeedbackDetail, FeedbackReply};
use serde::Deserialize;

use crate::card;

#[derive(Deserialize)]
struct FeedbackNotification {
    id: u32,
}

pub(super) fn parse_feedback_id(data: &[u8]) -> anyhow::Result<u32> {
    let feedback: FeedbackNotification = serde_json::from_slice(data)?;
    Ok(feedback.id)
}

// 取详情失败时发送明确的告警卡片
pub(super) async fn feedback_content(
    feedback_id: u32,
    detail: anyhow::Result<Option<FeedbackDetail>>,
    replies: impl Future<Output = anyhow::Result<Vec<FeedbackReply>>>,
    feishu_client: &mut FeishuClient,
) -> anyhow::Result<MessageContent> {
    let card = match detail {
        Ok(Some(feedback)) if feedback.id == feedback_id => {
            // 只有反馈编号匹配时才执行回复查询。
            match replies.await {
                Ok(replies) => {
                    let mut card =
                        card::feedback_detail_card(&feedback, &replies, feishu_client).await?;
                    // 仅首次推送使用通知标题，后续刷新显示当前状态。
                    card["header"]["title"]["content"] =
                        serde_json::json!(format!("收到新的反馈 #{feedback_id}"));
                    Ok(card)
                }
                Err(error) => {
                    tracing::error!(feedback_id, error = %format_args!("{error:#}"), "读取工作台回复记录失败");
                    card::feedback_failure_card(
                        feedback_id,
                        "已获取反馈详情，但从工作台获取回复记录失败，请检查机器人日志。",
                    )
                }
            }
        }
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
            card::feedback_failure_card(feedback_id, "从工作台获取反馈详情失败，请检查机器人日志。")
        }
    }?;
    Ok(MessageContent::Card(card))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_id_only_and_legacy_queue_payloads() -> anyhow::Result<()> {
        assert_eq!(parse_feedback_id(br#"{"id":5313}"#)?, 5313);
        assert_eq!(
            parse_feedback_id(r#"{"id":5313,"desc":"旧队列描述"}"#.as_bytes())?,
            5313
        );
        Ok(())
    }

    fn test_client() -> anyhow::Result<FeishuClient> {
        FeishuClient::new(bot_core::config::FeishuConfig {
            app_id: "test-app".into(),
            app_secret: "test-secret".into(),
        })
    }

    fn workbench_feedback() -> anyhow::Result<FeedbackDetail> {
        Ok(serde_json::from_value(serde_json::json!({
            "id": 5313,
            "stuId": "20260001",
            "desc": "第一行\n第二行",
            "status": 0,
            "createdAt": "2026-12-16T12:00:00",
            "updatedAt": "2026-12-16T12:00:00"
        }))?)
    }

    #[tokio::test]
    async fn feedback_notification_uses_full_detail_with_replies() -> anyhow::Result<()> {
        let reply = serde_json::from_value(serde_json::json!({
            "id": 1, "typ": "reply", "msg": "模拟回复", "stuId": "test",
            "feedbackId": 5313, "createdAt": "2026-12-16T12:10:00"
        }))?;
        let body = feedback_content(
            5313,
            Ok(Some(workbench_feedback()?)),
            async { Ok(vec![reply]) },
            &mut test_client()?,
        )
        .await?;
        let MessageContent::Card(card) = body else {
            panic!("反馈通知应生成为卡片");
        };
        assert_eq!(card["header"]["title"]["content"], "收到新的反馈 #5313");
        let elements = &card["body"]["elements"];
        assert_eq!(elements[1]["content"], "**描述**\n第一行\n第二行");
        assert!(
            elements[3]["content"]
                .as_str()
                .unwrap()
                .contains("模拟回复")
        );
        assert_eq!(
            elements[0]["columns"][1]["elements"][0]["behaviors"][0]["value"],
            serde_json::json!({"action": "feedback_detail", "feedback_id": 5313})
        );
        assert_eq!(
            elements[4]["columns"][1]["elements"][0]["behaviors"][0]["value"],
            serde_json::json!({"action": "feedback_status_change", "feedback_id": 5313, "change": "确认"})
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

    #[tokio::test]
    async fn replies_failure_generates_alert() -> anyhow::Result<()> {
        let body = feedback_content(
            5313,
            Ok(Some(workbench_feedback()?)),
            async { anyhow::bail!("模拟回复查询失败") },
            &mut test_client()?,
        )
        .await?;
        let MessageContent::Card(card) = body else {
            panic!("查询失败应生成为告警卡片");
        };
        assert_eq!(card["header"]["template"], "red");
        assert_eq!(
            card["body"]["elements"][0]["content"],
            "转发 RabbitMQ 反馈通知时，已获取反馈详情，但从工作台获取回复记录失败，请检查机器人日志。"
        );
        Ok(())
    }

    #[tokio::test]
    async fn workbench_failure_generates_alert_with_detail_button() -> anyhow::Result<()> {
        let mut mismatch = workbench_feedback()?;
        mismatch.id = 42;
        for (detail, expected_reason) in [
            (Ok(None), "工作台未找到这条反馈。"),
            (Ok(Some(mismatch)), "工作台返回的反馈编号与通知不一致。"),
            (
                Err(anyhow::anyhow!("模拟工作台连接失败")),
                "从工作台获取反馈详情失败，请检查机器人日志。",
            ),
        ] {
            let MessageContent::Card(card) = feedback_content(
                5313,
                detail,
                async { panic!("详情无效时不应查询回复") },
                &mut test_client()?,
            )
            .await?
            else {
                panic!("查询失败应生成为告警卡片");
            };
            assert_eq!(card["header"]["template"], "red");
            assert_eq!(
                card["header"]["title"]["content"],
                "反馈 #5313 · 工作台查询失败"
            );
            assert_eq!(
                card["body"]["elements"][0]["content"],
                format!("转发 RabbitMQ 反馈通知时，{expected_reason}")
            );
            assert_eq!(
                card["body"]["elements"][2]["text"]["content"],
                "查看最新详情"
            );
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
