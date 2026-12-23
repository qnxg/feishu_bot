use serde_json::Value;

pub(crate) enum AlertLevel {
    Warning,
    Error,
}

pub(crate) fn alert_card(level: AlertLevel, title: &str, message: &str) -> anyhow::Result<Value> {
    let template = match level {
        AlertLevel::Warning => "yellow",
        AlertLevel::Error => "red",
    };

    let mut card: Value = serde_json::from_str(include_str!("../templates/alert.json"))?;

    card["header"]["template"] = serde_json::json!(template);
    card["header"]["title"]["content"] = serde_json::json!(title);
    card["body"]["elements"][0]["content"] = serde_json::json!(message);

    Ok(card)
}

pub(crate) fn feedback_failure_card(feedback_id: u32, reason: &str) -> anyhow::Result<Value> {
    let mut card = alert_card(
        AlertLevel::Error,
        &format!("反馈 #{feedback_id} · 工作台查询失败"),
        &format!("转发 RabbitMQ 反馈通知时，{reason}"),
    )?;

    let elements = card
        .pointer_mut("/body/elements")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| anyhow::anyhow!("警告卡模板缺少正文元素"))?;

    elements.push(serde_json::json!({
        "tag": "markdown",
        "content": "可稍后点击「查看最新详情」重新查询。"
    }));
    elements.push(serde_json::json!({
        "tag": "button",
        "text": {"tag": "plain_text", "content": "查看最新详情"},
        "behaviors": [{
            "type": "callback",
            "value": {"action": "feedback_detail", "feedback_id": feedback_id}
        }]
    }));
    Ok(card)
}

pub(crate) fn feedback_lookup_warning_card(
    feedback_id: u32,
    reason: &str,
) -> anyhow::Result<Value> {
    let mut card = alert_card(
        AlertLevel::Error,
        &format!("反馈 #{feedback_id} · 查询失败"),
        reason,
    )?;

    let elements = card
        .pointer_mut("/body/elements")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| anyhow::anyhow!("警告卡模板缺少正文元素"))?;

    // 添加重试按钮
    elements.push(serde_json::json!(
        {
            "tag": "button",
            "text": {
                "tag": "plain_text",
                "content": "重试"
            },
            "behaviors": [{
                "type": "callback",
                "value": {
                    "action": "feedback_detail",
                    "feedback_id": feedback_id,
                    "retry": true
                }
            }]
        }
    ));

    Ok(card)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alert_card_uses_level_color_and_has_no_buttons() -> anyhow::Result<()> {
        for (level, color) in [(AlertLevel::Warning, "yellow"), (AlertLevel::Error, "red")] {
            let card = alert_card(level, "标题", "正文")?;
            assert_eq!(card["header"]["template"], color);
            assert_eq!(card["header"]["title"]["content"], "标题");
            assert_eq!(
                card["body"]["elements"],
                serde_json::json!([{"tag": "markdown", "content": "正文"}])
            );
        }
        Ok(())
    }
}
