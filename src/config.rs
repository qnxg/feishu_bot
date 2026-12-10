use serde::Deserialize;
use std::path::Path;

pub use bot_core::config::FeishuConfig;
pub use bot_plugin_feedback_manager::config::YqworkConfig;
pub use bot_plugin_rabbitmq_forwarder::config::RabbitMqConfig;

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

#[cfg(test)]
mod tests {
    use super::{Config, PluginsConfig};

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
admin_open_ids = []
[database]
path = ":memory:"
[plugins.feedback_manager]
enabled = false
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
        Ok(())
    }
}

#[derive(Deserialize)]
pub struct Config {
    pub feishu: FeishuConfig,
    pub rabbitmq: Option<RabbitMqConfig>,
    pub bot: BotConfig,
    pub yqwork: Option<YqworkConfig>,
    pub database: DatabaseConfig,

    #[serde(default)]
    pub plugins: PluginsConfig,
}

#[derive(Deserialize)]
pub struct BotConfig {
    pub target_chat_id: String,
    pub admin_open_ids: Vec<String>,
}

#[derive(Deserialize)]
pub struct DatabaseConfig {
    pub path: String,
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

        if self.plugins.feedback_manager.enabled {
            let yqwork = self
                .yqwork
                .as_ref()
                .ok_or_else(|| anyhow::anyhow!("反馈插件已启用，必须配置 [yqwork]"))?;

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

        Ok(())
    }
}
