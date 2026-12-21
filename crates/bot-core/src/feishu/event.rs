use anyhow::Error;
use feishu_ws::{Event, Handler, State};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::client::FeishuClient;
use crate::access::ChatAccessPolicy;
use crate::admin_storage::AdminStorage;
use crate::command::{self, CommandRegistry};
use crate::config::FeishuConfig;
use crate::event_storage::EventStorage;
use crate::interaction::{self, CardActionRegistry, IncomingCardAction};
use crate::message::{IncomingMessage, MessageContent};

// 事件处理器
struct EventPrinter<'a> {
    // 群权限策略
    access_policy: &'a ChatAccessPolicy,
    // 指令消息发送端
    message_tx: mpsc::Sender<IncomingEvent>,
}

// 转交给业务处理的事件
pub(crate) enum IncomingEvent {
    Message(IncomingMessage),
    CardAction(IncomingCardAction),
}

// 处理事件与连接状态
impl Handler for EventPrinter<'_> {
    // 处理每一次监听到的事件
    fn on_event(&self, event: Event) {
        // 检查卡片按钮回调
        match parse_card_action(&event) {
            Ok(Some(incoming_action)) => {
                if !self.access_policy.contains_chat(&incoming_action.chat_id) {
                    return;
                }
                tracing::debug!(
                    event_id = %incoming_action.event_id,
                    message_id = %incoming_action.message_id,
                    chat_id = %incoming_action.chat_id,
                    sender_open_id = %incoming_action.sender_open_id,
                    action = ?incoming_action.action,
                    "收到卡片交互"
                );
                if let Err(error) = self
                    .message_tx
                    .try_send(IncomingEvent::CardAction(incoming_action))
                {
                    tracing::warn!(error = %error, "卡片交互转交失败，事件已丢弃");
                }
                return;
            }
            Ok(None) => {}
            Err(error) => {
                tracing::warn!(error = %format_args!("{error:#}"), "解析卡片交互失败");
                return;
            }
        }

        match parse_message(&event) {
            Ok(Some(incoming_message)) => {
                // 忽略未配置群的消息
                if !self.access_policy.contains_chat(&incoming_message.chat_id) {
                    return;
                }
                tracing::debug!(
                    message_id = %incoming_message.message_id,
                    chat_id = %incoming_message.chat_id,
                    sender_open_id = %incoming_message.sender_open_id,
                    parent_message_id = ?incoming_message.parent_message_id,
                    "收到文字消息"
                );
                // 转交消息，通道满或关闭时丢弃并记录错误
                if let Err(error) = self
                    .message_tx
                    .try_send(IncomingEvent::Message(incoming_message))
                {
                    tracing::warn!(error = %error, "文字消息转交失败，事件已丢弃");
                }
            }
            Ok(None) => {}
            Err(error) => {
                tracing::warn!(error = %format_args!("{error:#}"), "解析文字消息失败");
            }
        }
    }

    fn on_state(&self, state: State) {
        match state {
            State::Connecting => tracing::info!("正在连接飞书"),
            State::Connected => tracing::info!("飞书长连接已建立"),
            State::Disconnected(reason) => {
                tracing::warn!(reason = %reason, "飞书长连接未连接");
            }
        }
    }
}

// 同时运行长连接与指令处理
pub(super) async fn listen(
    feishu_config: &FeishuConfig,
    shutdown: &CancellationToken,
    storage: &EventStorage,
    command_registry: &CommandRegistry,
    card_registry: &CardActionRegistry,
    access_policy: &ChatAccessPolicy,
    admin_storage: &AdminStorage,
) -> anyhow::Result<()> {
    // 创建长连接客户端
    let ws_config = feishu_ws::Config::new(
        feishu_config.app_id.clone(),
        feishu_config.app_secret.clone(),
    );
    let ws_client = feishu_ws::Client::new(ws_config)?;

    // 用内部通道转交消息，最多暂存32条
    let (message_tx, message_rx) = mpsc::channel::<IncomingEvent>(32);

    // 创建处理器
    let handler = EventPrinter {
        access_policy,
        message_tx,
    };

    // 复用回复客户端的HTTP连接和凭据缓存
    let mut feishu_client = FeishuClient::new(FeishuConfig {
        app_id: feishu_config.app_id.clone(),
        app_secret: feishu_config.app_secret.clone(),
    })?;

    let listener_shutdown = shutdown.child_token();

    // 创建两个Future，由下方select同时推动执行
    let running = ws_client.run(&handler, listener_shutdown.cancelled());
    let commands = process_events(
        message_rx,
        &mut feishu_client,
        &listener_shutdown,
        storage,
        command_registry,
        card_registry,
        access_policy,
        admin_storage,
    );

    tokio::pin!(running);
    tokio::pin!(commands);

    tokio::select! {
        running_result = &mut running => {
            // 长连接结束，通知指令处理停止并等待当前指令完成
            listener_shutdown.cancel();
            let command_result = commands.await;

            // 优先返回长连接的错误
            running_result?;
            command_result?;

            return Ok(());
        }
        command_result = &mut commands => {
            // 指令处理结束，通知长连接停止并等待收尾
            listener_shutdown.cancel();
            let running_result = running.await;

            // 优先返回指令处理的错误
            command_result?;
            running_result?;

            return Ok(());
        }
    }
}

// 提取收到的文字消息
fn parse_message(event: &Event) -> anyhow::Result<Option<IncomingMessage>> {
    match event.event_type() {
        Some("im.message.receive_v1") => {
            match event
                .payload
                .pointer("/event/message/message_type")
                .and_then(|value| value.as_str())
            {
                Some("text") => {
                    // 提取消息标识、发送者与正文
                    let message_id = event
                        .payload
                        .pointer("/event/message/message_id")
                        .and_then(|value| value.as_str())
                        .ok_or_else(|| anyhow::anyhow!("消息事件缺少字段 message_id"))?;

                    let chat_id = event
                        .payload
                        .pointer("/event/message/chat_id")
                        .and_then(|value| value.as_str())
                        .ok_or_else(|| anyhow::anyhow!("消息事件缺少字段 chat_id"))?;

                    let sender_open_id = event
                        .payload
                        .pointer("/event/sender/sender_id/open_id")
                        .and_then(|value| value.as_str())
                        .ok_or_else(|| anyhow::anyhow!("消息事件缺少字段 sender_id/open_id"))?;

                    let content = event
                        .payload
                        .pointer("/event/message/content")
                        .and_then(|value| value.as_str())
                        .ok_or_else(|| anyhow::anyhow!("消息事件缺少字段 content"))?;

                    let parent_message_id = event
                        .payload
                        .pointer("/event/message/parent_id")
                        .and_then(|value| value.as_str())
                        .map(str::to_owned);

                    // 将正文JSON解析为文字内容
                    let message_content: MessageContent = serde_json::from_str(content)?;
                    let text = match message_content {
                        MessageContent::Text { text } => text,
                        MessageContent::Image { .. } => {
                            anyhow::bail!("消息正文识别为文字，却试图输出图片");
                        }
                        MessageContent::Card(_) => {
                            anyhow::bail!("消息正文识别为文字，却试图输出卡片");
                        }
                    };
                    let incoming_message = IncomingMessage {
                        message_id: message_id.to_owned(),
                        chat_id: chat_id.to_owned(),
                        sender_open_id: sender_open_id.to_owned(),
                        text: text,
                        parent_message_id,
                    };
                    Ok(Some(incoming_message))
                }
                Some(_) => Ok(None),
                None => {
                    anyhow::bail!("缺少字符串字段 message_type")
                }
            }
        }
        _ => Ok(None),
    }
}

// 解析按钮行为
fn parse_card_action(event: &Event) -> anyhow::Result<Option<IncomingCardAction>> {
    if event.event_type() != Some("card.action.trigger") {
        return Ok(None);
    }

    // 获取
    let message_id = event
        .payload
        .pointer("/event/context/open_message_id")
        .and_then(|value| value.as_str())
        .ok_or_else(|| anyhow::anyhow!("卡片回调缺少message_id"))?
        .to_string();

    let chat_id = event
        .payload
        .pointer("/event/context/open_chat_id")
        .and_then(|value| value.as_str())
        .ok_or_else(|| anyhow::anyhow!("卡片回调缺少chat_id"))?
        .to_string();

    let sender_open_id = event
        .payload
        .pointer("/event/operator/open_id")
        .and_then(|value| value.as_str())
        .ok_or_else(|| anyhow::anyhow!("卡片回调缺少open_id"))?
        .to_string();

    let value = event
        .payload
        .pointer("/event/action/value")
        .ok_or_else(|| anyhow::anyhow!("卡片回调缺少value"))?;

    let action = value
        .get("action")
        .and_then(|value| value.as_str())
        .ok_or_else(|| anyhow::anyhow!("卡片回调缺少字符串字段 action"))?
        .to_owned();

    let event_id = event
        .payload
        .pointer("/header/event_id")
        .and_then(|value| value.as_str())
        .ok_or_else(|| anyhow::anyhow!("卡片回调缺少event_id"))?
        .to_owned();

    let form_value = event.payload.pointer("/event/action/form_value").cloned();

    let incoming_action = IncomingCardAction {
        message_id,
        chat_id,
        sender_open_id,
        action,
        event_id,
        value: value.clone(),
        form_value,
    };

    Ok(Some(incoming_action))
}

// 依次接收监听到的事件并执行指令
pub(crate) async fn process_events(
    mut message_rx: mpsc::Receiver<IncomingEvent>,
    feishu_client: &mut FeishuClient,
    shutdown: &CancellationToken,
    storage: &EventStorage,
    command_registry: &CommandRegistry,
    card_registry: &CardActionRegistry,
    access_policy: &ChatAccessPolicy,
    admin_storage: &AdminStorage,
) -> anyhow::Result<()> {
    // 每小时清理过期事件(每一小时触发一次清理)
    let mut cleanup_timer = tokio::time::interval(std::time::Duration::from_secs(60 * 60));
    cleanup_timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    loop {
        tokio::select! {
            // 同时就绪时优先停止
            biased;

            _ = shutdown.cancelled() => {
                return Ok(());
            }

            _ = cleanup_timer.tick() => {
                // 计算截止时间并清理过期事件(每次清理事件触发将清理一周前的过期事件)
                let cutoff = chrono::Utc::now().timestamp() - 7 * 24 * 60 * 60;
                match storage.delete_received_events_before(cutoff).await {
                    Ok(count) => {
                        if count > 0 {
                            tracing::info!(count, "已清理过期事件");
                        }
                    },
                    Err(error) => {
                        tracing::warn!(error = %format_args!("{error:#}"), "清理过期事件失败");
                    }
                }
            }

            item = message_rx.recv() => {
                match item {
                    Some(IncomingEvent::Message(incoming_message)) => {
                        if let Some(command) = command::parse_command(&incoming_message.text) {
                            // 跳过重复消息
                            let event_key = format!("message: {}", incoming_message.message_id);
                            if !storage.claim_event(&event_key).await? {
                                tracing::debug!(event_key = %event_key, "跳过重复消息");
                                continue;
                            }

                            if let Err(error) = command::execute_command(
                                command_registry,
                                feishu_client,
                                &incoming_message,
                                &command.name,
                                &command.args,
                                access_policy,
                                admin_storage,
                            )
                            .await {
                                report_operation_error(
                                    feishu_client,
                                    &incoming_message.message_id,
                                    &command.name, &error
                                ).await;
                            } else {
                                tracing::info!(
                                    command = %command.name,
                                    message_id = %incoming_message.message_id,
                                    chat_id = %incoming_message.chat_id,
                                    "指令处理完成"
                                );
                            }
                        }
                    },
                    Some(IncomingEvent::CardAction(incoming_action)) => {
                        // 跳过重复消息
                        let event_key = format!("card:{}", incoming_action.event_id);
                        if !storage.claim_event(&event_key).await? {
                            tracing::debug!(event_key = %event_key, "跳过重复卡片事件");
                            continue;
                        }

                        if let Err(error) = interaction::execute_card_action(
                            card_registry,
                            feishu_client,
                            &incoming_action,
                            access_policy,
                            admin_storage,
                        ).await {
                            report_operation_error(
                                feishu_client,
                                &incoming_action.message_id,
                                incoming_action.action.as_str(),
                                &error
                            ).await;
                        } else {
                            tracing::info!(
                                operation = incoming_action.action.as_str(),
                                event_id = %incoming_action.event_id,
                                message_id = %incoming_action.message_id,
                                "卡片操作完成"
                            );
                        }
                    },
                    None => {
                        anyhow::bail!("内部消息通道已关闭");
                    }
                }
            }
        }
    }
}

// 出现错误时发送错误信息
async fn report_operation_error(
    feishu_client: &mut FeishuClient,
    message_id: &str,
    operation: &str,
    error: &Error,
) {
    tracing::error!(
        operation,
        message_id,
        error = %format_args!("{error:#}"),
        "操作失败"
    );
    let error_message_content = MessageContent::Text {
        text: format!("执行{operation}时发生错误，请查看日志了解详情"),
    };

    if let Err(notice_error) = feishu_client
        .reply_message(message_id, &error_message_content)
        .await
    {
        tracing::warn!(
            operation,
            message_id,
            error = %format_args!("{notice_error:#}"),
            "错误提示发送失败"
        );
    }
}
