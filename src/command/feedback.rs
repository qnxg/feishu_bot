use async_trait::async_trait;

use crate::{
    command::framework::{CommandContext, CommandHandler},
    feishu::message::MessageContent,
};

pub struct FeedbackDetailCommand;
pub struct FeedbackConfirmCommand;
pub struct FeedbackReplyCommand;
pub struct FeedbackResolveCommand;
pub struct FeedbackImageCommand;
pub struct FeedbackListCommand;

pub fn register_commands(registry: &mut super::framework::CommandRegistry) -> anyhow::Result<()> {
    registry.register(Box::new(FeedbackDetailCommand))?;
    registry.register(Box::new(FeedbackConfirmCommand))?;
    registry.register(Box::new(FeedbackReplyCommand))?;
    registry.register(Box::new(FeedbackResolveCommand))?;
    registry.register(Box::new(FeedbackImageCommand))?;
    registry.register(Box::new(FeedbackListCommand))?;

    Ok(())
}

#[async_trait]
impl CommandHandler for FeedbackDetailCommand {
    fn name(&self) -> &'static str {
        "查看"
    }

    fn usage(&self) -> &'static str {
        "查看 <问题id>：查看反馈详情和回复记录"
    }

    async fn handle(
        &self,
        ctx: &mut CommandContext<'_>,
        args: &str,
    ) -> anyhow::Result<Vec<MessageContent>> {
        match ctx.resolve_feedback_id(args).await? {
            Some(id) => match ctx.yqwork_client.get_feedback_detail(id).await? {
                Some(feedback) => {
                    ctx.reply_feedback_id = Some(feedback.id);
                    let replies = ctx.yqwork_client.get_feedback_replies(feedback.id).await?;
                    let card = crate::feishu::card::feedback_detail_card(&feedback, &replies)?;

                    Ok(vec![MessageContent::Card(card)])
                }
                None => Ok(vec![MessageContent::Text {
                    text: "未找到该反馈".to_string(),
                }]),
            },
            None => Ok(vec![MessageContent::Text {
                text: self.usage().to_string(),
            }]),
        }
    }
}

#[async_trait]
impl CommandHandler for FeedbackConfirmCommand {
    fn name(&self) -> &'static str {
        "确认"
    }

    fn usage(&self) -> &'static str {
        "确认 <问题id>：将反馈标记为已确认"
    }

    async fn handle(
        &self,
        ctx: &mut CommandContext<'_>,
        args: &str,
    ) -> anyhow::Result<Vec<MessageContent>> {
        match ctx.resolve_feedback_id(args).await? {
            Some(id) => match ctx.yqwork_client.get_feedback_detail(id).await? {
                Some(feedback) => {
                    ctx.reply_feedback_id = Some(feedback.id);
                    // 更新为已确认状态
                    let updated_feedback = ctx
                        .yqwork_client
                        .update_feedback_status(feedback.id, 1)
                        .await?;

                    Ok(vec![MessageContent::Text {
                        text: format!("反馈 #{} 已确认", updated_feedback.id),
                    }])
                }
                None => Ok(vec![MessageContent::Text {
                    text: "未找到该反馈".to_string(),
                }]),
            },
            None => Ok(vec![MessageContent::Text {
                text: self.usage().to_string(),
            }]),
        }
    }
}

#[async_trait]
impl CommandHandler for FeedbackReplyCommand {
    fn name(&self) -> &'static str {
        "回复"
    }

    fn usage(&self) -> &'static str {
        "回复 [问题id] <正文>: 添加回复"
    }

    async fn handle(
        &self,
        ctx: &mut CommandContext<'_>,
        args: &str,
    ) -> anyhow::Result<Vec<MessageContent>> {
        let args = args.trim_start();

        let quoted_id = ctx.resolve_feedback_id("").await?; // 优先尝试是否有引用

        let (feedback_id, content) = match quoted_id {
            Some(id) => (Some(id), args),
            None => {
                let (first, remaining) = args.split_once(char::is_whitespace).unwrap_or((args, ""));
                (first.parse::<u32>().ok(), remaining.trim_start())
            }
        };

        // 解析ID参数
        match feedback_id {
            Some(id) => match ctx.yqwork_client.get_feedback_detail(id).await? {
                Some(feedback) => {
                    // 尝试解析快捷回复
                    let content = match ctx.resolve_fast_reply_content(content).await? {
                        Some(content) => content,
                        None => {
                            // 若未成功找到快捷回复，则直接return跳过后续的操作，直接发送提示消息
                            return Ok(vec![MessageContent::Text {
                                text: "未找到该快捷回复，请使用 [回复列表] 查看可用的快捷回复"
                                    .to_string(),
                            }]);
                        }
                    };

                    ctx.yqwork_client
                        .add_feedback_reply(feedback.id, content.as_str())
                        .await?;

                    let replies = ctx.yqwork_client.get_feedback_replies(feedback.id).await?;
                    let card = crate::feishu::card::feedback_detail_card(&feedback, &replies)?;

                    ctx.reply_feedback_id = Some(feedback.id);
                    Ok(vec![MessageContent::Card(card)])
                }
                None => Ok(vec![MessageContent::Text {
                    text: "未找到该反馈".to_string(),
                }]),
            },
            None => Ok(vec![MessageContent::Text {
                text: self.usage().to_string(),
            }]),
        }
    }
}

#[async_trait]
impl CommandHandler for FeedbackResolveCommand {
    fn name(&self) -> &'static str {
        "解决"
    }

    fn usage(&self) -> &'static str {
        "解决 [问题id] [回复正文]：标记为已解决，可选择添加回复"
    }

    async fn handle(
        &self,
        ctx: &mut CommandContext<'_>,
        args: &str,
    ) -> anyhow::Result<Vec<MessageContent>> {
        let args = args.trim_start();

        let quoted_id = ctx.resolve_feedback_id("").await?; // 优先尝试是否有引用

        let (feedback_id, content) = match quoted_id {
            Some(id) => (Some(id), args),
            None => {
                let (first, remaining) = args.split_once(char::is_whitespace).unwrap_or((args, ""));
                (first.parse::<u32>().ok(), remaining.trim_start())
            }
        };

        // 解析ID参数
        match feedback_id {
            Some(id) => match ctx.yqwork_client.get_feedback_detail(id).await? {
                Some(feedback) => {
                    // 尝试解析快捷回复 (这里如果参数里不含快捷回复的"#"，则也会正常把回复内容传进content里，我知道这里看起来有点蠢，但是我懒得改了)
                    let content = match ctx.resolve_fast_reply_content(content).await? {
                        Some(content) => content,
                        None => {
                            // 若未成功找到快捷回复，则直接return跳过后续的操作，直接发送提示消息
                            return Ok(vec![MessageContent::Text {
                                text: "未找到该快捷回复，请使用 [回复列表] 查看可用的快捷回复"
                                    .to_string(),
                            }]);
                        }
                    };

                    if !content.is_empty() {
                        ctx.yqwork_client
                            .add_feedback_reply(feedback.id, content.as_str())
                            .await?;
                    }

                    let updated_feedback = ctx
                        .yqwork_client
                        .update_feedback_status(feedback.id, 3)
                        .await?;

                    let replies = ctx
                        .yqwork_client
                        .get_feedback_replies(updated_feedback.id)
                        .await?;
                    let card =
                        crate::feishu::card::feedback_detail_card(&updated_feedback, &replies)?;

                    ctx.reply_feedback_id = Some(updated_feedback.id);
                    Ok(vec![MessageContent::Card(card)])
                }
                None => Ok(vec![MessageContent::Text {
                    text: "未找到该反馈".to_string(),
                }]),
            },
            None => Ok(vec![MessageContent::Text {
                text: self.usage().to_string(),
            }]),
        }
    }
}

#[async_trait]
impl CommandHandler for FeedbackImageCommand {
    fn name(&self) -> &'static str {
        "图片"
    }

    fn usage(&self) -> &'static str {
        "图片 [问题id]: 查看反馈附图"
    }

    async fn handle(
        &self,
        ctx: &mut CommandContext<'_>,
        args: &str,
    ) -> anyhow::Result<Vec<MessageContent>> {
        match ctx.resolve_feedback_id(args).await? {
            Some(id) => {
                // 根据当前得到的反馈id查找反馈
                match ctx.yqwork_client.get_feedback_detail(id).await? {
                    Some(feedback) => {
                        let content = crate::feishu::image::feedback_image_content(
                            ctx.feishu_client,
                            &feedback,
                        )
                        .await?;

                        // 如果是图片则关联该图片消息和反馈id
                        if matches!(&content, MessageContent::Image { .. }) {
                            ctx.reply_feedback_id = Some(feedback.id);
                        }

                        Ok(vec![content])
                    }
                    None => Ok(vec![MessageContent::Text {
                        text: "未找到该反馈".to_string(),
                    }]),
                }
            }
            None => Ok(vec![MessageContent::Text {
                text: self.usage().to_string(),
            }]),
        }
    }
}

#[async_trait]
impl CommandHandler for FeedbackListCommand {
    fn name(&self) -> &'static str {
        "反馈列表"
    }

    fn usage(&self) -> &'static str {
        "反馈列表：以列表形式查看反馈"
    }

    async fn handle(
        &self,
        ctx: &mut CommandContext<'_>,
        _args: &str,
    ) -> anyhow::Result<Vec<MessageContent>> {
        let status = 3;
        let page = 1;
        let page_size = 5;

        let card = crate::feishu::card::load_feedback_list_card(
            ctx.yqwork_client,
            status,
            page,
            page_size,
        )
        .await?;

        Ok(vec![MessageContent::Card(card)])
    }
}
