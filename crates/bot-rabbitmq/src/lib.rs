mod config;
pub use config::RabbitMqConfig;

use std::{io::ErrorKind as IoErrorKind, time::Duration};

use async_trait::async_trait;
use futures_util::StreamExt;
use lapin::{
    Channel, Connection, ConnectionProperties, Consumer, Error, ErrorKind,
    options::{BasicAckOptions, BasicConsumeOptions, BasicQosOptions},
    types::FieldTable,
};
use tokio_util::sync::CancellationToken;

// 建立与RabbitMQ的连接
pub async fn connect(url: &str) -> lapin::Result<(Connection, Channel)> {
    // 连接RabbitMQ
    let connection = Connection::connect(url, ConnectionProperties::default()).await?;

    // 创建通道
    let channel = connection.create_channel().await?;

    Ok((connection, channel))
}

// 创建消费者
pub async fn create_consumer(
    channel: &Channel,
    queue_name: &str,
    consumer_tag: &str,
) -> lapin::Result<Consumer> {
    // 限制未确认消息数量
    channel
        .basic_qos(
            1, // 最多一条未处理消息
            BasicQosOptions::default(),
        )
        .await?;

    let consumer = channel
        .basic_consume(
            queue_name.into(),              // 队列名
            consumer_tag.into(),            // 消费者标识
            BasicConsumeOptions::default(), // 消费选项
            FieldTable::default(),          // 额外参数
        )
        .await?;

    Ok(consumer)
}

// 允许重连的连接尝试
pub async fn connect_with_retry(
    url: &str,
    shutdown: &CancellationToken,
) -> anyhow::Result<Option<(Connection, Channel)>> {
    loop {
        let connect_result = tokio::select! {
            biased;
            _ = shutdown.cancelled() => {
                tracing::debug!("RabbitMQ连接被取消");
                return Ok(None);
            }

            result = connect(url) => { // 连接并保存当前连接尝试的结果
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
                    );
                } else {
                    return Err(error.into());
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
                Duration::from_secs(3)
            ) => {
                tracing::debug!("RabbitMQ重连等待结束");
            }
        }
    }
}

// 判断是否为值得重试的连接错误
fn is_retryable_connection_error(error: &Error) -> bool {
    match error.kind() {
        ErrorKind::IOError(io_error) => match io_error.kind() {
            IoErrorKind::ConnectionRefused
            | IoErrorKind::ConnectionReset
            | IoErrorKind::ConnectionAborted
            | IoErrorKind::TimedOut
            | IoErrorKind::BrokenPipe
            | IoErrorKind::Interrupted => true,
            _ => false,
        },
        _ => false,
    }
}

// 检查是否为值得重连的所有消费流错误
pub fn is_reconnectable_consumer_error(error: &Error) -> bool {
    if is_retryable_connection_error(error) {
        return true;
    }
    match error.kind() {
        ErrorKind::MissingHeartbeatError
        | ErrorKind::InvalidConnectionState(_)
        | ErrorKind::InvalidChannelState(..) => true,
        _ => false,
    }
}

// 处理一条消息；业务全部完成后才返回成功，由消费循环负责 ACK
#[async_trait]
pub trait QueueMessageHandler: Send {
    async fn handle(&mut self, data: &[u8]) -> anyhow::Result<()>;
}

// 消费流
pub async fn consume(
    mut consumer: Consumer,
    handler: &mut dyn QueueMessageHandler,
    shutdown: &CancellationToken,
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
                        // 业务全部成功后才确认消息，错误沿原路径返回
                        handler.handle(&delivery.data).await?;
                        if let Err(error) = delivery
                            .ack(BasicAckOptions::default())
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

                        tracing::info!("RabbitMQ消息确认完成");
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

pub enum ConsumeExit {
    Stopped,
    Reconnect,
}

#[cfg(test)]
mod tests {
    use super::*;

    struct UnusedHandler;

    #[async_trait]
    impl QueueMessageHandler for UnusedHandler {
        async fn handle(&mut self, _data: &[u8]) -> anyhow::Result<()> {
            panic!("停止状态下不应处理消息");
        }
    }

    #[tokio::test]
    async fn cancelled_service_skips_connection_and_processing() -> anyhow::Result<()> {
        let shutdown = CancellationToken::new();
        shutdown.cancel();
        let mut handler = UnusedHandler;
        run("invalid-url", "unused", "test", &mut handler, &shutdown).await
    }
}

// 管理一次完整消费服务，重连时复用业务处理器
pub async fn run(
    url: &str,
    queue_name: &str,
    consumer_tag: &str,
    handler: &mut dyn QueueMessageHandler,
    shutdown: &CancellationToken,
) -> anyhow::Result<()> {
    loop {
        // 获取 RabbitMQ 连接与通道
        let (connection, channel) = match connect_with_retry(url, shutdown).await? {
            Some(pair) => pair,
            None => {
                tracing::debug!("RabbitMQ连接被取消");
                return Ok(());
            }
        };

        // 进行消费
        let consume_result = match create_consumer(&channel, queue_name, consumer_tag).await {
            Ok(consumer) => {
                tracing::info!(
                    queue = %queue_name,
                    "开始消费RabbitMQ消息"
                );
                consume(consumer, handler, shutdown).await
            }
            Err(error) => {
                if is_reconnectable_consumer_error(&error) {
                    tracing::warn!(error = %error, "创建RabbitMQ消费者失败，准备重连");
                    Ok(ConsumeExit::Reconnect)
                } else {
                    Err(error.into())
                }
            }
        };

        // 保存退出结果
        let channel_close_result = channel.close(200, "shutdown".into()).await;
        let connection_close_result = connection.close(200, "shutdown".into()).await;

        // 检验关闭通道与连接关闭结果
        if let Err(error) = &channel_close_result {
            tracing::warn!(error = %error, "关闭RabbitMQ通道失败");
        }
        if let Err(error) = &connection_close_result {
            tracing::warn!(error = %error, "关闭RabbitMQ连接失败");
        }

        // 检验停机结果
        match consume_result {
            Ok(ConsumeExit::Stopped) => {
                // 正常停机
                channel_close_result?;
                connection_close_result?;
                tracing::info!("RabbitMQ转发已停止");
                return Ok(());
            }
            Ok(ConsumeExit::Reconnect) => {
                // 值得重连的非正常停机
                tracing::info!(retry_secs = 3, "等待重新连接RabbitMQ");
                // 等待三秒的同时继续监听关闭信号
                tokio::select! {
                    biased;

                    _ = shutdown.cancelled() => {
                        return Ok(());
                    }

                    _ = tokio::time::sleep(
                        Duration::from_secs(3)
                    ) => {
                        tracing::debug!("RabbitMQ重连等待结束");
                    }
                }
            }
            Err(error) => {
                // 致命错误
                return Err(error);
            }
        }
    }
}
