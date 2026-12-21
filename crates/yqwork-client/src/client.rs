use reqwest::Client;

use super::{
    auth,
    models::{ApiResponse, FeedbackDetail, FeedbackPage, FeedbackReply},
};
use crate::config::YqworkConfig;

#[derive(Clone)]
pub struct YqworkClient {
    http: Client, // 复用HTTP连接
    config: YqworkConfig,
}

impl YqworkClient {
    pub fn new(config: YqworkConfig) -> anyhow::Result<Self> {
        // 建立易千工作台客户端
        let http_client = Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .redirect(reqwest::redirect::Policy::none())
            .build()?;

        Ok(Self {
            http: http_client,
            config,
        })
    }

    pub async fn get_feedback_detail(&self, id: u32) -> anyhow::Result<Option<FeedbackDetail>> {
        let token = auth::generate_token(&self.config)?;

        let url = format!(
            "{}/feedback/{id}",
            self.config.base_url.trim_end_matches('/')
        );

        // 获得响应并解析，得到工作台业务响应
        let response = self
            .http
            .get(url)
            .header("Authorization", token)
            .send()
            .await?
            .error_for_status()?;
        let response = response.json::<ApiResponse<FeedbackDetail>>().await?;

        if response.code != 200 {
            anyhow::bail!(
                "工作台业务出现错误，错误码：{}; {}",
                response.code,
                response.msg
            );
        }
        Ok(response.data)
    }

    pub async fn get_feedback_detail_with_retry(
        &self,
        id: u32,
    ) -> anyhow::Result<Option<FeedbackDetail>> {
        Self::retry_lookup(|| self.get_feedback_detail(id)).await
    }

    pub async fn get_feedback_replies_with_retry(
        &self,
        id: u32,
    ) -> anyhow::Result<Vec<FeedbackReply>> {
        Self::retry_lookup(|| self.get_feedback_replies(id)).await
    }

    async fn retry_lookup<T, F>(request: impl Fn() -> F) -> anyhow::Result<T>
    where
        F: Future<Output = anyhow::Result<T>>,
    {
        // 单次请求最多等待三秒
        let attempt_timeout = std::time::Duration::from_secs(3);
        for delay_secs in [1, 2] {
            let result = tokio::time::timeout(attempt_timeout, request()).await;

            match result {
                Ok(Ok(feedback)) => return Ok(feedback),
                Ok(Err(error)) if !is_retryable_lookup_error(&error) => return Err(error),
                Ok(Err(_)) | Err(_) => {
                    tokio::time::sleep(std::time::Duration::from_secs(delay_secs)).await;
                }
            }
        }

        tokio::time::timeout(attempt_timeout, request()).await?
    }

    // 查看已回复的反馈的回复详情
    pub async fn get_feedback_replies(&self, id: u32) -> anyhow::Result<Vec<FeedbackReply>> {
        let token = auth::generate_token(&self.config)?;

        let url = format!(
            "{}/feedback/{id}/msg",
            self.config.base_url.trim_end_matches('/')
        );

        // 获得响应并解析，得到工作台业务响应
        let response = self
            .http
            .get(url)
            .header("Authorization", token)
            .send()
            .await?
            .error_for_status()?;
        let response = response.json::<ApiResponse<Vec<FeedbackReply>>>().await?;

        if response.code != 200 {
            anyhow::bail!(
                "工作台业务出现错误，错误码：{}; {}",
                response.code,
                response.msg
            );
        }
        response
            .data
            .ok_or_else(|| anyhow::anyhow!("回复列表响应缺少data"))
    }

    pub async fn update_feedback_status(
        &self,
        id: u32,
        status: u32,
    ) -> anyhow::Result<FeedbackDetail> {
        let token = auth::generate_token(&self.config)?;

        let url = format!(
            "{}/feedback/{id}",
            self.config.base_url.trim_end_matches('/')
        );

        // 获得响应并解析，得到工作台业务响应
        let response = self
            .http
            .put(url)
            .header("Authorization", token)
            .json(&serde_json::json!({ "status": status }))
            .send()
            .await?
            .error_for_status()?;
        let response = response.json::<ApiResponse<FeedbackDetail>>().await?;

        if response.code != 200 {
            anyhow::bail!("更新反馈状态失败：{},{}", response.code, response.msg);
        }

        response
            .data
            .ok_or_else(|| anyhow::anyhow!("更新反馈状态响应缺少 data"))
    }

    // 调用工作台回复API
    pub async fn add_feedback_reply(&self, id: u32, content: &str) -> anyhow::Result<u32> {
        // 添加反馈回复，返回回复记录id
        let token = auth::generate_token(&self.config)?;

        let url = format!(
            "{}/feedback/{id}/msg",
            self.config.base_url.trim_end_matches('/')
        );

        // 获得响应并解析，得到工作台业务响应
        let response = self
            .http
            .post(url)
            .header("Authorization", token)
            .json(&serde_json::json!({
                "typ": "comment",
                "msg": content,
            }))
            .send()
            .await?
            .error_for_status()?;
        let response = response.json::<ApiResponse<u32>>().await?;

        if response.code != 200 {
            anyhow::bail!(
                "工作台业务出现错误，错误码：{}; {}",
                response.code,
                response.msg
            );
        }

        response
            .data
            .ok_or_else(|| anyhow::anyhow!("新增反馈回复时,响应缺少data"))
    }

    // 获取指定状态的反馈列表
    pub async fn get_feedback_list(
        &self,
        status: u32,
        page: u32,
        page_size: u32,
    ) -> anyhow::Result<FeedbackPage> {
        if page == 0 || page_size == 0 {
            anyhow::bail!("查询反馈列表时page和page_size不能为0");
        }

        let token = auth::generate_token(&self.config)?;

        let url = format!("{}/feedback", self.config.base_url.trim_end_matches('/'));

        // 获得响应并解析，得到工作台业务响应
        let response = self
            .http
            .get(url)
            .query(&[("status", status), ("page", page), ("pageSize", page_size)])
            .header("Authorization", token)
            .send()
            .await?
            .error_for_status()?;
        let response = response.json::<ApiResponse<FeedbackPage>>().await?;

        if response.code != 200 {
            anyhow::bail!(
                "工作台业务出现错误，错误码：{}; {}",
                response.code,
                response.msg
            );
        }
        response
            .data
            .ok_or_else(|| anyhow::anyhow!("反馈列表响应缺少data"))
    }
}

fn is_retryable_lookup_error(error: &anyhow::Error) -> bool {
    let Some(request_error) = error.downcast_ref::<reqwest::Error>() else {
        return false;
    };

    if request_error.is_connect()
        || request_error.is_timeout()
        || request_error
            .status()
            .is_some_and(|status| status.is_server_error())
    {
        return true;
    }

    false
}
