use std::collections::HashMap;
use std::path::Path;

use anyhow::Context;
use serde::Deserialize;

use bot_core::access::ChatAccessPolicy;
pub use bot_core::config::FeishuConfig;
use bot_rabbitmq::RabbitMqConfig;
use bot_yqwork::YqworkConfig;

// 插件开关
#[derive(Deserialize)]
#[serde(default)]
pub struct PluginToggle {
    pub enabled: bool,
}

// 插件默认为开启
impl Default for PluginToggle {
    fn default() -> Self {
        PluginToggle { enabled: true }
    }
}

#[derive(Deserialize, Default)]
pub struct FeedbackQueue {
    #[serde(default)]
    pub enabled: bool,
    #[serde(flatten)]
    pub config: RabbitMqConfig,
}

#[derive(Deserialize)]
#[serde(default)]
pub struct FeedbackPluginConfig {
    pub enabled: bool,
    pub rabbitmq: FeedbackQueue,
}

impl Default for FeedbackPluginConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            rabbitmq: FeedbackQueue::default(),
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct TextPluginConfig {
    pub enabled: bool,
    pub rabbitmq: RabbitMqConfig,
}

// 将所有插件的开启状态整理到一个config里面
#[derive(Deserialize, Default)]
#[serde(default)]
pub struct PluginsConfig {
    pub basic: PluginToggle,
    // 兼容已有配置中的旧插件标识
    #[serde(alias = "feedback")]
    pub feedback_manager: FeedbackPluginConfig,
    pub rabbitmq_forwarder: TextPluginConfig,
}

// 按群配置允许使用的插件
#[derive(Deserialize)]
pub struct AccessConfig {
    // 群 ID 到该群插件配置的映射
    #[serde(default)]
    pub chats: HashMap<String, ChatAccessConfig>,
}

#[derive(Deserialize)]
pub struct ChatAccessConfig {
    pub plugins: Vec<String>,
}

#[derive(Deserialize)]
pub struct BotConfig {
    pub target_chat_id: String,
}

#[derive(Deserialize)]
pub struct DatabaseConfig {
    pub path: String,
}

#[derive(Deserialize)]
pub struct Config {
    pub feishu: FeishuConfig,
    // 识别旧配置，避免升级后无提示地停止消费。
    #[serde(rename = "rabbitmq")]
    legacy_rabbitmq: Option<serde::de::IgnoredAny>,
    pub bot: BotConfig,
    pub yqwork: Option<YqworkConfig>,
    pub database: DatabaseConfig,
    pub access: AccessConfig,

    #[serde(default)]
    pub plugins: PluginsConfig,
}

impl Config {
    pub fn load(path: &Path) -> anyhow::Result<Self> {
        // 加载配置
        let content = std::fs::read_to_string(path)?;
        let config: Self = toml::from_str(&content)?;
        config.validate()?;
        Ok(config)
    }

    pub fn validate(&self) -> anyhow::Result<()> {
        // 检查字段空值
        if self.feishu.app_id.trim().is_empty() {
            anyhow::bail!("feishu.app_id 不能为空");
        }

        if self.feishu.app_secret.trim().is_empty() {
            anyhow::bail!("feishu.app_secret 不能为空");
        }

        if self.legacy_rabbitmq.is_some() {
            anyhow::bail!(
                "请将旧 [rabbitmq] 迁移到 [plugins.feedback_manager.rabbitmq] 或 [plugins.rabbitmq_forwarder.rabbitmq]，配置对应开关并删除 message_format，详见 README"
            );
        }

        let feedback_config = &self.plugins.feedback_manager;
        let text_forwarder_config = &self.plugins.rabbitmq_forwarder;
        let forward_feedback = feedback_config.enabled && feedback_config.rabbitmq.enabled;
        if forward_feedback {
            feedback_config
                .rabbitmq
                .config
                .validate()
                .context("请检查 [plugins.feedback_manager.rabbitmq]")?;
        }
        if text_forwarder_config.enabled {
            text_forwarder_config
                .rabbitmq
                .validate()
                .context("请检查 [plugins.rabbitmq_forwarder.rabbitmq]")?;
        }
        if forward_feedback
            && text_forwarder_config.enabled
            && feedback_config
                .rabbitmq
                .config
                .same_queue(&text_forwarder_config.rabbitmq)?
        {
            anyhow::bail!("反馈转发和纯文本转发不能消费同一队列");
        }

        if self.bot.target_chat_id.trim().is_empty() {
            anyhow::bail!("bot.target_chat_id 不能为空");
        }

        if feedback_config.enabled {
            let yqwork_config = self
                .yqwork
                .as_ref()
                .ok_or_else(|| anyhow::anyhow!("启用反馈管理时，必须配置 [yqwork]"))?;

            if yqwork_config.base_url.trim().is_empty() {
                anyhow::bail!("yqwork.base_url 不能为空");
            }

            if yqwork_config.jwt_secret.trim().is_empty() {
                anyhow::bail!("yqwork.jwt_secret 不能为空")
            }
        }

        if self.database.path.trim().is_empty() {
            anyhow::bail!("database.path 不能为空")
        }

        for (chat_id, chat) in &self.access.chats {
            if chat_id.trim().is_empty() {
                anyhow::bail!("access.chats的群ID不能为空");
            }

            for plugin_id in &chat.plugins {
                if plugin_id.trim().is_empty() {
                    anyhow::bail!("群{chat_id}的插件名称不能为空");
                }
            }
        }

        Ok(())
    }

    // 将宿主配置转换为核心持有的群访问策略
    pub fn build_access_policy(&self) -> ChatAccessPolicy {
        let mut chats = HashMap::new();

        for (chat_id, chat) in &self.access.chats {
            chats.insert(chat_id.clone(), chat.plugins.clone());
        }

        ChatAccessPolicy::new(chats)
    }
}

#[cfg(test)]
mod tests {
    use super::{Config, PluginsConfig};

    // 仅用于内存中的配置解析，不加载文件或连接服务
    const ACCESS_TEST_BASE: &str = r#"
[feishu]
app_id = "test"
app_secret = "test"
[bot]
target_chat_id = "legacy-chat"
[database]
path = ":memory:"
[plugins.feedback_manager]
enabled = false
[plugins.rabbitmq_forwarder]
enabled = false
"#;

    #[test]
    fn access_is_required_and_explicit_empty_access_denies_all() -> anyhow::Result<()> {
        let error = toml::from_str::<Config>(ACCESS_TEST_BASE)
            .err()
            .expect("缺少 access 应报错");
        assert!(error.to_string().contains("access"));

        let config: Config = toml::from_str(&format!("{ACCESS_TEST_BASE}\n[access]\n"))?;
        config.validate()?;
        let policy = config.build_access_policy();
        assert!(!policy.allows_plugin("legacy-chat", "basic"));
        assert!(!policy.allows_plugin("unknown-chat", "basic"));
        Ok(())
    }

    #[test]
    fn access_policy_uses_only_explicit_chat_whitelists() -> anyhow::Result<()> {
        let config: Config = toml::from_str(&format!(
            "{ACCESS_TEST_BASE}\n[access.chats.chat_a]\nplugins = [\"basic\"]\n\
             [access.chats.chat_b]\nplugins = []\n"
        ))?;
        config.validate()?;
        let policy = config.build_access_policy();
        assert!(policy.allows_plugin("chat_a", "basic"));
        assert!(!policy.allows_plugin("chat_a", "feedback_manager"));
        assert!(!policy.allows_plugin("chat_b", "basic"));
        assert!(!policy.allows_plugin("legacy-chat", "basic"));
        Ok(())
    }

    #[test]
    fn feedback_manager_toggle_accepts_new_and_legacy_names() -> anyhow::Result<()> {
        for name in ["feedback_manager", "feedback"] {
            let config: PluginsConfig = toml::from_str(&format!("[{name}]\nenabled = false\n"))?;
            assert!(!config.feedback_manager.enabled);
            assert!(config.basic.enabled);
        }
        Ok(())
    }

    #[test]
    fn feedback_manager_toggle_rejects_duplicate_aliases() {
        let result = toml::from_str::<PluginsConfig>(
            "[feedback_manager]\nenabled = true\n[feedback]\nenabled = false\n",
        );
        assert!(result.is_err());
    }

    #[test]
    fn example_enables_only_feedback_queue() -> anyhow::Result<()> {
        let config: Config = toml::from_str(include_str!("../config.example.toml"))?;
        config.validate()?;
        assert!(config.plugins.feedback_manager.rabbitmq.enabled);
        assert!(!config.plugins.rabbitmq_forwarder.enabled);
        Ok(())
    }

    #[test]
    fn legacy_queue_requires_explicit_migration() -> anyhow::Result<()> {
        let config: Config = toml::from_str(&format!(
            "{ACCESS_TEST_BASE}\n[access]\n[rabbitmq]\nmessage_format = 'feedback'"
        ))?;
        assert!(config.validate().unwrap_err().to_string().contains("迁移"));
        Ok(())
    }

    #[test]
    fn only_active_queues_require_connection_settings() -> anyhow::Result<()> {
        let mut config: Config = toml::from_str(&format!("{ACCESS_TEST_BASE}\n[access]"))?;
        config.plugins.feedback_manager.rabbitmq.enabled = true;
        config.validate()?;
        config.plugins.rabbitmq_forwarder.enabled = true;
        assert!(
            config
                .validate()
                .unwrap_err()
                .to_string()
                .contains("rabbitmq_forwarder")
        );
        config.plugins.rabbitmq_forwarder.enabled = false;
        config.plugins.feedback_manager.enabled = true;
        assert!(
            config
                .validate()
                .unwrap_err()
                .to_string()
                .contains("feedback_manager")
        );
        config.plugins.feedback_manager.rabbitmq.enabled = false;
        assert!(
            config
                .validate()
                .unwrap_err()
                .to_string()
                .contains("yqwork")
        );
        Ok(())
    }

    #[test]
    fn duplicate_queue_ignores_credentials_and_connection_options() -> anyhow::Result<()> {
        let mut config: Config = toml::from_str(
            r#"
[feishu]
app_id = "test"
app_secret = "test"
[bot]
target_chat_id = "test-chat"
[database]
path = ":memory:"
[access]
[yqwork]
base_url = "https://example.invalid"
user_id = 0
jwt_secret = "test"
[plugins.feedback_manager.rabbitmq]
enabled = true
url = "amqp://a@example.invalid/%2f"
queue = "events"
[plugins.rabbitmq_forwarder]
enabled = true
[plugins.rabbitmq_forwarder.rabbitmq]
url = "amqp://b@example.invalid:5672/%2F?heartbeat=10"
queue = "events"
"#,
        )?;
        assert!(
            config
                .validate()
                .unwrap_err()
                .to_string()
                .contains("同一队列")
        );
        config.plugins.rabbitmq_forwarder.rabbitmq.url = "amqp://example.invalid/other".into();
        config.validate()?;
        config.plugins.rabbitmq_forwarder.rabbitmq.url = "amqp://example.invalid/%2f".into();
        config.plugins.rabbitmq_forwarder.rabbitmq.queue = "other".into();
        config.validate()?;
        Ok(())
    }
}
