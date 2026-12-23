mod fast_reply;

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

#[derive(Deserialize)]
struct FeedbackStatusChangeParams {
    feedback_id: u32,
    change: String,
}

pub struct FeedbackStatusChangeAction {
    service: Arc<FeedbackService>,
}

#[derive(Deserialize)]
struct FeedbackReplyParams {
    feedback_id: u32,
}

// 回复正文的表单参数
#[derive(Deserialize)]
struct FeedbackReplyForm {
    reply_content: String,
}

pub struct FeedbackReplyOpenAction {
    service: Arc<FeedbackService>,
}

pub struct FeedbackReplySubmitAction {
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

    registry.register(
        plugin_id,
        Box::new(FeedbackImageAction {
            service: Arc::clone(&service),
        }),
    )?;

    registry.register(
        plugin_id,
        Box::new(FeedbackReplyOpenAction {
            service: Arc::clone(&service),
        }),
    )?;

    registry.register(
        plugin_id,
        Box::new(FeedbackReplySubmitAction {
            service: Arc::clone(&service),
        }),
    )?;

    fast_reply::register(registry, plugin_id, &service.storage)?;
    registry.register(plugin_id, Box::new(FeedbackStatusChangeAction { service }))?;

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

#[async_trait]
impl CardActionHandler for FeedbackStatusChangeAction {
    fn name(&self) -> &'static str {
        "feedback_status_change"
    }

    async fn handle(&self, ctx: &mut CardActionContext<'_>) -> anyhow::Result<()> {
        let params: FeedbackStatusChangeParams = serde_json::from_value(ctx.event.value.clone())?;

        let updated_feedback = match self
            .service
            .yqwork
            .get_feedback_detail(params.feedback_id)
            .await
        {
            Ok(Some(feedback)) => {
                if feedback.status == 0 && &params.change == "确认" {
                    self.service
                        .yqwork
                        .update_feedback_status(params.feedback_id, 1)
                        .await?
                } else if matches!(feedback.status, 0..=2) && params.change == "解决" {
                    self.service
                        .yqwork
                        .update_feedback_status(params.feedback_id, 3)
                        .await?
                } else {
                    feedback
                }
            }
            Ok(None) => {
                let card =
                    card::feedback_lookup_warning_card(params.feedback_id, "无法查找到该反馈")?;
                let content = MessageContent::Card(card);

                ctx.feishu_client
                    .reply_message(ctx.event.message_id.as_ref(), &content)
                    .await?;

                return Ok(());
            }
            Err(error) => {
                tracing::warn!(error = %error, "查询反馈详情失败");

                let card = card::feedback_lookup_warning_card(
                    params.feedback_id,
                    "暂时无法从工作台获取反馈详情，请稍后重试",
                )?;
                let content = MessageContent::Card(card);

                ctx.feishu_client
                    .reply_message(ctx.event.message_id.as_ref(), &content)
                    .await?;

                return Ok(());
            }
        };

        let replies = self
            .service
            .yqwork
            .get_feedback_replies(params.feedback_id)
            .await?;

        let card =
            card::feedback_detail_card(&updated_feedback, &replies, ctx.feishu_client).await?;

        ctx.feishu_client
            .update_card(&ctx.event.message_id, &card)
            .await?;

        Ok(())
    }
}

#[async_trait]
impl CardActionHandler for FeedbackReplyOpenAction {
    fn name(&self) -> &'static str {
        "feedback_reply_open"
    }

    async fn handle(&self, ctx: &mut CardActionContext<'_>) -> anyhow::Result<()> {
        let params: FeedbackReplyParams = serde_json::from_value(ctx.event.value.clone())?;

        let mut lookup = card::load_feedback_detail_card(
            &self.service.yqwork,
            ctx.feishu_client,
            params.feedback_id,
        )
        .await?;

        // 将操作按钮修改为回复输入框
        if lookup.feedback_id.is_some() {
            card::show_feedback_reply_form(&mut lookup.card, params.feedback_id)?;
        }

        // 更新修改之后的卡片
        ctx.feishu_client
            .update_card(&ctx.event.message_id, &lookup.card)
            .await?;

        Ok(())
    }
}

#[async_trait]
impl CardActionHandler for FeedbackReplySubmitAction {
    fn name(&self) -> &'static str {
        "feedback_reply_submit"
    }

    async fn handle(&self, ctx: &mut CardActionContext<'_>) -> anyhow::Result<()> {
        let params: FeedbackReplyParams = serde_json::from_value(ctx.event.value.clone())?;

        // 解析表单数据
        let form_value = ctx
            .event
            .form_value
            .clone()
            .ok_or_else(|| anyhow::anyhow!("缺少回复表单数据"))?;

        // 反序列化回复正文
        let form: FeedbackReplyForm = serde_json::from_value(form_value)?;
        let content = form.reply_content.trim();

        // 处理空回复
        if content.is_empty() {
            let warning = card::alert_card(
                card::AlertLevel::Warning,
                &format!("反馈 #{} · 回复提醒", params.feedback_id),
                "回复内容不能为空，请重新输入",
            )?;

            let content = MessageContent::Card(warning);

            ctx.feishu_client
                .reply_message(&ctx.event.message_id, &content)
                .await?;

            return Ok(());
        }

        // 解析潜在的快捷回复
        let reply_content = match self.service.resolve_fast_reply_content(content).await? {
            Some(content) => content,
            None => {
                let warning = card::alert_card(
                    card::AlertLevel::Warning,
                    &format!("反馈 #{} · 回复提醒", params.feedback_id),
                    "未找到该快捷回复，请使用「回复列表」查看可用的快捷回复。",
                )?;

                let content = MessageContent::Card(warning);

                ctx.feishu_client
                    .reply_message(&ctx.event.message_id, &content)
                    .await?;

                return Ok(());
            }
        };

        let result = self
            .service
            .yqwork
            .add_feedback_reply(params.feedback_id, &reply_content)
            .await;
        if let Err(error) = result {
            tracing::error!(
                feedback_id = params.feedback_id,
                error = %error,
                "提交反馈回复失败"
            );

            let alert = card::alert_card(
                card::AlertLevel::Error,
                &format!("反馈 #{} · 回复提交异常", params.feedback_id),
                "为避免重复提交，请先尝试刷新反馈详情",
            )?;

            let content = MessageContent::Card(alert);

            ctx.feishu_client
                .reply_message(&ctx.event.message_id, &content)
                .await?;

            return Ok(());
        }

        // 回复添加完毕后刷新反馈详情
        let lookup = card::load_feedback_detail_card(
            &self.service.yqwork,
            ctx.feishu_client,
            params.feedback_id,
        )
        .await?;

        let updated_card = if lookup.feedback_id.is_some() {
            lookup.card
        } else {
            card::feedback_lookup_warning_card(
                params.feedback_id,
                "回复已提交成功，但获取最新详情失败，请点击重试刷新详情。",
            )?
        };

        if let Err(error) = ctx
            .feishu_client
            .update_card(&ctx.event.message_id, &updated_card)
            .await
        {
            tracing::error!(
                feedback_id = params.feedback_id,
                message_id = %ctx.event.message_id,
                error = %error,
                "回复已提交，但飞书卡片更新失败"
            );

            let warning = card::feedback_lookup_warning_card(
                params.feedback_id,
                "回复已提交成功，但飞书卡片更新失败;请点击「重试」刷新详情",
            )?;
            ctx.feishu_client
                .reply_message(&ctx.event.message_id, &MessageContent::Card(warning))
                .await?;
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bot_core::config::FeishuConfig;
    use bot_core::feishu::client::FeishuClient;
    use serde_json::json;

    #[tokio::test]
    async fn reply_form_keeps_details_and_routes_submit_and_cancel() -> anyhow::Result<()> {
        let mut client = FeishuClient::new(FeishuConfig {
            app_id: "test-app".into(),
            app_secret: "test-secret".into(),
        })?;
        let feedback = serde_json::from_value(json!({
            "id": 73, "desc": "测试反馈", "status": 2,
            "createdAt": "2026-12-16T12:00:00",
            "updatedAt": "2026-12-16T12:00:00"
        }))?;
        let detail = card::feedback_detail_card(&feedback, &[], &mut client).await?;

        for with_image in [false, true] {
            let mut card = detail.clone();
            let elements = card["body"]["elements"].as_array_mut().unwrap();
            if with_image {
                // 在本地模拟附图占位，避免下载或上传图片。
                elements.insert(2, json!({"tag": "img", "img_key": "test-image"}));
            }
            let before = elements.clone();
            let open =
                &before.last().unwrap()["columns"][0]["elements"][0]["behaviors"][0]["value"];
            let params: FeedbackReplyParams = serde_json::from_value(open.clone())?;
            card::show_feedback_reply_form(&mut card, params.feedback_id)?;

            let after = card["body"]["elements"].as_array().unwrap();
            assert_eq!(after.len(), before.len());
            assert_eq!(after[..after.len() - 1], before[..before.len() - 1]);
            assert_eq!(
                after[0]["columns"][1]["elements"][0]["text"]["content"],
                "刷新"
            );

            let form = after.last().unwrap();
            assert_eq!(form["tag"], "form");
            let input = &form["elements"][0];
            assert_eq!(input["tag"], "input");
            assert_eq!(input["input_type"], "multiline_text");
            let field = input["name"].as_str().unwrap();
            let reply: FeedbackReplyForm =
                serde_json::from_value(json!({(field): "第一行\n第二行"}))?;
            assert_eq!(reply.reply_content, "第一行\n第二行");

            let row = &form["elements"][1];
            assert_eq!(row["tag"], "column_set");
            assert_eq!(row["flex_mode"], "none");
            let submit = &row["columns"][0]["elements"][0];
            let cancel = &row["columns"][1]["elements"][0];
            assert_eq!(cancel["tag"], "button");
            assert_eq!(cancel["form_action_type"], "submit");
            assert_ne!(cancel["name"], submit["name"]);
            assert_eq!(cancel["text"]["content"], "取消");
            assert_eq!(
                cancel["behaviors"],
                json!([{
                    "type": "callback",
                    "value": {"action": "feedback_detail", "feedback_id": 73}
                }])
            );

            assert_eq!(submit["tag"], "button");
            assert_eq!(submit["text"]["content"], "发送回复");
            assert_eq!(submit["form_action_type"], "submit");
            assert_eq!(
                submit["behaviors"],
                json!([{
                    "type": "callback",
                    "value": {"action": "feedback_reply_submit", "feedback_id": 73}
                }])
            );
        }
        Ok(())
    }
}
