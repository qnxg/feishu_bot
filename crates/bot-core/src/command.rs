use async_trait::async_trait;

use crate::{
    feishu::client::FeishuClient,
    message::{IncomingMessage, MessageContent},
};

pub struct CommandContext<'a> {
    pub message: &'a IncomingMessage,
    pub feishu_client: &'a mut FeishuClient,
    pub registry: &'a CommandRegistry,
}

#[async_trait]
pub trait CommandHandler: Send + Sync {
    fn name(&self) -> &'static str;

    fn usage(&self) -> &'static str;

    fn aliases(&self) -> &'static [&'static str] {
        &[]
    }

    fn admin_only(&self) -> bool {
        false
    }

    async fn handle(&self, ctx: &mut CommandContext<'_>, args: &str) -> anyhow::Result<()>;
}

// 指令注册表
pub struct CommandRegistry {
    handlers: Vec<Box<dyn CommandHandler>>,
}

impl CommandRegistry {
    pub fn new() -> Self {
        Self {
            handlers: Vec::new(),
        }
    }

    pub fn find(&self, name: &str) -> Option<&dyn CommandHandler> {
        for handler in &self.handlers {
            if handler.name() == name || handler.aliases().contains(&name) {
                return Some(handler.as_ref()); // 返回处理器，解开Box
            }
        }
        None
    }

    pub fn help_text(&self) -> String {
        let mut lines = Vec::new();
        for handler in &self.handlers {
            lines.push(handler.usage());
        }
        lines.join("\n\n")
    }

    // 检查名称冲突并保存处理器
    pub fn register(&mut self, handler: Box<dyn CommandHandler>) -> anyhow::Result<()> {
        // 将新处理器所有名称存入一个vector
        let mut names = vec![handler.name()];
        names.extend_from_slice(handler.aliases());

        // 遍历检查
        for name in names {
            if !self.find(name).is_none() {
                anyhow::bail!("已有同名处理器");
            }
        }
        self.handlers.push(handler);

        Ok(())
    }
}

// 指令执行函数
pub async fn execute_command(
    registry: &CommandRegistry,
    feishu_client: &mut FeishuClient,
    message: &IncomingMessage,
    name: &str,
    args: &str,
) -> anyhow::Result<()> {
    // 创建上下文
    let mut ctx = CommandContext {
        message,
        feishu_client,
        registry,
    };

    // 查找并调用处理器
    match registry.find(name) {
        Some(handler) => handler.handle(&mut ctx, args).await?,
        None => {
            let content = MessageContent::Text {
                text: "未知指令，请使用help查看现有指令".to_string(),
            };
            ctx.feishu_client
                .reply_message(&message.message_id, &content)
                .await?;
        }
    }

    Ok(())
}

#[derive(Debug)]
pub struct ParsedCommand {
    pub name: String,
    pub args: String,
}

// 解析指令参数
pub fn parse_command(text: &str) -> Option<ParsedCommand> {
    match text.trim_start().split_once(char::is_whitespace) {
        // 丢弃@[Bot_Name]标识符
        Some((_, remaining)) => {
            let remaining = remaining.trim_start();
            if remaining.is_empty() {
                return None;
            }
            // 分割指令和参数
            match remaining.split_once(char::is_whitespace) {
                Some((command, args)) => {
                    // 有参指令
                    let parsed_command = ParsedCommand {
                        name: command.to_string(),
                        args: args.trim_start().to_string(),
                    };
                    return Some(parsed_command);
                }
                None => {
                    // 无参指令
                    let parsed_command = ParsedCommand {
                        name: remaining.to_string(),
                        args: "".to_string(),
                    };
                    return Some(parsed_command);
                }
            }
        }
        None => {}
    }
    None
}
