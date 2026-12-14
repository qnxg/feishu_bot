use async_trait::async_trait;

mod card;

use bot_core::{
    command::{CommandContext, CommandHandler, CommandRegistry},
    message::MessageContent,
    plugin::{Plugin, PluginRegistrar},
};

pub struct BasicPlugin;
pub struct PingCommand;
pub struct HelpCommand;

// 指令增加时在这里注册
pub fn register_commands(
    registry: &mut CommandRegistry,
    plugin_id: &'static str,
) -> anyhow::Result<()> {
    registry.register(plugin_id, Box::new(PingCommand))?;
    registry.register(plugin_id, Box::new(HelpCommand))?;

    Ok(())
}

impl Plugin for BasicPlugin {
    fn id(&self) -> &'static str {
        "basic"
    }

    fn register(
        // 把这个插件提供的能力登记到注册器
        &self,
        registrar: &mut PluginRegistrar<'_>,
    ) -> anyhow::Result<()> {
        register_commands(registrar.commands, self.id())?;
        Ok(())
    }
}

#[async_trait]
impl CommandHandler for PingCommand {
    fn name(&self) -> &'static str {
        "ping"
    }

    fn usage(&self) -> &'static str {
        "ping: 检查机器人是否在线"
    }

    async fn handle(&self, ctx: &mut CommandContext<'_>, _args: &str) -> anyhow::Result<()> {
        let message_content = MessageContent::Text {
            text: "pong".to_string(),
        };

        ctx.feishu_client
            .reply_message(&ctx.message.message_id, &message_content)
            .await?;
        Ok(())
    }
}

#[async_trait]
impl CommandHandler for HelpCommand {
    fn name(&self) -> &'static str {
        "帮助"
    }

    fn usage(&self) -> &'static str {
        "帮助 / help: 查看指令列表"
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["help"]
    }

    async fn handle(&self, ctx: &mut CommandContext<'_>, _args: &str) -> anyhow::Result<()> {
        let text = ctx
            .registry
            .help_text(&ctx.message.chat_id, ctx.access_policy);
        let card = card::text_card("帮助", &text)?;
        let message_content = MessageContent::Card(card);

        ctx.feishu_client
            .reply_message(&ctx.message.message_id, &message_content)
            .await?;
        Ok(())
    }
}
