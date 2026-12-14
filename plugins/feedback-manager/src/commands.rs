use std::sync::Arc;

use async_trait::async_trait;
use bot_core::{
    command::{CommandContext, CommandHandler, CommandRegistry},
    message::MessageContent,
};

use crate::service::FeedbackService;
use crate::{card, image};

// 详情和删除只接受一个带#的名称
fn parse_fast_reply_id(args: &str) -> Option<&str> {
    let id = args.trim().strip_prefix('#')?;
    if id.is_empty() || id.chars().any(char::is_whitespace) {
        return None;
    }
    Some(id)
}

pub fn register_commands(
    registry: &mut CommandRegistry,
    plugin_id: &'static str,
    service: Arc<FeedbackService>,
) -> anyhow::Result<()> {
    registry.register(
        plugin_id,
        Box::new(FeedbackDetailCommand {
            service: Arc::clone(&service),
        }),
    )?;
    registry.register(
        plugin_id,
        Box::new(FeedbackConfirmCommand {
            service: Arc::clone(&service),
        }),
    )?;
    registry.register(
        plugin_id,
        Box::new(FeedbackReplyCommand {
            service: Arc::clone(&service),
        }),
    )?;
    registry.register(
        plugin_id,
        Box::new(FeedbackResolveCommand {
            service: Arc::clone(&service),
        }),
    )?;
    registry.register(
        plugin_id,
        Box::new(FeedbackListCommand {
            service: Arc::clone(&service),
        }),
    )?;
    registry.register(
        plugin_id,
        Box::new(FeedbackImageCommand {
            service: Arc::clone(&service),
        }),
    )?;
    registry.register(
        plugin_id,
        Box::new(FastReplyUpdateCommand {
            service: Arc::clone(&service),
        }),
    )?;
    registry.register(
        plugin_id,
        Box::new(FastReplyDetailCommand {
            service: Arc::clone(&service),
        }),
    )?;
    registry.register(
        plugin_id,
        Box::new(FastReplyListCommand {
            service: Arc::clone(&service),
        }),
    )?;
    registry.register(plugin_id, Box::new(FastReplyDeleteCommand { service }))?;

    Ok(())
}

pub struct FeedbackDetailCommand {
    service: Arc<FeedbackService>,
}

#[async_trait]
impl CommandHandler for FeedbackDetailCommand {
    fn name(&self) -> &'static str {
        "查看"
    }

    fn usage(&self) -> &'static str {
        "查看 <问题id>：查看反馈详情和回复记录"
    }

    async fn handle(&self, ctx: &mut CommandContext<'_>, args: &str) -> anyhow::Result<()> {
        let (content, feedback_id) =
            match self.service.resolve_feedback_id(ctx.message, args).await? {
                Some(id) => match self.service.yqwork.get_feedback_detail(id).await? {
                    Some(feedback) => {
                        let replies = self
                            .service
                            .yqwork
                            .get_feedback_replies(feedback.id)
                            .await?;
                        let card = card::feedback_detail_card(&feedback, &replies)?;
                        (MessageContent::Card(card), Some(feedback.id))
                    }
                    None => (
                        MessageContent::Text {
                            text: "未找到该反馈".to_string(),
                        },
                        None,
                    ),
                },
                None => (
                    MessageContent::Text {
                        text: self.usage().to_string(),
                    },
                    None,
                ),
            };

        let receipt = ctx
            .feishu_client
            .reply_message(&ctx.message.message_id, &content)
            .await?;

        // 发送成功后关联机器人消息与反馈ID
        if let Some(id) = feedback_id {
            self.service
                .storage
                .save_feedback_message(&ctx.message.chat_id, &receipt.message_id, id)
                .await?;
        }

        Ok(())
    }
}

pub struct FeedbackReplyCommand {
    service: Arc<FeedbackService>,
}

#[async_trait]
impl CommandHandler for FeedbackReplyCommand {
    fn name(&self) -> &'static str {
        "回复"
    }

    fn usage(&self) -> &'static str {
        "回复 [问题id] <正文>: 添加回复"
    }

    async fn handle(&self, ctx: &mut CommandContext<'_>, args: &str) -> anyhow::Result<()> {
        let args = args.trim_start();
        // 引用命中时，所有参数均作为正文
        let quoted_id = self.service.resolve_feedback_id(ctx.message, "").await?;
        let (feedback_id, content) = match quoted_id {
            Some(id) => (Some(id), args),
            None => {
                let (first, remaining) = args.split_once(char::is_whitespace).unwrap_or((args, ""));
                (first.parse::<u32>().ok(), remaining.trim_start())
            }
        };

        let (content, feedback_id) = match feedback_id {
            Some(id) => match self.service.yqwork.get_feedback_detail(id).await? {
                Some(feedback) => {
                    let content = match self.service.resolve_fast_reply_content(content).await? {
                        Some(content) => content,
                        None => {
                            let content = MessageContent::Text {
                                text: "未找到该快捷回复，请使用 [回复列表] 查看可用的快捷回复"
                                    .to_string(),
                            };
                            ctx.feishu_client
                                .reply_message(&ctx.message.message_id, &content)
                                .await?;
                            return Ok(());
                        }
                    };
                    self.service
                        .yqwork
                        .add_feedback_reply(feedback.id, content.as_str())
                        .await?;
                    let replies = self
                        .service
                        .yqwork
                        .get_feedback_replies(feedback.id)
                        .await?;
                    let card = card::feedback_detail_card(&feedback, &replies)?;
                    (MessageContent::Card(card), Some(feedback.id))
                }
                None => (
                    MessageContent::Text {
                        text: "未找到该反馈".to_string(),
                    },
                    None,
                ),
            },
            None => (
                MessageContent::Text {
                    text: self.usage().to_string(),
                },
                None,
            ),
        };
        let receipt = ctx
            .feishu_client
            .reply_message(&ctx.message.message_id, &content)
            .await?;

        // 发送成功后关联机器人消息与反馈ID
        if let Some(id) = feedback_id {
            self.service
                .storage
                .save_feedback_message(&ctx.message.chat_id, &receipt.message_id, id)
                .await?;
        }

        Ok(())
    }
}

pub struct FeedbackResolveCommand {
    service: Arc<FeedbackService>,
}

#[async_trait]
impl CommandHandler for FeedbackResolveCommand {
    fn name(&self) -> &'static str {
        "解决"
    }

    fn usage(&self) -> &'static str {
        "解决 [问题id] [回复正文]：标记为已解决，可选择添加回复"
    }

    async fn handle(&self, ctx: &mut CommandContext<'_>, args: &str) -> anyhow::Result<()> {
        let args = args.trim_start();
        // 引用命中时，所有参数均作为正文
        let quoted_id = self.service.resolve_feedback_id(ctx.message, "").await?;
        let (feedback_id, content) = match quoted_id {
            Some(id) => (Some(id), args),
            None => {
                let (first, remaining) = args.split_once(char::is_whitespace).unwrap_or((args, ""));
                (first.parse::<u32>().ok(), remaining.trim_start())
            }
        };

        let (content, feedback_id) = match feedback_id {
            Some(id) => match self.service.yqwork.get_feedback_detail(id).await? {
                Some(feedback) => {
                    let content = match self.service.resolve_fast_reply_content(content).await? {
                        Some(content) => content,
                        None => {
                            let content = MessageContent::Text {
                                text: "未找到该快捷回复，请使用 [回复列表] 查看可用的快捷回复"
                                    .to_string(),
                            };
                            ctx.feishu_client
                                .reply_message(&ctx.message.message_id, &content)
                                .await?;
                            return Ok(());
                        }
                    };

                    if !content.is_empty() {
                        self.service
                            .yqwork
                            .add_feedback_reply(feedback.id, content.as_str())
                            .await?;
                    }
                    let updated_feedback = self
                        .service
                        .yqwork
                        .update_feedback_status(feedback.id, 3)
                        .await?;
                    let replies = self
                        .service
                        .yqwork
                        .get_feedback_replies(updated_feedback.id)
                        .await?;
                    let card = card::feedback_detail_card(&updated_feedback, &replies)?;
                    (MessageContent::Card(card), Some(updated_feedback.id))
                }
                None => (
                    MessageContent::Text {
                        text: "未找到该反馈".to_string(),
                    },
                    None,
                ),
            },
            None => (
                MessageContent::Text {
                    text: self.usage().to_string(),
                },
                None,
            ),
        };
        let receipt = ctx
            .feishu_client
            .reply_message(&ctx.message.message_id, &content)
            .await?;

        // 发送成功后关联机器人消息与反馈ID
        if let Some(id) = feedback_id {
            self.service
                .storage
                .save_feedback_message(&ctx.message.chat_id, &receipt.message_id, id)
                .await?;
        }

        Ok(())
    }
}

pub struct FeedbackConfirmCommand {
    service: Arc<FeedbackService>,
}

#[async_trait]
impl CommandHandler for FeedbackConfirmCommand {
    fn name(&self) -> &'static str {
        "确认"
    }

    fn usage(&self) -> &'static str {
        "确认 <问题id>：将反馈标记为已确认"
    }

    async fn handle(&self, ctx: &mut CommandContext<'_>, args: &str) -> anyhow::Result<()> {
        let (text, feedback_id) = match self.service.resolve_feedback_id(ctx.message, args).await? {
            Some(id) => match self.service.yqwork.get_feedback_detail(id).await? {
                Some(feedback) => {
                    let updated_feedback = self
                        .service
                        .yqwork
                        .update_feedback_status(feedback.id, 1)
                        .await?;
                    (
                        format!("反馈 #{} 已确认", updated_feedback.id),
                        Some(feedback.id),
                    )
                }
                None => ("未找到该反馈".to_string(), None),
            },
            None => (self.usage().to_string(), None),
        };
        let content = MessageContent::Text { text };
        let receipt = ctx
            .feishu_client
            .reply_message(&ctx.message.message_id, &content)
            .await?;

        // 发送成功后关联机器人消息与反馈ID
        if let Some(id) = feedback_id {
            self.service
                .storage
                .save_feedback_message(&ctx.message.chat_id, &receipt.message_id, id)
                .await?;
        }

        Ok(())
    }
}

pub struct FeedbackListCommand {
    service: Arc<FeedbackService>,
}

#[async_trait]
impl CommandHandler for FeedbackListCommand {
    fn name(&self) -> &'static str {
        "反馈列表"
    }

    fn usage(&self) -> &'static str {
        "反馈列表：以列表形式查看反馈"
    }

    async fn handle(&self, ctx: &mut CommandContext<'_>, _args: &str) -> anyhow::Result<()> {
        let status = 3;
        let page = 1;
        let page_size = 5;
        let card =
            card::load_feedback_list_card(&self.service.yqwork, status, page, page_size).await?;
        let content = MessageContent::Card(card);
        ctx.feishu_client
            .reply_message(&ctx.message.message_id, &content)
            .await?;

        Ok(())
    }
}

pub struct FeedbackImageCommand {
    service: Arc<FeedbackService>,
}

#[async_trait]
impl CommandHandler for FeedbackImageCommand {
    fn name(&self) -> &'static str {
        "图片"
    }

    fn usage(&self) -> &'static str {
        "图片 [问题id]: 查看反馈附图"
    }

    async fn handle(&self, ctx: &mut CommandContext<'_>, args: &str) -> anyhow::Result<()> {
        let (content, feedback_id) =
            match self.service.resolve_feedback_id(ctx.message, args).await? {
                Some(id) => match self.service.yqwork.get_feedback_detail(id).await? {
                    Some(feedback) => {
                        let content =
                            image::feedback_image_content(ctx.feishu_client, &feedback).await?;
                        let feedback_id = if matches!(&content, MessageContent::Image { .. }) {
                            Some(feedback.id)
                        } else {
                            None
                        };
                        (content, feedback_id)
                    }
                    None => (
                        MessageContent::Text {
                            text: "未找到该反馈".to_string(),
                        },
                        None,
                    ),
                },
                None => (
                    MessageContent::Text {
                        text: self.usage().to_string(),
                    },
                    None,
                ),
            };
        let receipt = ctx
            .feishu_client
            .reply_message(&ctx.message.message_id, &content)
            .await?;

        // 只有成功发送的图片消息才保存反馈关联
        if let Some(id) = feedback_id {
            self.service
                .storage
                .save_feedback_message(&ctx.message.chat_id, &receipt.message_id, id)
                .await?;
        }

        Ok(())
    }
}

pub struct FastReplyUpdateCommand {
    service: Arc<FeedbackService>,
}

#[async_trait]
impl CommandHandler for FastReplyUpdateCommand {
    fn name(&self) -> &'static str {
        "回复更新"
    }

    fn usage(&self) -> &'static str {
        "回复更新 #<名称> <正文>: 新增或更新快捷回复"
    }

    async fn handle(&self, ctx: &mut CommandContext<'_>, args: &str) -> anyhow::Result<()> {
        let text = match args.trim_start().split_once(char::is_whitespace) {
            Some((id_arg, content)) => match id_arg.strip_prefix('#') {
                Some(id) if !id.is_empty() => {
                    self.service
                        .storage
                        .save_fast_reply(id, content.trim_start())
                        .await?;
                    format!("快捷回复 #{id} 已保存")
                }
                _ => self.usage().to_string(),
            },
            None => self.usage().to_string(),
        };
        let content = MessageContent::Text { text };
        ctx.feishu_client
            .reply_message(&ctx.message.message_id, &content)
            .await?;

        Ok(())
    }
}

pub struct FastReplyListCommand {
    service: Arc<FeedbackService>,
}

#[async_trait]
impl CommandHandler for FastReplyListCommand {
    fn name(&self) -> &'static str {
        "回复列表"
    }

    fn usage(&self) -> &'static str {
        "回复列表：查看快捷回复名称和摘要"
    }

    async fn handle(&self, ctx: &mut CommandContext<'_>, args: &str) -> anyhow::Result<()> {
        let text = if !args.trim().is_empty() {
            self.usage().to_string()
        } else {
            let replies = self.service.storage.list_fast_replies().await?;
            if replies.is_empty() {
                "当前没有任何快捷回复".to_string()
            } else {
                replies
                    .iter()
                    .map(|(id, content)| {
                        // 按字符截取，保留完整中文编码
                        let mut summary: String = content.chars().take(10).collect();
                        if content.chars().count() > 10 {
                            summary.push_str("...");
                        }
                        format!("#{id}\n{summary}")
                    })
                    .collect::<Vec<_>>()
                    .join("\n\n")
            }
        };
        let content = MessageContent::Text { text };
        ctx.feishu_client
            .reply_message(&ctx.message.message_id, &content)
            .await?;

        Ok(())
    }
}

pub struct FastReplyDetailCommand {
    service: Arc<FeedbackService>,
}

#[async_trait]
impl CommandHandler for FastReplyDetailCommand {
    fn name(&self) -> &'static str {
        "回复详情"
    }

    fn usage(&self) -> &'static str {
        "回复详情 #<名称>：查看快捷回复全文"
    }

    async fn handle(&self, ctx: &mut CommandContext<'_>, args: &str) -> anyhow::Result<()> {
        let text = match parse_fast_reply_id(args) {
            Some(id) => match self.service.storage.find_fast_reply(id).await? {
                Some(content) => format!("#{id}\n{content}"),
                None => format!("未找到快捷回复 #{id}"),
            },
            None => self.usage().to_string(),
        };
        let content = MessageContent::Text { text };

        ctx.feishu_client
            .reply_message(&ctx.message.message_id, &content)
            .await?;

        Ok(())
    }
}

pub struct FastReplyDeleteCommand {
    service: Arc<FeedbackService>,
}

#[async_trait]
impl CommandHandler for FastReplyDeleteCommand {
    fn name(&self) -> &'static str {
        "回复删除"
    }

    fn usage(&self) -> &'static str {
        "回复删除 #<名称>：删除快捷回复"
    }

    async fn handle(&self, ctx: &mut CommandContext<'_>, args: &str) -> anyhow::Result<()> {
        let text = match parse_fast_reply_id(args) {
            Some(id) => {
                if self.service.storage.delete_fast_reply(id).await? {
                    format!("快捷回复 #{id} 已删除")
                } else {
                    format!("未找到快捷回复 #{id}")
                }
            }
            None => self.usage().to_string(),
        };
        let content = MessageContent::Text { text };

        ctx.feishu_client
            .reply_message(&ctx.message.message_id, &content)
            .await?;

        Ok(())
    }
}
