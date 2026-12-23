use serde_json::Value;

const FAST_REPLY_PAGE_SIZE: usize = 5;
const FAST_REPLY_SUMMARY_LENGTH: usize = 40;

pub(crate) fn fast_reply_list_card(
    replies: &[(String, String)],
    page: usize,
) -> anyhow::Result<Value> {
    let mut card: Value = serde_json::from_str(include_str!("../templates/fast_reply_list.json"))?;

    let total_page = replies.len().div_ceil(FAST_REPLY_PAGE_SIZE).max(1);
    let page = page.clamp(1, total_page);

    let start = (page - 1) * FAST_REPLY_PAGE_SIZE;
    let end = (start + FAST_REPLY_PAGE_SIZE).min(replies.len());

    let current_replies = &replies[start..end];

    let mut entries = Vec::new();

    if current_replies.is_empty() {
        entries.push(serde_json::json!({
            "tag": "markdown",
            "content": "当前没有任何快捷回复"
        }));
    }
    for (index, (id, content)) in current_replies.iter().enumerate() {
        if index > 0 {
            entries.push(serde_json::json!({"tag": "hr"}));
        }

        let mut summary = content.split_whitespace().collect::<Vec<_>>().join(" ");

        if let Some((end, _)) = summary.char_indices().nth(FAST_REPLY_SUMMARY_LENGTH) {
            summary.truncate(end);
            summary.push('…');
        }

        entries.push(serde_json::json!({
            "tag": "column_set",
            "horizontal_spacing": "small",
            "columns": [
                {
                    "tag": "column",
                    "width": "weighted",
                    "weight": 1,
                    "elements": [
                        {"tag": "markdown", "content": format!("**#{id}**")},
                        {"tag": "div", "text": {"tag": "plain_text", "content": summary}}
                    ]
                },
                {
                    "tag": "column",
                    "width": "auto",
                    "elements": [{
                        "tag": "button",
                        "text": {"tag": "plain_text", "content": "详情"},
                        "type": "default",
                        "behaviors": [{
                            "type": "callback",
                            "value": {"action": "fast_reply_detail", "id": id}
                        }]
                    }]
                }
            ]
        }));
    }

    card["header"]["title"]["content"] = serde_json::json!("快捷回复列表");
    let elements = card["body"]["elements"]
        .as_array_mut()
        .ok_or_else(|| anyhow::anyhow!("快捷回复列表模板缺少正文元素"))?;
    let [_, pagination] = elements.as_mut_slice() else {
        anyhow::bail!("快捷回复列表模板应包含分割线和分页栏");
    };
    let columns = &mut pagination["columns"];
    columns[1]["elements"][0]["content"] = serde_json::json!(format!(
        "第 {page}/{total_page} 页 · 共 {} 条",
        replies.len()
    ));
    for (index, target_page) in [(0, (page - 1).max(1)), (2, (page + 1).min(total_page))] {
        let button = &mut columns[index]["elements"][0];
        button["disabled"] = serde_json::json!(target_page == page);
        button["behaviors"] = serde_json::json!([{
            "type": "callback",
            "value": {"action": "fast_reply_list", "page": target_page}
        }]);
    }

    elements.splice(0..0, entries);
    Ok(card)
}

pub(crate) fn fast_reply_detail_card(id: &str, content: &str) -> anyhow::Result<Value> {
    let mut card: Value =
        serde_json::from_str(include_str!("../templates/fast_reply_detail.json"))?;
    card["header"]["title"]["content"] = serde_json::json!(format!("快捷回复 · #{id}"));
    let elements = &mut card["body"]["elements"];
    elements[0]["text"]["content"] = serde_json::json!(content);
    bind_fast_reply_buttons(&mut elements[2], id, "fast_reply_edit");
    Ok(card)
}

pub(crate) fn fast_reply_edit_card(id: &str, content: &str) -> anyhow::Result<Value> {
    let mut card: Value =
        serde_json::from_str(include_str!("../templates/fast_reply_edit_form.json"))?;
    card["header"]["title"]["content"] = serde_json::json!(format!("修改快捷回复 · #{id}"));
    let form = &mut card["body"]["elements"][0]["elements"];
    form[0]["default_value"] = serde_json::json!(content);
    bind_fast_reply_buttons(&mut form[1], id, "fast_reply_save");
    Ok(card)
}

// 详情页的刷新和表单的取消都重新查询正文，原地更新卡片。
fn bind_fast_reply_buttons(row: &mut Value, id: &str, primary_action: &str) {
    let columns = &mut row["columns"];
    columns[0]["elements"][0]["behaviors"] = serde_json::json!([{
        "type": "callback", "value": {"action": primary_action, "id": id}
    }]);
    columns[1]["elements"][0]["behaviors"] = serde_json::json!([{
        "type": "callback", "value": {"action": "fast_reply_detail", "id": id, "refresh": true}
    }]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_list_disables_both_buttons() -> anyhow::Result<()> {
        let card = fast_reply_list_card(&[], 0)?;
        let elements = &card["body"]["elements"];
        assert_eq!(elements[0]["content"], "当前没有任何快捷回复");
        let columns = &elements[2]["columns"];
        assert_eq!(columns[1]["elements"][0]["content"], "第 1/1 页 · 共 0 条");
        for index in [0, 2] {
            assert_eq!(columns[index]["elements"][0]["disabled"], true);
        }
        Ok(())
    }

    #[test]
    fn list_renders_summaries_and_clamps_page() -> anyhow::Result<()> {
        let mut replies = vec![("验证码".to_string(), "第一行\n 第二行".to_string()); 5];
        replies.push(("课表".to_string(), "长".repeat(41)));

        let first = fast_reply_list_card(&replies, 1)?;
        let elements = &first["body"]["elements"];
        assert_eq!(
            elements[0]["columns"][0]["elements"][1]["text"]["content"],
            "第一行 第二行"
        );
        assert_eq!(elements[1]["tag"], "hr");
        let next = &elements[10]["columns"][2]["elements"][0];
        assert_eq!(next["disabled"], false);
        assert_eq!(
            next["behaviors"][0]["value"],
            serde_json::json!({"action":"fast_reply_list","page":2})
        );

        let last = fast_reply_list_card(&replies, 99)?;
        let elements = &last["body"]["elements"];
        let row = &elements[0]["columns"];
        assert_eq!(row[0]["elements"][0]["content"], "**#课表**");
        assert_eq!(
            row[0]["elements"][1]["text"]["content"],
            format!("{}…", "长".repeat(40))
        );
        assert_eq!(
            row[1]["elements"][0]["behaviors"][0]["value"],
            serde_json::json!({"action":"fast_reply_detail","id":"课表"})
        );
        let columns = &elements[2]["columns"];
        assert_eq!(
            columns[0]["elements"][0]["behaviors"][0]["value"]["page"],
            1
        );
        assert_eq!(columns[1]["elements"][0]["content"], "第 2/2 页 · 共 6 条");
        assert_eq!(columns[2]["elements"][0]["disabled"], true);
        Ok(())
    }
}
