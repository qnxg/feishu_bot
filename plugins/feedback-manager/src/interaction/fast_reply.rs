use async_trait::async_trait;
use bot_core::interaction::{CardActionContext, CardActionHandler, CardActionRegistry};
use bot_core::message::MessageContent;
use serde::Deserialize;
use serde_json::Value;

use crate::card;
use crate::storage::FeedbackStorage;

#[derive(Deserialize)]
#[serde(tag = "action")]
enum FastReplyAction {
    #[serde(rename = "fast_reply_list")]
    List { page: usize },
    #[serde(rename = "fast_reply_detail")]
    Detail {
        id: String,
        #[serde(default)]
        refresh: bool,
    },
    #[serde(rename = "fast_reply_edit")]
    Edit { id: String },
    #[serde(rename = "fast_reply_save")]
    Save { id: String },
}

struct FastReplyHandler {
    name: &'static str,
    storage: FeedbackStorage,
}

pub(super) fn register(
    registry: &mut CardActionRegistry,
    plugin_id: &'static str,
    storage: &FeedbackStorage,
) -> anyhow::Result<()> {
    for name in [
        "fast_reply_list",
        "fast_reply_detail",
        "fast_reply_edit",
        "fast_reply_save",
    ] {
        registry.register(
            plugin_id,
            Box::new(FastReplyHandler {
                name,
                storage: storage.clone(),
            }),
        )?;
    }
    Ok(())
}

enum CardResponse {
    Reply(Value),
    Update(Value),
}

#[async_trait]
impl CardActionHandler for FastReplyHandler {
    fn name(&self) -> &'static str {
        self.name
    }

    async fn handle(&self, ctx: &mut CardActionContext<'_>) -> anyhow::Result<()> {
        let action = serde_json::from_value(ctx.event.value.clone())?;
        let response = handle_action(&self.storage, action, ctx.event.form_value.as_ref()).await?;
        let message_id = &ctx.event.message_id;
        match response {
            CardResponse::Reply(card) => {
                ctx.feishu_client
                    .reply_message(message_id, &MessageContent::Card(card))
                    .await?;
            }
            CardResponse::Update(card) => ctx.feishu_client.update_card(message_id, &card).await?,
        }
        Ok(())
    }
}

async fn handle_action(
    storage: &FeedbackStorage,
    action: FastReplyAction,
    form: Option<&Value>,
) -> anyhow::Result<CardResponse> {
    use CardResponse::{Reply, Update};
    use FastReplyAction::*;
    match action {
        List { page } => {
            let replies = storage.list_fast_replies().await?;
            Ok(Update(card::fast_reply_list_card(&replies, page)?))
        }
        Detail { id, refresh } => {
            let detail = match storage.find_fast_reply(&id).await? {
                Some(content) => card::fast_reply_detail_card(&id, &content)?,
                None => missing_reply_card(&id)?,
            };
            Ok(if refresh {
                Update(detail)
            } else {
                Reply(detail)
            })
        }
        Edit { id } => {
            let edit = match storage.find_fast_reply(&id).await? {
                Some(content) => card::fast_reply_edit_card(&id, &content)?,
                None => missing_reply_card(&id)?,
            };
            Ok(Update(edit))
        }
        Save { id } => {
            let Some(content) = form
                .and_then(|value| value.get("content"))
                .and_then(Value::as_str)
                .filter(|text| !text.trim().is_empty())
            else {
                return Ok(Reply(card::alert_card(
                    card::AlertLevel::Warning,
                    &format!("快捷回复 · #{id}"),
                    "正文不能为空，请在原表单中重新输入。",
                )?));
            };
            // 保存输入原文，只有向工作台回复反馈时才展开 #快捷回复。
            if !storage.update_fast_reply(&id, content).await? {
                return Ok(Update(missing_reply_card(&id)?));
            }
            Ok(Update(card::fast_reply_detail_card(&id, content)?))
        }
    }
}

fn missing_reply_card(id: &str) -> anyhow::Result<Value> {
    card::alert_card(
        card::AlertLevel::Warning,
        &format!("未找到快捷回复 #{id}"),
        "该快捷回复可能已被删除，请使用「回复列表」查看最新内容。",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn button_action(columns: &Value, index: usize) -> FastReplyAction {
        let button = &columns[index]["elements"][0];
        serde_json::from_value(button["behaviors"][0]["value"].clone()).unwrap()
    }

    #[tokio::test]
    async fn browse_edit_cancel_and_save() -> anyhow::Result<()> {
        let storage =
            FeedbackStorage::new(bot_core::database::open_database(":memory:").await?).await?;
        for id in ["a", "b", "c", "d", "e", "验证码"] {
            storage.save_fast_reply(id, "第一行\n第二行").await?;
        }
        let list = card::fast_reply_list_card(&storage.list_fast_replies().await?, 1)?;
        let pagination = &list["body"]["elements"].as_array().unwrap().last().unwrap()["columns"];
        let CardResponse::Update(page) =
            handle_action(&storage, button_action(pagination, 2), None).await?
        else {
            panic!("翻页应更新列表")
        };
        let row = &page["body"]["elements"][0]["columns"];
        let CardResponse::Reply(detail) =
            handle_action(&storage, button_action(row, 1), None).await?
        else {
            panic!("详情应保留原列表")
        };
        let buttons = &detail["body"]["elements"][2]["columns"];
        let CardResponse::Update(edit) =
            handle_action(&storage, button_action(buttons, 0), None).await?
        else {
            panic!("修改应打开表单")
        };
        let form = &edit["body"]["elements"][0]["elements"];
        assert_eq!(form[0]["default_value"], "第一行\n第二行");
        assert_eq!(form[0]["name"], "content");
        let actions = &form[1]["columns"];
        let CardResponse::Update(cancelled) = handle_action(
            &storage,
            button_action(actions, 1),
            Some(&json!({"content":"不应保存"})),
        )
        .await?
        else {
            panic!("取消应回到详情")
        };
        assert_eq!(cancelled, detail);
        let CardResponse::Update(saved) = handle_action(
            &storage,
            button_action(actions, 0),
            Some(&json!({"content":"#原文"})),
        )
        .await?
        else {
            panic!("保存应回到详情")
        };
        assert_eq!(saved["body"]["elements"][0]["text"]["content"], "#原文");
        assert_eq!(
            storage.find_fast_reply("验证码").await?.as_deref(),
            Some("#原文")
        );
        storage.save_fast_reply("验证码", "新内容").await?;
        let CardResponse::Update(refreshed) =
            handle_action(&storage, button_action(buttons, 1), None).await?
        else {
            panic!("刷新应查询最新正文")
        };
        assert_eq!(
            refreshed["body"]["elements"][0]["text"]["content"],
            "新内容"
        );
        Ok(())
    }

    #[tokio::test]
    async fn blank_or_deleted_reply_is_not_written() -> anyhow::Result<()> {
        let storage =
            FeedbackStorage::new(bot_core::database::open_database(":memory:").await?).await?;
        storage.save_fast_reply("课表", "原文").await?;
        let save = || FastReplyAction::Save {
            id: "课表".into()
        };
        for input in [json!({}), json!({"content":" \n "})] {
            let CardResponse::Reply(warning) =
                handle_action(&storage, save(), Some(&input)).await?
            else {
                panic!("输入无效应保留表单")
            };
            assert_eq!(warning["header"]["template"], "yellow");
        }
        assert_eq!(
            storage.find_fast_reply("课表").await?.as_deref(),
            Some("原文")
        );
        storage.delete_fast_reply("课表").await?;
        let CardResponse::Update(warning) =
            handle_action(&storage, save(), Some(&json!({"content":"旧表单"}))).await?
        else {
            panic!("记录已删除应替换表单")
        };
        assert_eq!(warning["header"]["template"], "yellow");
        assert_eq!(storage.find_fast_reply("课表").await?, None);
        Ok(())
    }
}
