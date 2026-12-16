use std::collections::HashMap;
use std::path::Path;

use serde::Deserialize;

use bot_core::access::ChatAccessPolicy;
pub use bot_core::config::FeishuConfig;
use bot_plugin_rabbitmq_forwarder::config::QueueMessageFormat;
pub use bot_plugin_rabbitmq_forwarder::config::RabbitMqConfig;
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

// 将所有插件的开启状态整理到一个config里面
#[derive(Deserialize, Default)]
#[serde(default)]
pub struct PluginsConfig {
    pub basic: PluginToggle,
    // 兼容已有配置中的旧插件标识
    #[serde(alias = "feedback")]
    pub feedback_manager: PluginToggle,
    pub rabbitmq_forwarder: PluginToggle,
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
    pub rabbitmq: Option<RabbitMqConfig>,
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

    pub(crate) fn requires_yqwork(&self) -> bool {
        self.plugins.feedback_manager.enabled
            || (self.plugins.rabbitmq_forwarder.enabled
                && self.rabbitmq.as_ref().is_some_and(|rabbitmq| {
                    matches!(rabbitmq.message_format, QueueMessageFormat::Feedback)
                }))
    }

    pub fn validate(&self) -> anyhow::Result<()> {
        // 检查字段空值
        if self.feishu.app_id.trim().is_empty() {
            anyhow::bail!("feishu.app_id 不能为空");
        }

        if self.feishu.app_secret.trim().is_empty() {
            anyhow::bail!("feishu.app_secret 不能为空");
        }

        if self.plugins.rabbitmq_forwarder.enabled {
            let rabbitmq = self
                .rabbitmq
                .as_ref()
                .ok_or_else(|| anyhow::anyhow!("转发插件已启用，必须配置 [rabbitmq]"))?;

            if rabbitmq.url.trim().is_empty() {
                anyhow::bail!("rabbitmq.url 不能为空");
            }

            if rabbitmq.queue.trim().is_empty() {
                anyhow::bail!("rabbitmq.queue 不能为空");
            }
        }

        if self.bot.target_chat_id.trim().is_empty() {
            anyhow::bail!("bot.target_chat_id 不能为空");
        }

        if self.requires_yqwork() {
            let yqwork = self
                .yqwork
                .as_ref()
                .ok_or_else(|| anyhow::anyhow!("启用反馈管理或反馈转发时，必须配置 [yqwork]"))?;

            if yqwork.base_url.trim().is_empty() {
                anyhow::bail!("yqwork.base_url 不能为空");
            }

            if yqwork.jwt_secret.trim().is_empty() {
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
    fn rabbitmq_config_required_only_when_forwarding_enabled() -> anyhow::Result<()> {
        let base = r#"
[feishu]
app_id = "test"
app_secret = "test"
[bot]
target_chat_id = "test-chat"
[database]
path = ":memory:"
[plugins.feedback_manager]
enabled = false
[access]
"#;
        let config: Config = toml::from_str(base)?;
        assert!(config.plugins.rabbitmq_forwarder.enabled);
        assert!(config.validate().is_err());

        let disabled: Config = toml::from_str(&format!(
            "{base}\n[plugins.rabbitmq_forwarder]\nenabled = false\n"
        ))?;
        assert!(disabled.rabbitmq.is_none());
        disabled.validate()?;

        let configured: Config = toml::from_str(&format!(
            "{base}\n[rabbitmq]\nurl = \"amqp://example.invalid\"\nqueue = \"test\"\n"
        ))?;
        configured.validate()?;

        let feedback_config = format!(
            "{base}\n[rabbitmq]\nurl = \"amqp://example.invalid\"\nqueue = \"test\"\nmessage_format = \"feedback\"\n"
        );
        let feedback: Config = toml::from_str(&feedback_config)?;
        let error = feedback.validate().unwrap_err();
        assert!(error.to_string().contains("[yqwork]"));

        let feedback: Config = toml::from_str(&format!(
            "{feedback_config}\n[yqwork]\nbase_url = \"https://example.invalid\"\nuser_id = 0\njwt_secret = \"test\"\n"
        ))?;
        feedback.validate()?;
        Ok(())
    }
}
