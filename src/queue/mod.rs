use futures_util::StreamExt;
use tokio_util::sync::CancellationToken;

mod message;

// 建立与RabbitMQ的连接
pub async fn connect(
    config: &crate::config::RabbitMqConfig,
) -> lapin::Result<(lapin::Connection, lapin::Channel)> {
    // 连接RabbitMQ
    let connection =
        lapin::Connection::connect(&config.url, lapin::ConnectionProperties::default()).await?;

    // 创建通道
    let channel = connection.create_channel().await?;

    Ok((connection, channel))
}

// 创建消费者
pub async fn create_consumer(
    channel: &lapin::Channel,
    queue_name: &str,
) -> lapin::Result<lapin::Consumer> {
    // 限制未确认消息数量
    channel
        .basic_qos(
            1, // 最多一条未处理消息
            lapin::options::BasicQosOptions::default(),
        )
        .await?;

    let consumer = channel
        .basic_consume(
            queue_name.into(),                              // 队列名
            "feishu_bot_relay".into(),                      // 消费者标识
            lapin::options::BasicConsumeOptions::default(), // 消费选项
            lapin::types::FieldTable::default(),            // 额外参数
        )
        .await?;

    Ok(consumer)
}

// 消费流
pub async fn consume(
    mut consumer: lapin::Consumer,
    feishu_client: &mut crate::feishu::client::FeishuClient,
    chat_id: &str,
    shutdown: &CancellationToken,
    storage: &crate::storage::Storage,
    message_format: crate::config::QueueMessageFormat,
) -> anyhow::Result<ConsumeExit> {
    // 设置退出事件监听

    loop {
        tokio::select! {
            biased;

            _ = shutdown.cancelled() => {
                tracing::debug!("队列消费收到停止信号");
                return Ok(ConsumeExit::Stopped);
            }

            item = consumer.next() => {
                match item {
                    Some(result) => {
                        // 提取消息deliver，在此我们需要其中的 data正文，并使用ack()确认投递完成
                        let delivery = match result {
                            Ok(delivery) => {
                                delivery
                            }
                            Err(error) => {
                                if is_reconnectable_consumer_error(&error) {
                                    tracing::warn!(error = %error, "RabbitMQ消费流异常，准备重连");
                                    return Ok(ConsumeExit::Reconnect);
                                }
                                else {
                                    return Err(error.into());
                                }
                            },
                        };
                        // 解析消息内容及可选的反馈id
                        let (content, feedback_id) = message::prepare_message(&delivery.data, message_format)?;
                        let receipt = feishu_client.send_message(chat_id, &content).await?;

                        // 反馈消息保存关联后再ack
                        if let Some(feedback_id) = feedback_id {
                            storage
                                .save_feedback_message(chat_id, &receipt.message_id, feedback_id)
                                .await?;
                        }
                        if let Err(error) = delivery
                            .ack(lapin::options::BasicAckOptions::default())
                            .await {
                                // 若ack错误检查是否为值得重试的错误
                                if is_reconnectable_consumer_error(&error) {
                                    tracing::warn!(error = %error, "RabbitMQ消息确认失败，准备重连");
                                    return Ok(ConsumeExit::Reconnect);
                                }
                                else {
                                    return Err(error.into());
                                }
                            };

                            tracing::info!(
                                message_id = %receipt.message_id,
                                feedback_id = ?feedback_id,
                                "队列消息转发完成"
                            )
                    },
                    None => {
                        tracing::warn!("RabbitMQ消费流结束，准备重连");
                        return Ok(ConsumeExit::Reconnect);
                    }
                }
            }
        }
    }
}

// 允许重连的连接尝试
pub async fn connect_with_retry(
    config: &crate::config::RabbitMqConfig,
    shutdown: &CancellationToken,
) -> anyhow::Result<Option<(lapin::Connection, lapin::Channel)>> {
    loop {
        let connect_result = tokio::select! {
            biased;
            _ = shutdown.cancelled() => {
                tracing::debug!("RabbitMQ连接被取消");
                return Ok(None);
            }

            result = connect(config) => { // 连接并保存当前连接尝试的结果
                result
            }
        };

        // 检查连接情况
        match connect_result {
            Ok(pair) => {
                tracing::info!("RabbitMQ连接成功");
                return Ok(Some(pair));
            }
            Err(error) => {
                if is_retryable_connection_error(&error) {
                    tracing::warn!(
                        error = %error,
                        retry_sec = 3,
                        "RabbitMQ连接失败，等待重试"
                    ); // 这里有点难懂，是判断可以继续连接后，继续往下走↓
                } else {
                    return Err(error.into()); // 得到无法重连的错误后直接返回，不继续执行下方的内容
                }
            }
        }

        // 等待三秒的同时继续监听关闭信号
        tokio::select! {
            biased;

            _ = shutdown.cancelled() => {
                return Ok(None);
            }

            _ = tokio::time::sleep(
                std::time::Duration::from_secs(3)
            ) => {
                tracing::debug!("RabbitMQ重连等待结束");
            }
        }
    }
}

// 判断是否为值得重试的连接错误
fn is_retryable_connection_error(error: &lapin::Error) -> bool {
    match error.kind() {
        lapin::ErrorKind::IOError(io_error) => match io_error.kind() {
            std::io::ErrorKind::ConnectionRefused
            | std::io::ErrorKind::ConnectionReset
            | std::io::ErrorKind::ConnectionAborted
            | std::io::ErrorKind::TimedOut
            | std::io::ErrorKind::BrokenPipe
            | std::io::ErrorKind::Interrupted => true,
            _ => false,
        },
        _ => false,
    }
}

// 检查是否为值得重连的所有消费流错误
pub(crate) fn is_reconnectable_consumer_error(error: &lapin::Error) -> bool {
    if is_retryable_connection_error(error) {
        return true;
    }
    match error.kind() {
        lapin::ErrorKind::MissingHeartbeatError
        | lapin::ErrorKind::InvalidConnectionState(_)
        | lapin::ErrorKind::InvalidChannelState(..) => true,
        _ => false,
    }
}

pub enum ConsumeExit {
    Stopped,
    Reconnect,
}
