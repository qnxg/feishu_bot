use crate::feishu::auth::fetch_access_token;

pub struct FeishuClient {
    http: reqwest::Client,
    config: crate::config::FeishuConfig,
    cached_token: Option<CachedToken>,
}

struct CachedToken {
    value: String,
    refresh_at: std::time::Instant,
}

impl FeishuClient {
    // 构建客户端，实例化客户端对象
    pub fn new(config: crate::config::FeishuConfig) -> anyhow::Result<Self> {
        let http_client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .redirect(reqwest::redirect::Policy::none())
            .build()?;

        Ok(Self {
            http: http_client,
            config,
            cached_token: None,
        })
    }

    // 查找凭据缓存
    fn cached_access_token(&self) -> Option<&str> {
        match self.cached_token.as_ref() {
            None => None,
            Some(cached_token) => {
                if std::time::Instant::now() < cached_token.refresh_at {
                    Some(cached_token.value.as_str())
                } else {
                    None
                }
            }
        }
    }

    // 刷新凭据缓存
    async fn refresh_access_token(&mut self) -> anyhow::Result<()> {
        // 发送请求并取得响应
        tracing::debug!("正在获取新凭证");
        let mut refresh_at = std::time::Instant::now();
        let token_response = fetch_access_token(&self.http, &self.config).await?;

        // 计算更新时间
        let expire = token_response
            .expire
            .ok_or_else(|| anyhow::anyhow!("飞书响应缺少 expire"))?;
        refresh_at += std::time::Duration::from_secs(expire / 2); // 刷新缓存的时间为到期时间的一半

        // 获取最新凭据
        let value = token_response
            .tenant_access_token
            .ok_or_else(|| anyhow::anyhow!("刷新凭据缓存，返回的凭据为空"))?;

        self.cached_token = Some(CachedToken { value, refresh_at });

        Ok(())
    }

    // 获取凭据(组织缓存的查找和刷新)
    async fn get_access_token(&mut self) -> anyhow::Result<String> {
        match self.cached_access_token() {
            Some(token) => {
                tracing::debug!("凭证缓存命中");
                Ok(token.to_string())
            }
            None => {
                self.refresh_access_token().await?;
                Ok(self
                    .cached_access_token()
                    .ok_or_else(|| anyhow::anyhow!("凭据刷新后仍不可用"))?
                    .to_string())
            }
        }
    }

    // 安排消息发送
    pub async fn send_text(
        &mut self,
        chat_id: &str,
        text: &str,
    ) -> anyhow::Result<crate::feishu::message::MessageReceipt> {
        let access_token = self.get_access_token().await?;
        crate::feishu::message::send_text(&self.http, &access_token, chat_id, text).await
    }

    // 发送不同类型的群消息
    pub async fn send_message(
        &mut self,
        chat_id: &str,
        content: &crate::feishu::message::MessageContent,
    ) -> anyhow::Result<crate::feishu::message::MessageReceipt> {
        let access_token = self.get_access_token().await?;
        crate::feishu::message::send_message(&self.http, &access_token, chat_id, content).await
    }

    // 调用消息回复
    pub async fn reply_message(
        &mut self,
        message_id: &str,
        content: &crate::feishu::message::MessageContent,
    ) -> anyhow::Result<crate::feishu::message::MessageReceipt> {
        let access_token = self.get_access_token().await?;
        crate::feishu::message::reply_message(&self.http, &access_token, message_id, content).await
    }

    pub async fn update_card(
        &mut self,
        message_id: &str,
        card: &serde_json::Value,
    ) -> anyhow::Result<()> {
        let access_token = self.get_access_token().await?;
        crate::feishu::message::update_card(&self.http, &access_token, message_id, card).await
    }

    // 调用图片上传
    pub async fn upload_image(&mut self, image_data: Vec<u8>) -> anyhow::Result<String> {
        let access_token = self.get_access_token().await?;
        crate::feishu::image::upload_image(&self.http, &access_token, image_data).await
    }

    // 下载图片
    pub async fn download_image(&self, url: &str) -> anyhow::Result<Vec<u8>> {
        super::image::download_image(&self.http, url).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::FeishuConfig;

    #[test]
    fn expire_token_is_not_reused() {
        // 创建测试客户端
        let feishu_config_test = FeishuConfig {
            app_id: "test-app".to_string(),
            app_secret: "test-secret".to_string(),
        };
        let mut client_test = FeishuClient::new(feishu_config_test).expect("创建测试客户端失败");
        client_test.cached_token = Some(CachedToken {
            value: "test".to_string(),
            refresh_at: std::time::Instant::now(),
        });

        let result = client_test.cached_access_token();
        assert!(result.is_none());
    }
}
