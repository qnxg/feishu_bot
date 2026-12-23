use super::alert::feedback_lookup_warning_card;
use crate::image::feedback_image_key;
use bot_core::feishu::client::FeishuClient;
use bot_yqwork::{FeedbackDetail, FeedbackReply, YqworkClient};
use serde_json::Value;

pub(crate) struct FeedbackDetailLookup {
    pub card: Value,
    pub feedback_id: Option<u32>,
}

pub(crate) async fn load_feedback_detail_card(
    yqwork: &YqworkClient,
    feishu_client: &mut FeishuClient,
    feedback_id: u32,
) -> anyhow::Result<FeedbackDetailLookup> {
    let result = async {
        let Some(feedback) = yqwork.get_feedback_detail(feedback_id).await? else {
            return Ok(None);
        };
        let replies = yqwork.get_feedback_replies(feedback.id).await?;
        Ok::<_, anyhow::Error>(Some((feedback, replies)))
    }
    .await;

    let reason = match result {
        Ok(Some((feedback, replies))) => {
            return Ok(FeedbackDetailLookup {
                card: feedback_detail_card(&feedback, &replies, feishu_client).await?,
                feedback_id: Some(feedback.id),
            });
        }
        Ok(None) => "未找到该反馈。",
        Err(error) => {
            tracing::warn!(feedback_id, error = %error, "工作台反馈详情查询失败");
            "暂时无法从工作台获取反馈详情，请稍后重试。"
        }
    };

    Ok(FeedbackDetailLookup {
        card: feedback_lookup_warning_card(feedback_id, reason)?,
        feedback_id: None,
    })
}

// 生成单条反馈卡片
pub async fn feedback_detail_card(
    feedback: &FeedbackDetail,
    replies: &[FeedbackReply],
    feishu_client: &mut FeishuClient,
) -> anyhow::Result<Value> {
    let image_key = match feedback_image_key(feishu_client, feedback).await {
        Ok(key) => key,
        Err(error) => {
            tracing::warn!(error = %error, "反馈详情卡片图片获取失败");
            None
        }
    };

    let mut card: Value = serde_json::from_str(include_str!("../templates/feedback_detail.json"))?;

    let status_text = match feedback.status {
        0 => "待确认",
        1 => "已确认等待处理",
        2 => "正在处理",
        3 => "已关闭",
        _ => anyhow::bail!("查询了错误的反馈状态"),
    };

    // 标题
    card["header"]["title"]["content"] =
        serde_json::json!(format!("反馈#{} · {}", feedback.id, status_text));

    // 获取元素列表
    let elements = card
        .pointer_mut("/body/elements")
        .and_then(Value::as_array_mut)
        .filter(|elements| elements.len() >= 5)
        .ok_or_else(|| anyhow::anyhow!("详情卡模板缺少正文元素"))?;

    // 反馈详情
    let mut info = format!(
        "学号：{}\n时间：{}",
        feedback.stu_id.as_deref().unwrap_or("未提供"),
        feedback.created_at.format("%Y-%m-%d %H:%M:%S")
    );
    if let Some(contact) = feedback.contact.as_deref() {
        info.push_str(&format!("\n联系方式：{contact}"));
    }
    elements[0]["columns"][0]["elements"][0]["content"] = serde_json::json!(info);
    let mut description = format!("**描述**\n{}", feedback.desc);
    if feedback.img_url.is_some() {
        description.push_str("\n\n (含有图片)");
    }
    elements[1]["content"] = serde_json::json!(description);

    // 回复记录
    let mut reply_text = String::from("**回复记录**");
    if replies.is_empty() {
        reply_text.push_str("\n暂无回复");
    }
    let mut ordered_replies: Vec<_> = replies.iter().collect();
    ordered_replies.sort_by_key(|reply| (reply.created_at, reply.id));
    for reply in &ordered_replies {
        reply_text.push_str(
            format!(
                "\n\n[回复]{}: {}",
                reply.created_at.format("%Y-%m-%d %H:%M:%S"),
                reply.msg.as_deref().unwrap_or("")
            )
            .as_str(),
        );
    }
    elements[3]["content"] = serde_json::json!(reply_text);

    // 刷新反馈详情
    let refresh = &mut elements[0]["columns"][1]["elements"][0];
    refresh["behaviors"] = serde_json::json!([
        {
            "type": "callback",
            "value": {
                "action": "feedback_detail",
                "feedback_id": feedback.id
            }
        }
    ]);

    let actions = &mut elements[4]["columns"];

    // 回复按钮（注意这里的回调绑定的是feedback_reply_open）
    let reply_button = &mut actions[0]["elements"][0];
    reply_button["behaviors"] = serde_json::json!([{
        "type": "callback",
        "value": {
            "action": "feedback_reply_open",
            "feedback_id": feedback.id
        }
    }]);

    // 确认和解决共用状态变更回调。
    for (index, change, enabled) in [
        (1, "确认", feedback.status == 0),
        (2, "解决", matches!(feedback.status, 0..=2)),
    ] {
        let button = &mut actions[index]["elements"][0];
        button["disabled"] = serde_json::json!(!enabled);
        button["behaviors"] = serde_json::json!([{
            "type": "callback",
            "value": {
                "action": "feedback_status_change",
                "change": change,
                "feedback_id": feedback.id
            }
        }]);
    }

    if let Some(key) = image_key {
        elements.insert(
            2,
            serde_json::json!({
                "tag": "column_set",
                "flex_mode": "none",
                "columns": [{
                    "tag": "column",
                    "width": "240px",
                    "elements": [{
                        "tag": "img",
                        "img_key": key,
                        "alt": { "tag": "plain_text", "content": "反馈附图" },
                        "scale_type": "fit_horizontal",
                        "preview": true
                    }]
                }]
            }),
        );
    }

    Ok(card)
}

// 将已有详情卡片底部的操作栏替换为回复表单
pub(crate) fn show_feedback_reply_form(card: &mut Value, feedback_id: u32) -> anyhow::Result<()> {
    // 获取操作栏，方便后续替换输入框
    let actions = card
        .pointer_mut("/body/elements")
        .and_then(Value::as_array_mut)
        .and_then(|elements| elements.last_mut())
        .ok_or_else(|| anyhow::anyhow!("详情卡缺少操作栏"))?;

    let mut reply_form: Value =
        serde_json::from_str(include_str!("../templates/feedback_reply_form.json"))?;

    // 取消仅重新加载详情，只有发送按钮进入写入处理器。
    let buttons = &mut reply_form["elements"][1]["columns"];
    for (index, action) in [(0, "feedback_reply_submit"), (1, "feedback_detail")] {
        buttons[index]["elements"][0]["behaviors"] = serde_json::json!([{
            "type": "callback",
            "value": {"action": action, "feedback_id": feedback_id}
        }]);
    }

    *actions = reply_form;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn failed_detail_lookup_offers_retry_for_the_same_feedback() -> anyhow::Result<()> {
        // 使用无法解析的 URL，让请求在连接前失败。
        let yqwork = YqworkClient::new(bot_yqwork::YqworkConfig {
            base_url: "http://[".into(),
            user_id: 1,
            jwt_secret: "test-secret".into(),
        })?;
        let mut feishu = FeishuClient::new(bot_core::config::FeishuConfig {
            app_id: "test-app".into(),
            app_secret: "test-secret".into(),
        })?;

        let lookup = load_feedback_detail_card(&yqwork, &mut feishu, 42).await?;

        assert_eq!(lookup.feedback_id, None);
        assert_eq!(
            lookup.card["header"]["title"]["content"],
            "反馈 #42 · 查询失败"
        );
        let button = &lookup.card["body"]["elements"][1];
        assert_eq!(button["text"]["content"], "重试");
        assert_eq!(
            button["behaviors"][0]["value"],
            serde_json::json!({"action": "feedback_detail", "feedback_id": 42, "retry": true})
        );
        Ok(())
    }

    #[tokio::test]
    async fn detail_card_layout_and_actions_without_an_image() -> anyhow::Result<()> {
        let mut client = FeishuClient::new(bot_core::config::FeishuConfig {
            app_id: "test-app".into(),
            app_secret: "test-secret".into(),
        })?;

        // 非法 URL 会在构建请求时失败，无需网络
        for (status, img_url, confirm_disabled, resolve_disabled) in [
            (0, None, false, false),
            (1, None, true, false),
            (2, None, true, false),
            (3, Some("http://["), true, true),
        ] {
            let feedback = serde_json::from_value(serde_json::json!({
                "id": 42,
                "desc": "反馈详情",
                "imgUrl": img_url,
                "createdAt": "2026-12-16T12:00:00",
                "updatedAt": "2026-12-16T12:00:00",
                "status": status
            }))?;
            let card = feedback_detail_card(&feedback, &[], &mut client).await?;
            let elements = card["body"]["elements"].as_array().unwrap();
            assert_eq!(elements.len(), 5);
            assert!(
                elements[1]["content"]
                    .as_str()
                    .unwrap()
                    .contains("反馈详情")
            );
            let info = &elements[0]["columns"];
            assert!(
                info[0]["elements"][0]["content"]
                    .as_str()
                    .unwrap()
                    .contains("2026-12-16 12:00:00")
            );
            let refresh = &info[1]["elements"][0];
            assert_eq!(refresh["text"]["content"], "刷新");
            assert_eq!(
                refresh["behaviors"][0]["value"],
                serde_json::json!({"action": "feedback_detail", "feedback_id": 42})
            );

            let actions = &elements[4]["columns"];
            let reply = &actions[0]["elements"][0];
            assert_eq!(reply["text"]["content"], "回复");
            assert!(reply.get("disabled").is_none());
            assert_eq!(reply["behaviors"][0]["type"], "callback");
            assert_eq!(
                reply["behaviors"][0]["value"],
                serde_json::json!({
                    "action": "feedback_reply_open",
                    "feedback_id": 42
                })
            );
            let confirm = &actions[1]["elements"][0];
            let resolve = &actions[2]["elements"][0];
            assert!(resolve["confirm"].is_object());
            for (button, change, disabled) in [
                (confirm, "确认", confirm_disabled),
                (resolve, "解决", resolve_disabled),
            ] {
                assert_eq!(button["text"]["content"], change);
                assert_eq!(button["disabled"], disabled);
                assert_eq!(
                    button["behaviors"][0]["value"],
                    serde_json::json!({"action": "feedback_status_change", "feedback_id": 42, "change": change})
                );
            }
        }
        Ok(())
    }
}
