use crate::image::feedback_image_key;
use bot_core::feishu::client::FeishuClient;
use bot_yqwork::{FeedbackDetail, FeedbackPage, FeedbackReply, YqworkClient};
use serde_json::Value;

pub(crate) enum AlertLevel {
    Warning,
    Error,
}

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

    let mut card: Value = serde_json::from_str(include_str!("cards/feedback_list.json"))?;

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

pub(crate) fn alert_card(level: AlertLevel, title: &str, message: &str) -> anyhow::Result<Value> {
    let template = match level {
        AlertLevel::Warning => "yellow",
        AlertLevel::Error => "red",
    };

    let mut card: Value = serde_json::from_str(include_str!("cards/alert.json"))?;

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

    let mut card: Value = serde_json::from_str(include_str!("cards/feedback_detail.json"))?;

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
        (2, "解决", matches!(feedback.status, 1 | 2)),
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
        serde_json::from_str(include_str!("cards/feedback_reply_form.json"))?;

    // 绑定按钮回调
    let submit_button = &mut reply_form["elements"][1];
    submit_button["behaviors"] = serde_json::json!([
        {
            "type": "callback",
            "value": {
                "action": "feedback_reply_submit",
                "feedback_id": feedback_id
            }
        }
    ]);

    // 修改卡片最后一个元素为输入框
    *actions = reply_form;

    // 复用刷新按钮作为取消按钮的行为
    let cancel_button = &mut card["body"]["elements"][0]["columns"][1]["elements"][0];
    cancel_button["text"]["content"] = serde_json::json!("取消");

    Ok(())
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
            (0, None, false, true),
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
