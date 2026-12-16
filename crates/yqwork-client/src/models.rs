use chrono::NaiveDateTime;
use serde::Deserialize;

#[derive(Deserialize)]
pub struct ApiResponse<T> {
    pub code: u32,
    pub msg: String,
    pub data: Option<T>,
}

// 反馈的详细信息
#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct FeedbackDetail {
    pub id: u32,                   // 问题id
    pub desc: String,              // 问题描述
    pub contact: Option<String>,   // 联系方式
    pub img_url: Option<String>,   // 附图地址
    pub stu_id: Option<String>,    // 学号
    pub created_at: NaiveDateTime, // 创建时间
    pub updated_at: NaiveDateTime, // 更新时间
    pub status: u32, // 后端状态值 --> `0` 待确认、`1` 已确认等待处理、`2` 正在处理、`3` 已关闭
}

// 反馈回复
#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct FeedbackReply {
    pub id: u32, // 回复记录id
    pub typ: String,
    pub msg: Option<String>,       // 回复正文
    pub stu_id: String,            // 工作台回复者的学号
    pub feedback_id: u32,          // 所属问题id
    pub created_at: NaiveDateTime, // 回复时间
}

// 反馈概览
#[derive(Deserialize)]
pub struct FeedbackPage {
    pub count: u32,                // 符合筛选条件的总反馈数
    pub rows: Vec<FeedbackDetail>, // 当前页的反馈
}
