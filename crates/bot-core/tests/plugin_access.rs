use std::collections::HashMap;

use async_trait::async_trait;
use bot_core::access::ChatAccessPolicy;
use bot_core::command::{CommandContext, CommandHandler, CommandRegistry};
use bot_core::interaction::{CardActionContext, CardActionHandler, CardActionRegistry};

struct SampleHandler;

struct HelpCommand {
    name: &'static str,
    admin_only: bool,
}

#[async_trait]
impl CommandHandler for HelpCommand {
    fn name(&self) -> &'static str {
        self.name
    }

    fn usage(&self) -> &'static str {
        self.name
    }

    fn admin_only(&self) -> bool {
        self.admin_only
    }

    async fn handle(&self, _ctx: &mut CommandContext<'_>, _args: &str) -> anyhow::Result<()> {
        panic!("帮助过滤测试不应执行业务处理器");
    }
}

#[test]
fn help_labels_admin_commands_and_filters_by_chat_permissions() -> anyhow::Result<()> {
    let mut commands = CommandRegistry::new();
    for (plugin_id, name, admin_only) in [
        ("allowed_plugin", "普通指令", false),
        ("allowed_plugin", "管理员指令", true),
        ("blocked_plugin", "其他插件指令", false),
    ] {
        commands.register(plugin_id, Box::new(HelpCommand { name, admin_only }))?;
    }
    let policy = ChatAccessPolicy::new(HashMap::from([
        ("allowed".to_string(), vec!["allowed_plugin".to_string()]),
        ("empty".to_string(), vec![]),
    ]));

    assert_eq!(
        commands.help_text("allowed", &policy),
        "普通指令\n\n管理员指令（admin only）"
    );
    for chat_id in ["empty", "unconfigured"] {
        assert!(commands.help_text(chat_id, &policy).is_empty());
    }
    Ok(())
}

#[async_trait]
impl CommandHandler for SampleHandler {
    fn name(&self) -> &'static str {
        "inspect"
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["lookup"]
    }

    fn usage(&self) -> &'static str {
        "inspect"
    }

    async fn handle(&self, _ctx: &mut CommandContext<'_>, _args: &str) -> anyhow::Result<()> {
        panic!("白名单查询测试不应执行业务处理器");
    }
}

#[async_trait]
impl CardActionHandler for SampleHandler {
    fn name(&self) -> &'static str {
        "inspect_card"
    }

    async fn handle(&self, _ctx: &mut CardActionContext<'_>) -> anyhow::Result<()> {
        panic!("白名单查询测试不应执行业务处理器");
    }
}

#[test]
fn commands_aliases_and_cards_use_the_registered_plugin_owner() -> anyhow::Result<()> {
    let mut commands = CommandRegistry::new();
    commands.register("sample_plugin", Box::new(SampleHandler))?;
    let mut actions = CardActionRegistry::new();
    actions.register("sample_plugin", Box::new(SampleHandler))?;

    let policy = ChatAccessPolicy::new(HashMap::from([
        ("allowed".to_string(), vec!["sample_plugin".to_string()]),
        ("other_plugin".to_string(), vec!["basic".to_string()]),
        ("empty".to_string(), vec![]),
    ]));
    let owners = [
        commands.find("inspect").unwrap().plugin_id,
        commands.find("lookup").unwrap().plugin_id,
        actions.find("inspect_card").unwrap().plugin_id,
    ];

    for plugin_id in owners {
        assert_eq!(plugin_id, "sample_plugin");
        assert!(policy.allows_plugin("allowed", plugin_id));
        for chat_id in ["other_plugin", "empty", "unconfigured"] {
            assert!(!policy.allows_plugin(chat_id, plugin_id));
        }

        // 相同登记项在群权限撤销后不再被允许
        let revoked = ChatAccessPolicy::new(HashMap::new());
        assert!(!revoked.allows_plugin("allowed", plugin_id));
    }
    Ok(())
}
