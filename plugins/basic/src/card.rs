use serde_json::Value;

pub fn text_card(title: &str, content: &str) -> anyhow::Result<Value> {
    // 获取json
    let mut card: Value = serde_json::from_str(include_str!("cards/text.json"))?;

    // 修改标题和正文
    card["header"]["title"]["content"] = serde_json::json!(title);
    card["body"]["elements"][0]["content"] = serde_json::json!(content);

    Ok(card)
}
