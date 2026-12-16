use serde_json::Value;

// 生成队列反馈通知卡片
pub fn feedback_notification_card(
    feedback_id: u32,
    stu_id: Option<&str>,
    description: &str,
    has_image: bool,
) -> anyhow::Result<Value> {
    let mut card = notification_card_with_detail_button(feedback_id)?;
    card["header"]["title"]["content"] = serde_json::json!(format!("收到新的反馈 #{feedback_id}"));
    card["body"]["elements"][0]["content"] =
        serde_json::json!(format!("学号：{}", stu_id.unwrap_or("未提供")));
    let mut content = format!("**描述**\n{description}");
    if has_image {
        content.push_str("\n\n（含有图片）");
    }
    card["body"]["elements"][1]["content"] = serde_json::json!(content);
    Ok(card)
}

pub(super) fn feedback_failure_card(feedback_id: u32, reason: &str) -> anyhow::Result<Value> {
    let mut card = notification_card_with_detail_button(feedback_id)?;
    card["header"]["template"] = serde_json::json!("red");
    card["header"]["title"]["content"] =
        serde_json::json!(format!("反馈 #{feedback_id} · 工作台查询失败"));
    card["body"]["elements"][0]["content"] = serde_json::json!(reason);
    card["body"]["elements"][1]["content"] =
        serde_json::json!("可稍后点击「查看最新详情」重新查询。");
    Ok(card)
}

fn notification_card_with_detail_button(feedback_id: u32) -> anyhow::Result<Value> {
    let mut card: Value = serde_json::from_str(include_str!("cards/feedback_notification.json"))?;
    card["body"]["elements"][2]["behaviors"] = serde_json::json!([
        {
            "type": "callback",
            "value": {
                "action": "feedback_detail",
                "feedback_id": feedback_id
            }
        }
    ]);
    Ok(card)
}
