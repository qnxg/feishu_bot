use lapin::uri::AMQPUri;
use serde::Deserialize;

#[derive(Clone, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct RabbitMqConfig {
    pub url: String,
    pub queue: String,
}

impl RabbitMqConfig {
    fn uri(&self) -> anyhow::Result<AMQPUri> {
        self.url
            .parse()
            .map_err(|_| anyhow::anyhow!("RabbitMQ URL 格式错误"))
    }

    pub fn validate(&self) -> anyhow::Result<()> {
        if self.url.trim().is_empty() || self.queue.trim().is_empty() {
            anyhow::bail!("RabbitMQ 的 url 和 queue 不能为空");
        }
        self.uri()?;
        Ok(())
    }

    pub fn same_queue(&self, other: &Self) -> anyhow::Result<bool> {
        let a = self.uri()?;
        let b = other.uri()?;
        Ok(self.queue == other.queue
            && a.vhost == b.vhost
            && a.authority.host.eq_ignore_ascii_case(&b.authority.host)
            && a.authority.port == b.authority.port)
    }
}
