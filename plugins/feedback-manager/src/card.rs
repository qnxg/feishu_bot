use serde_json::Value;

use crate::yqwork::{
    client::YqworkClient,
    models::{FeedbackDetail, FeedbackPage, FeedbackReply},
};

// 生成反馈列表卡片
pub fn feedback_list_card(
    feedbacks: &FeedbackPage,
    status: u32,
    page: u32,
    page_size: u32,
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

    let mut content = String::new();
    if feedbacks.rows.is_empty() {
        content = "当前页没有反馈".to_string();
    } else {
        for feedback in &feedbacks.rows {
            content.push_str(&format!("#{}\n{}", feedback.id, feedback.desc));
            if feedback.img_url.is_some() {
                content.push_str("\n (含有图片)");
            }
            content.push_str("\n\n");
        }
    }

    // 标题
    card["header"]["title"]["content"] = serde_json::json!(format!("反馈列表 · {status_text}"));
    // 总条数说明
    card["body"]["elements"][1]["content"] =
        serde_json::json!(format!("共{}条反馈", feedbacks.count));
    // 页码
    card["body"]["elements"][4]["columns"][1]["elements"][0]["content"] =
        serde_json::json!(format!("第 {page}/{total_page} 页"));
    // 正文
    card["body"]["elements"][2]["content"] = serde_json::json!(content);

    // 切换状态时回到第一页
    for (index, target_status) in [0u32, 1, 3].into_iter().enumerate() {
        let button = &mut card["body"]["elements"][0]["columns"][index]["elements"][0];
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
    let next_button = &mut card["body"]["elements"][4]["columns"][2]["elements"][0];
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

    let previous_button = &mut card["body"]["elements"][4]["columns"][0]["elements"][0];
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

    Ok(card)
}

// 生成单条反馈卡片
pub fn feedback_detail_card(
    feedback: &FeedbackDetail,
    replies: &[FeedbackReply],
) -> anyhow::Result<Value> {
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

    // 反馈详情
    let mut info = format!(
        "学号：{}\n时间：{}",
        feedback.stu_id.as_deref().unwrap_or("未提供"),
        feedback.created_at.format("%Y-%m-%d %H:%M:%S")
    );
    if let Some(contact) = feedback.contact.as_deref() {
        info.push_str(&format!("\n联系方式：{contact}"));
    }
    card["body"]["elements"][0]["content"] = serde_json::json!(info);
    let mut description = format!("**描述**\n{}", feedback.desc);
    if feedback.img_url.is_some() {
        description.push_str("\n\n (含有图片)");
    }
    card["body"]["elements"][1]["content"] = serde_json::json!(description);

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
                "\n[回复]{}: {}",
                reply.created_at.format("%Y-%m-%d %H:%M:%S"),
                reply.msg.as_deref().unwrap_or("")
            )
            .as_str(),
        );
    }
    card["body"]["elements"][3]["content"] = serde_json::json!(reply_text);

    // 图片查看按钮
    let image_button = &mut card["body"]["elements"][4];
    image_button["disabled"] = serde_json::json!(feedback.img_url.is_none());
    image_button["text"]["content"] = serde_json::json!(if feedback.img_url.is_some() {
        "查看图片"
    } else {
        "（未提供图片）"
    });
    // 按钮行为
    image_button["behaviors"] = serde_json::json!([
        {
            "type": "callback",
            "value": {
                "action": "feedback_image",
                "feedback_id": feedback.id
            }
        }
    ]);

    // 刷新反馈详情
    card["body"]["elements"][5]["behaviors"] = serde_json::json!([
        {
            "type": "callback",
            "value": {
                "action": "feedback_detail",
                "feedback_id": feedback.id
            }
        }
    ]);

    Ok(card)
}

// 核对当下有效页码
pub async fn load_feedback_list_card(
    yqwork_client: &YqworkClient,
    status: u32,
    page: u32,
    page_size: u32,
) -> anyhow::Result<Value> {
    let mut current_page = page.max(1);

    loop {
        let feedbacks = yqwork_client
            .get_feedback_list(status, current_page, page_size)
            .await?;

        // 计算有效页码
        let total_pages = feedbacks.count.div_ceil(page_size).max(1);
        let valid_page = current_page.min(total_pages);

        if valid_page == current_page {
            return feedback_list_card(&feedbacks, status, current_page, page_size);
        } else {
            current_page = valid_page;
        }
    }
}
