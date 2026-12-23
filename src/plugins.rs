use std::sync::Arc;

use anyhow::Context;
use bot_core::plugin::{Plugin, PluginRegistrar};
use bot_core::{command::CommandRegistry, interaction::CardActionRegistry, task::TaskRegistry};
use bot_plugin_basic::BasicPlugin;
use bot_plugin_feedback_manager::{
    FeedbackManagerPlugin, FeedbackRelayConfig, service::FeedbackService, storage::FeedbackStorage,
};
use bot_plugin_rabbitmq_forwarder::RabbitMqForwarderPlugin;
use bot_yqwork::YqworkClient;
use sqlx::SqlitePool;

use crate::config::Config;

// 组装核心注册表
pub async fn build_registry(
    config: &Config,
    pool: &SqlitePool,
) -> anyhow::Result<(CommandRegistry, CardActionRegistry, TaskRegistry)> {
    // 创建各类注册表
    let mut command_registry = CommandRegistry::new();
    let mut card_action_registry = CardActionRegistry::new();
    let mut task_registry = TaskRegistry::new();

    // 创建插件列表
    let mut plugins: Vec<Box<dyn Plugin>> = Vec::new();

    if config.plugins.basic.enabled {
        plugins.push(Box::new(BasicPlugin));
    }

    let feedback_config = &config.plugins.feedback_manager;
    if feedback_config.enabled {
        let yqwork_config = config.yqwork.as_ref().context("缺少工作台配置 [yqwork]")?;
        let client = YqworkClient::new(yqwork_config.clone()).context("初始化工作台客户端失败")?;
        let storage = FeedbackStorage::new(pool.clone())
            .await
            .context("初始化反馈插件存储失败")?;
        let service = Arc::new(FeedbackService::new(client, storage));
        let relay_config = feedback_config
            .rabbitmq
            .enabled
            .then(|| FeedbackRelayConfig {
                rabbitmq: feedback_config.rabbitmq.config.clone(),
                feishu: config.feishu.clone(),
                chat_id: config.bot.target_chat_id.clone(),
            });
        plugins.push(Box::new(FeedbackManagerPlugin::new(service, relay_config)));
    }

    let text_forwarder_config = &config.plugins.rabbitmq_forwarder;
    if text_forwarder_config.enabled {
        plugins.push(Box::new(RabbitMqForwarderPlugin {
            rabbitmq_config: text_forwarder_config.rabbitmq.clone(),
            feishu_config: config.feishu.clone(),
            chat_id: config.bot.target_chat_id.clone(),
        }));
    }

    // 创建注册器
    let mut registrar = PluginRegistrar {
        commands: &mut command_registry,
        card_actions: &mut card_action_registry,
        tasks: &mut task_registry,
    };

    for plugin in &plugins {
        plugin
            .register(&mut registrar)
            .with_context(|| format!("插件 {} 注册失败", plugin.id()))?;
    }

    Ok((command_registry, card_action_registry, task_registry))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FEEDBACK_ACTIONS: [&str; 10] = [
        "feedback_list",
        "feedback_detail",
        "feedback_image",
        "feedback_status_change",
        "feedback_reply_open",
        "feedback_reply_submit",
        "fast_reply_list",
        "fast_reply_detail",
        "fast_reply_edit",
        "fast_reply_save",
    ];

    fn test_config() -> anyhow::Result<Config> {
        Ok(toml::from_str(
            r#"
[feishu]
app_id = "test-app"
app_secret = "test-secret"
[bot]
target_chat_id = "test-chat"
[database]
path = ":memory:"
[yqwork]
base_url = "https://example.invalid"
user_id = 0
jwt_secret = "test-secret"
[plugins.feedback_manager.rabbitmq]
enabled = true
url = "amqp://example.invalid"
queue = "test"
[access.chats.test-chat]
plugins = ["basic", "feedback_manager"]
"#,
        )?)
    }

    #[tokio::test]
    async fn all_plugin_commands_are_registered() -> anyhow::Result<()> {
        let pool = bot_core::database::open_database(":memory:").await?;
        let config = test_config()?;
        let (registry, card_registry, task_registry) = build_registry(&config, &pool).await?;
        let tasks = task_registry.into_tasks();
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].name(), "feedback_manager.relay");
        let names = [
            "ping",
            "帮助",
            "查看",
            "确认",
            "回复",
            "解决",
            "反馈列表",
            "图片",
            "回复更新",
            "回复详情",
            "回复列表",
            "回复删除",
        ];
        let help = registry.help_text("test-chat", &config.build_access_policy());
        for name in names {
            assert!(registry.find(name).is_some(), "缺少指令：{name}");
            assert!(help.contains(name), "帮助缺少指令：{name}");
        }
        assert_eq!(
            registry.find("help").map(|entry| entry.handler.name()),
            Some("帮助")
        );
        assert_eq!(
            help.lines().filter(|line| !line.is_empty()).count(),
            names.len()
        );
        pool.close().await;

        for name in FEEDBACK_ACTIONS {
            assert_eq!(
                card_registry.find(name).map(|entry| entry.plugin_id),
                Some("feedback_manager"),
                "卡片动作缺失或所属插件错误：{name}"
            );
        }
        Ok(())
    }

    #[tokio::test]
    async fn disabled_business_plugins_skip_registration_and_business_tables() -> anyhow::Result<()>
    {
        let pool = bot_core::database::open_database(":memory:").await?;
        let mut config = test_config()?;
        config.plugins.feedback_manager.enabled = false;
        config.plugins.rabbitmq_forwarder.enabled = false;
        config.yqwork = None;
        let (commands, actions, task_registry) = build_registry(&config, &pool).await?;
        assert!(commands.find("ping").is_some());
        assert!(commands.find("help").is_some());
        assert!(task_registry.into_tasks().is_empty());
        for name in [
            "查看",
            "确认",
            "回复",
            "解决",
            "反馈列表",
            "图片",
            "回复更新",
            "回复详情",
            "回复列表",
            "回复删除",
        ] {
            assert!(
                commands.find(name).is_none(),
                "禁用反馈插件仍注册了指令：{name}"
            );
        }
        assert_eq!(
            commands
                .help_text("test-chat", &config.build_access_policy())
                .lines()
                .filter(|line| !line.is_empty())
                .count(),
            2
        );
        for name in FEEDBACK_ACTIONS {
            assert!(
                actions.find(name).is_none(),
                "禁用反馈插件仍注册了动作：{name}"
            );
        }
        let count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM sqlite_master
             WHERE type = 'table' AND name IN ('feedback_message', 'fast_reply')",
        )
        .fetch_one(&pool)
        .await?;
        assert_eq!(count, 0, "禁用业务插件时不应创建业务表");
        pool.close().await;
        Ok(())
    }

    #[tokio::test]
    async fn text_only_needs_no_workbench_or_business_tables() -> anyhow::Result<()> {
        let pool = bot_core::database::open_database(":memory:").await?;
        let mut config = test_config()?;
        config.plugins.feedback_manager.enabled = false;
        config.yqwork = None;
        config.plugins.rabbitmq_forwarder.enabled = true;
        config.plugins.rabbitmq_forwarder.rabbitmq =
            config.plugins.feedback_manager.rabbitmq.config.clone();
        config.validate()?;
        let (commands, actions, task_registry) = build_registry(&config, &pool).await?;
        assert!(commands.find("查看").is_none());
        assert!(actions.find("feedback_detail").is_none());
        let tasks = task_registry.into_tasks();
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].name(), "rabbitmq_forwarder.relay");
        let tables: Vec<String> = sqlx::query_scalar(
            "SELECT name FROM sqlite_master WHERE type = 'table'
             AND name IN ('feedback_message', 'fast_reply') ORDER BY name",
        )
        .fetch_all(&pool)
        .await?;
        assert!(tables.is_empty());
        Ok(())
    }

    #[tokio::test]
    async fn feedback_commands_without_queue_and_two_separate_consumers() -> anyhow::Result<()> {
        let pool = bot_core::database::open_database(":memory:").await?;
        let mut config = test_config()?;
        config.plugins.feedback_manager.rabbitmq.enabled = false;
        config.validate()?;
        let (commands, _, tasks) = build_registry(&config, &pool).await?;
        assert!(commands.find("查看").is_some());
        assert!(tasks.into_tasks().is_empty());

        config.plugins.feedback_manager.rabbitmq.enabled = true;
        config.plugins.rabbitmq_forwarder.enabled = true;
        config.plugins.rabbitmq_forwarder.rabbitmq.url = "amqp://example.invalid".into();
        config.plugins.rabbitmq_forwarder.rabbitmq.queue = "text".into();
        config.validate()?;
        let (_, _, tasks) = build_registry(&config, &pool).await?;
        let mut names: Vec<_> = tasks.into_tasks().iter().map(|task| task.name()).collect();
        names.sort_unstable();
        assert_eq!(
            names,
            ["feedback_manager.relay", "rabbitmq_forwarder.relay"]
        );
        Ok(())
    }
}
