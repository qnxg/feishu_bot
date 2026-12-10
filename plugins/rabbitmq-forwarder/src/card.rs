use serde_json::Value;

// 生成队列反馈通知卡片
pub fn feedback_notification_card(
    feedback_id: u32,
    stu_id: Option<&str>,
    description: &str,
    has_image: bool,
) -> anyhow::Result<Value> {
    let mut card: Value = serde_json::from_str(include_str!("cards/feedback_notification.json"))?;
    card["header"]["title"]["content"] = serde_json::json!(format!("收到新的反馈 #{feedback_id}"));
    card["body"]["elements"][0]["content"] =
        serde_json::json!(format!("学号：{}", stu_id.unwrap_or("未提供")));
    let mut content = format!("**描述**\n{description}");
    if has_image {
        content.push_str("\n\n（含有图片）");
    }
    card["body"]["elements"][1]["content"] = serde_json::json!(content);

    let image_button = &mut card["body"]["elements"][2];
    image_button["disabled"] = serde_json::json!(!has_image);
    image_button["text"]["content"] = serde_json::json!(if has_image {
        "查看图片"
    } else {
        "（未提供图片）"
    });
    image_button["behaviors"] = serde_json::json!([
        {
            "type": "callback",
            "value": {
                "action": "feedback_image",
                "feedback_id": feedback_id
            }
        }
    ]);
    card["body"]["elements"][3]["behaviors"] = serde_json::json!([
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
