use std::sync::Arc;
use std::time::Instant;

use async_trait::async_trait;
use bot_core::interaction::{CardActionContext, CardActionHandler, CardActionRegistry};
use bot_core::message::MessageContent;
use serde::Deserialize;

use crate::service::FeedbackService;
use crate::{card, image};

#[derive(Deserialize)]
struct FeedbackDetailParams {
    feedback_id: u32,
    #[serde(default)]
    from_list: bool,
    #[serde(default)]
    retry: bool,
}

pub struct FeedbackDetailAction {
    service: Arc<FeedbackService>,
}

#[derive(Deserialize)]
struct FeedbackListParams {
    status: u32,
    page: u32,
    page_size: u32,
}

pub struct FeedbackListAction {
    service: Arc<FeedbackService>,
}

#[derive(Deserialize)]
struct FeedbackImageParams {
    feedback_id: u32,
}

pub struct FeedbackImageAction {
    service: Arc<FeedbackService>,
}

pub fn register_card_actions(
    registry: &mut CardActionRegistry,
    plugin_id: &'static str,
    service: Arc<FeedbackService>,
) -> anyhow::Result<()> {
    registry.register(
        plugin_id,
        Box::new(FeedbackDetailAction {
            service: Arc::clone(&service),
        }),
    )?;
    registry.register(
        plugin_id,
        Box::new(FeedbackListAction {
            service: Arc::clone(&service),
        }),
    )?;
    registry.register(plugin_id, Box::new(FeedbackImageAction { service }))?;

    Ok(())
}

#[async_trait]
impl CardActionHandler for FeedbackListAction {
    fn name(&self) -> &'static str {
        "feedback_list"
    }

    async fn handle(&self, ctx: &mut CardActionContext<'_>) -> anyhow::Result<()> {
        let params: FeedbackListParams = serde_json::from_value(ctx.event.value.clone())?;
        let started = Instant::now();
        let card = card::load_feedback_list_card(
            &self.service.yqwork,
            params.status,
            params.page,
            params.page_size,
        )
        .await?;
        tracing::debug!(
            status = params.status,
            requested_page = params.page,
            elapsed_ms = started.elapsed().as_millis() as u64,
            "反馈列表卡片加载完成"
        );

        let update_started = Instant::now();
        ctx.feishu_client
            .update_card(&ctx.event.message_id, &card)
            .await?;
        tracing::debug!(
            message_id = %ctx.event.message_id,
            elapsed_ms = update_started.elapsed().as_millis() as u64,
            "反馈列表卡片更新完成"
        );

        Ok(())
    }
}

#[async_trait]
impl CardActionHandler for FeedbackImageAction {
    fn name(&self) -> &'static str {
        "feedback_image"
    }

    async fn handle(&self, ctx: &mut CardActionContext<'_>) -> anyhow::Result<()> {
        let params: FeedbackImageParams = serde_json::from_value(ctx.event.value.clone())?;
        let feedback = self
            .service
            .yqwork
            .get_feedback_detail(params.feedback_id)
            .await?
            .ok_or_else(|| anyhow::anyhow!("未找到该反馈"))?;
        let content = image::feedback_image_content(ctx.feishu_client, &feedback).await?;
        let receipt = ctx
            .feishu_client
            .reply_message(&ctx.event.message_id, &content)
            .await?;

        // 只有成功发送的图片消息才保存反馈关联
        if matches!(&content, MessageContent::Image { .. }) {
            self.service
                .storage
                .save_feedback_message(&ctx.event.chat_id, &receipt.message_id, feedback.id)
                .await?;
        }

        Ok(())
    }
}

#[async_trait]
impl CardActionHandler for FeedbackDetailAction {
    fn name(&self) -> &'static str {
        "feedback_detail"
    }

    async fn handle(&self, ctx: &mut CardActionContext<'_>) -> anyhow::Result<()> {
        // 解析参数
        let params: FeedbackDetailParams = serde_json::from_value(ctx.event.value.clone())?;

        let lookup = card::load_feedback_detail_card(
            &self.service.yqwork,
            ctx.feishu_client,
            params.feedback_id,
        )
        .await?;

        // 从列表点开或首次查询失败时，用新卡片保留原消息。重试时直接更新失败卡片。
        let message_id = if params.from_list || (lookup.feedback_id.is_none() && !params.retry) {
            ctx.feishu_client
                .reply_message(&ctx.event.message_id, &MessageContent::Card(lookup.card))
                .await?
                .message_id
        } else {
            ctx.feishu_client
                .update_card(&ctx.event.message_id, &lookup.card)
                .await?;
            ctx.event.message_id.clone()
        };

        if let Some(id) = lookup.feedback_id {
            self.service
                .storage
                .save_feedback_message(&ctx.event.chat_id, &message_id, id)
                .await?;
        }

        Ok(())
    }
}
