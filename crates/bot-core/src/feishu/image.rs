use reqwest::{
    Client,
    multipart::{Form, Part},
};
use serde::Deserialize;

#[derive(Deserialize)]
struct ImageUploadResponse {
    code: i32,
    msg: String,
    data: Option<UploadedImage>,
}

#[derive(Deserialize)]
struct UploadedImage {
    image_key: String, // 将图片上传到飞书之后，飞书会分配一个编号，之后发送消息时引用这个编号就能发送图片
}

pub async fn upload_image(
    client: &Client,
    access_token: &str,
    image_data: Vec<u8>,
) -> anyhow::Result<String> {
    // 将字节包装进文件项
    let image_part = Part::bytes(image_data).file_name("image");

    // 构造表单
    let form = Form::new()
        .text("image_type", "message")
        .part("image", image_part);

    let post_response = client
        .post("https://open.feishu.cn/open-apis/im/v1/images")
        .bearer_auth(access_token)
        .multipart(form)
        .send()
        .await?
        .error_for_status()?;
    let image_upload_response = post_response.json::<ImageUploadResponse>().await?;

    if image_upload_response.code != 0 {
        anyhow::bail!(
            "图片上传失败，错误码: {}，原因: {}",
            image_upload_response.code,
            image_upload_response.msg
        );
    }
    let data = image_upload_response
        .data
        .ok_or_else(|| anyhow::anyhow!("上传图片响应缺少data"))?;
    if data.image_key.trim().is_empty() {
        anyhow::bail!("上传图片响应中的 image_key 为空");
    }

    Ok(data.image_key)
}

pub async fn download_image(client: &Client, url: &str) -> anyhow::Result<Vec<u8>> {
    let response = client.get(url).send().await?;

    let status = response.status();
    if !status.is_success() {
        anyhow::bail!("下载图片失败，HTTP状态: {status}");
    }

    let image_data = response.bytes().await?.to_vec();

    Ok(image_data)
}
