use bot_yqwork::{FeedbackPage, YqworkClient};
use serde_json::Value;

const FEEDBACK_SUMMARY_LENGTH: usize = 64;

// 生成反馈列表卡片
pub fn feedback_list_card(
    feedbacks: &FeedbackPage,
    status: u32,
    page: u32,
    page_size: u32,
    status_counts: [Option<u32>; 2],
) -> anyhow::Result<Value> {
    let status_text = match status {
        0 => "待确认",
        1 => "已确认等待处理",
        2 => "正在处理",
        3 => "已关闭",
        _ => anyhow::bail!("查询了错误的反馈状态"),
    };

    if page_size == 0 {
        anyhow::bail!("每页反馈数不能为0");
    }
    let total_page = feedbacks.count.div_ceil(page_size).max(1);

    let mut card: Value = serde_json::from_str(include_str!("../templates/feedback_list.json"))?;

    let mut entries = Vec::new();
    if feedbacks.rows.is_empty() {
        entries.push(serde_json::json!({"tag": "markdown", "content": "当前页没有反馈"}));
    } else {
        for (index, feedback) in feedbacks.rows.iter().enumerate() {
            if index > 0 {
                entries.push(serde_json::json!({"tag": "hr"}));
            }

            let mut metadata = format!(
                "**#{}** · {}",
                feedback.id,
                feedback.created_at.format("%Y-%m-%d %H:%M")
            );
            if feedback.img_url.is_some() {
                metadata.push_str(" · 有图");
            }

            let mut text = vec![serde_json::json!({"tag": "markdown", "content": metadata})];
            let mut summary = feedback
                .desc
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            if let Some((end, _)) = summary.char_indices().nth(FEEDBACK_SUMMARY_LENGTH) {
                summary.truncate(end);
                summary.push('…');
            }
            if !summary.is_empty() {
                text.push(serde_json::json!({
                    "tag": "div",
                    "text": {"tag": "plain_text", "content": summary}
                }));
            }

            entries.push(serde_json::json!({
                "tag": "column_set",
                "horizontal_spacing": "small",
                "columns": [
                    {
                        "tag": "column",
                        "width": "weighted",
                        "weight": 1,
                        "elements": text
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
                                "value": {
                                    "action": "feedback_detail",
                                    "feedback_id": feedback.id,
                                    "from_list": true
                                }
                            }]
                        }]
                    }
                ]
            }));
        }
    }

    card["header"]["title"]["content"] = serde_json::json!(format!("反馈列表 · {status_text}"));
    let elements = card["body"]["elements"]
        .as_array_mut()
        .ok_or_else(|| anyhow::anyhow!("反馈列表卡片模板缺少正文元素"))?;
    let [filters, _, pagination] = elements.as_mut_slice() else {
        anyhow::bail!("反馈列表卡片模板缺少状态筛选或分页区域");
    };
    pagination["columns"][1]["elements"][0]["content"] = serde_json::json!(format!(
        "第 {page}/{total_page} 页 · 共 {} 条",
        feedbacks.count
    ));

    // 切换状态时回到第一页
    for (index, target_status) in [0u32, 1, 3].into_iter().enumerate() {
        let button = &mut filters["columns"][index]["elements"][0];
        if let Some(count) = status_counts.get(index).copied().flatten() {
            let label = button["text"]["content"].as_str().unwrap_or_default();
            button["text"]["content"] = serde_json::json!(format!("{label} {count}"));
        }
        button["behaviors"] = serde_json::json!([
            {
                "type": "callback",
                "value": {
                    "action": "feedback_list",
                    "status": target_status,
                    "page": 1,
                    "page_size": page_size
                }
            }
        ]);
        // 高亮并禁用当前状态
        button["type"] = serde_json::json!(if target_status == status {
            "primary"
        } else {
            "default"
        });
        button["disabled"] = serde_json::json!(target_status == status);
    }

    // 动态设置按钮参数
    let next_button = &mut pagination["columns"][2]["elements"][0];
    next_button["behaviors"] = serde_json::json!([
        {
            "type": "callback",
            "value": {
                "action": "feedback_list",
                "status": status,
                "page": page.saturating_add(1),
                "page_size": page_size
            }
        }
    ]);
    next_button["disabled"] = serde_json::json!(page >= total_page);

    let previous_button = &mut pagination["columns"][0]["elements"][0];
    previous_button["behaviors"] = serde_json::json!([
        {
            "type": "callback",
            "value": {
                "action": "feedback_list",
                "status": status,
                "page": page.saturating_sub(1).max(1),
                "page_size": page_size
            }
        }
    ]);
    previous_button["disabled"] = serde_json::json!(page <= 1);

    elements.splice(1..1, entries);
    Ok(card)
}

pub async fn load_feedback_list_card(
    yqwork_client: &YqworkClient,
    status: u32,
    page: u32,
    page_size: u32,
) -> anyhow::Result<Value> {
    if page_size == 0 {
        anyhow::bail!("每页反馈数不能为0");
    }

    // 当前页已经包含本状态的总数，其余状态只各取一条
    let (page_result, pending_confirmation, pending_processing) = tokio::join!(
        load_feedback_page(yqwork_client, status, page, page_size),
        load_other_status_count(yqwork_client, status, 0),
        load_other_status_count(yqwork_client, status, 1),
    );
    let (feedbacks, current_page) = page_result?;
    let mut counts = [pending_confirmation, pending_processing];
    if let Some(count) = counts.get_mut(status as usize) {
        *count = Some(feedbacks.count);
    }
    feedback_list_card(&feedbacks, status, current_page, page_size, counts)
}

async fn load_other_status_count(
    yqwork_client: &YqworkClient,
    current_status: u32,
    status: u32,
) -> Option<u32> {
    if current_status == status {
        return None;
    }
    match yqwork_client.get_feedback_list(status, 1, 1).await {
        Ok(feedbacks) => Some(feedbacks.count),
        Err(error) => {
            tracing::warn!(status, %error, "读取反馈状态数量失败");
            None
        }
    }
}

// 核对当下有效页码
async fn load_feedback_page(
    yqwork_client: &YqworkClient,
    status: u32,
    page: u32,
    page_size: u32,
) -> anyhow::Result<(FeedbackPage, u32)> {
    let mut current_page = page.max(1);

    loop {
        let feedbacks = yqwork_client
            .get_feedback_list(status, current_page, page_size)
            .await?;

        // 计算有效页码
        let total_pages = feedbacks.count.div_ceil(page_size).max(1);
        let valid_page = current_page.min(total_pages);

        if valid_page == current_page {
            return Ok((feedbacks, current_page));
        }
        current_page = valid_page;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feedback_list_renders_pending_counts_and_links_each_feedback() -> anyhow::Result<()> {
        let entry = |id, description: &str, created_at, image_url| {
            serde_json::json!({
                "id": id,
                "desc": description,
                "imgUrl": image_url,
                "createdAt": created_at,
                "updatedAt": "2026-12-15T18:00:00",
                "status": 3
            })
        };
        let long_description = "长".repeat(FEEDBACK_SUMMARY_LENGTH + 1);
        let page = serde_json::from_value(serde_json::json!({
            "count": 8,
            "rows": [
                entry(42, "第一条反馈\n第二行", "2026-12-15T12:00:00", None),
                entry(73, &long_description, "2026-12-15T13:30:00", Some("https://example.invalid/image.png"))
            ]
        }))?;
        let card = feedback_list_card(&page, 3, 2, 5, [Some(0), Some(12)])?;
        let elements = &card["body"]["elements"];
        let filters = &elements[0]["columns"];
        for (index, label) in ["待确认 0", "等待处理 12", "已关闭"]
            .into_iter()
            .enumerate()
        {
            assert_eq!(filters[index]["elements"][0]["text"]["content"], label);
        }
        for (index, id) in [(1, 42), (3, 73)] {
            let button = &elements[index]["columns"][1]["elements"][0];
            assert_eq!(button["text"]["content"], "详情");
            assert_eq!(
                button["behaviors"][0]["value"],
                serde_json::json!({"action": "feedback_detail", "feedback_id": id, "from_list": true})
            );
        }
        assert_eq!(elements[2]["tag"], "hr");
        let first = &elements[1]["columns"][0]["elements"];
        assert_eq!(first[0]["content"], "**#42** · 2026-12-15 12:00");
        assert_eq!(first[1]["text"]["content"], "第一条反馈 第二行");
        let second = &elements[3]["columns"][0]["elements"];
        assert_eq!(second[0]["content"], "**#73** · 2026-12-15 13:30 · 有图");
        assert_eq!(
            second[1]["text"]["content"],
            format!("{}…", "长".repeat(FEEDBACK_SUMMARY_LENGTH))
        );
        let pagination = &elements[5]["columns"];
        assert_eq!(
            pagination[1]["elements"][0]["content"],
            "第 2/2 页 · 共 8 条"
        );
        assert_eq!(pagination[2]["elements"][0]["disabled"], true);
        assert_eq!(
            pagination[0]["elements"][0]["behaviors"][0]["value"]["page"],
            1
        );
        Ok(())
    }
}
