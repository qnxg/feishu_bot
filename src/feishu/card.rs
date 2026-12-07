// 卡片按钮携带的动作
#[derive(serde::Deserialize, Debug)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum CardAction {
    FeedbackList {
        status: u32,
        page: u32,
        page_size: u32,
    },
    FeedbackImage {
        feedback_id: u32,
    },
    FeedbackDetail {
        feedback_id: u32,
    },
}

impl CardAction {
    pub fn name(&self) -> &'static str {
        match self {
            Self::FeedbackList { .. } => "查询反馈列表",
            Self::FeedbackImage { .. } => "查看反馈图片",
            Self::FeedbackDetail { .. } => "刷新反馈详情",
        }
    }
}

// 收到的卡片交互
pub struct IncomingCardAction {
    pub message_id: String,     // 被点击的卡片id
    pub chat_id: String,        // 所在群
    pub sender_open_id: String, // 点击人
    pub action: CardAction,     // 解析好的动作
    pub event_id: String,       // 本次点击事件的id
}

pub fn text_card(title: &str, content: &str) -> anyhow::Result<serde_json::Value> {
    // 获取json
    let mut card: serde_json::Value = serde_json::from_str(include_str!("cards/text.json"))?;

    // 修改标题和正文
    card["header"]["title"]["content"] = serde_json::json!(title);
    card["body"]["elements"][0]["content"] = serde_json::json!(content);

    Ok(card)
}

// 生成反馈列表卡片
pub fn feedback_list_card(
    feedbacks: &crate::yqwork::models::FeedbackPage,
    status: u32,
    page: u32,
    page_size: u32,
) -> anyhow::Result<serde_json::Value> {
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

    let mut card: serde_json::Value =
        serde_json::from_str(include_str!("cards/feedback_list.json"))?;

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

// 生成队列反馈通知卡片
pub fn feedback_notification_card(
    feedback_id: u32,
    stu_id: Option<&str>,
    description: &str,
    has_image: bool,
) -> anyhow::Result<serde_json::Value> {
    let mut card: serde_json::Value =
        serde_json::from_str(include_str!("cards/feedback_notification.json"))?;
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

// 生成单条反馈卡片
pub fn feedback_detail_card(
    feedback: &crate::yqwork::models::FeedbackDetail,
    replies: &[crate::yqwork::models::FeedbackReply],
) -> anyhow::Result<serde_json::Value> {
    let mut card: serde_json::Value =
        serde_json::from_str(include_str!("cards/feedback_detail.json"))?;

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
    yqwork_client: &crate::yqwork::client::YqworkClient,
    status: u32,
    page: u32,
    page_size: u32,
) -> anyhow::Result<serde_json::Value> {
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
        }
        else {
            current_page = valid_page;
        }
    }
}

// 解析各个卡片行为
pub async fn handle_card_action(
    incoming_action: &IncomingCardAction,
    feishu_client: &mut super::client::FeishuClient,
    yqwork_client: &crate::yqwork::client::YqworkClient,
    storage: &crate::storage::Storage,
) -> anyhow::Result<()> {
    match &incoming_action.action {
        CardAction::FeedbackList {
            status,
            page,
            page_size,
        } => {
            // 记录反馈查询耗时
            let started = std::time::Instant::now();
            let card = load_feedback_list_card(
                yqwork_client,
                *status,
                *page,
                *page_size,
            )
            .await?;
            tracing::debug!(
                status = *status,
                requests_page = *page,
                elapsed_ms = started.elapsed().as_millis() as u64,
                "反馈列表卡片更新完成"
            );

            // 记录卡片更新耗时
            let update_started = std::time::Instant::now();
            feishu_client
                .update_card(&incoming_action.message_id, &card)
                .await?;
            tracing::debug!(
                message_id = %incoming_action.message_id,
                elapsed_ms = update_started.elapsed().as_millis() as u64,
                "反馈列表卡片加载完成"
            );
        }

        CardAction::FeedbackDetail { feedback_id } => {
            let feedback = yqwork_client
                .get_feedback_detail(*feedback_id)
                .await?
                .ok_or_else(|| anyhow::anyhow!("未找到该反馈"))?;
            let replies = yqwork_client.get_feedback_replies(feedback.id).await?;
            let card = feedback_detail_card(&feedback, &replies)?;

            feishu_client
                .update_card(&incoming_action.message_id, &card)
                .await?;
        }

        CardAction::FeedbackImage { feedback_id } => {
            let feedback = yqwork_client
                .get_feedback_detail(*feedback_id)
                .await?
                .ok_or_else(|| anyhow::anyhow!("未找到该反馈"))?;
            let content = super::image::feedback_image_content(feishu_client, &feedback).await?;

            let receipt = feishu_client
                .reply_message(&incoming_action.message_id, &content)
                .await?;

            // 存储消息和反馈的关联
            if matches!(&content, super::message::MessageContent::Image { .. }) {
                storage
                    .save_feedback_message(
                        &incoming_action.chat_id,
                        &receipt.message_id,
                        feedback.id,
                    )
                    .await?;
            }
        }
    }
    Ok(())
}

