use async_trait::async_trait;

use crate::{
    access::ChatAccessPolicy,
    admin_storage::AdminStorage,
    feishu::client::FeishuClient,
    message::{IncomingMessage, MessageContent},
};

// 给予指令必要的上下文信息
pub struct CommandContext<'a> {
    pub message: &'a IncomingMessage,
    pub feishu_client: &'a mut FeishuClient,
    pub registry: &'a CommandRegistry,
    pub access_policy: &'a ChatAccessPolicy,
    pub admin_storage: &'a AdminStorage,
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

// 保存指令及其所属插件
pub struct RegisteredCommand {
    pub plugin_id: &'static str,
    pub handler: Box<dyn CommandHandler>,
}

// 指令注册表
pub struct CommandRegistry {
    registered_commands: Vec<RegisteredCommand>,
}

impl CommandRegistry {
    pub fn new() -> Self {
        Self {
            registered_commands: Vec::new(),
        }
    }

    pub fn find(&self, name: &str) -> Option<&RegisteredCommand> {
        for registered_command in &self.registered_commands {
            if registered_command.handler.name() == name
                || registered_command.handler.aliases().contains(&name)
            {
                return Some(registered_command);
            }
        }
        None
    }

    pub fn help_text(&self, chat_id: &str, access_policy: &ChatAccessPolicy) -> String {
        let mut lines = Vec::new();
        for registered_command in &self.registered_commands {
            if access_policy.allows_plugin(chat_id, registered_command.plugin_id) {
                let usage = registered_command.handler.usage();
                if registered_command.handler.admin_only() {
                    lines.push(format!("{usage}（admin only）"));
                } else {
                    lines.push(usage.to_string());
                }
            }
        }
        lines.join("\n\n")
    }

    // 检查名称冲突并保存处理器
    pub fn register(
        &mut self,
        plugin_id: &'static str,
        handler: Box<dyn CommandHandler>,
    ) -> anyhow::Result<()> {
        // 将新处理器所有名称存入一个vector
        let mut names = vec![handler.name()];
        names.extend_from_slice(handler.aliases());

        // 遍历检查
        for name in names {
            if !self.find(name).is_none() {
                anyhow::bail!("已有同名处理器");
            }
        }
        self.registered_commands
            .push(RegisteredCommand { plugin_id, handler });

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
    access_policy: &ChatAccessPolicy,
    admin_storage: &AdminStorage,
) -> anyhow::Result<()> {
    // 创建上下文
    let mut ctx = CommandContext {
        message,
        feishu_client,
        registry,
        access_policy,
        admin_storage,
    };

    // 查找并调用处理器
    match registry.find(name) {
        Some(entry) => {
            // 在业务处理前检查当前群的插件权限
            if !access_policy.allows_plugin(&message.chat_id, entry.plugin_id) {
                let content = MessageContent::Text {
                    text: "当前群未获准使用该插件".to_string(),
                };
                ctx.feishu_client
                    .reply_message(&message.message_id, &content)
                    .await?;
                return Ok(());
            }

            if entry.handler.admin_only()
                && !admin_storage.is_admin(&message.sender_open_id).await?
            {
                let content = MessageContent::Text {
                    text: "该操作仅限管理员使用".to_string(),
                };
                ctx.feishu_client
                    .reply_message(&message.message_id, &content)
                    .await?;
                return Ok(());
            }

            entry.handler.handle(&mut ctx, args).await?;
        }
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
