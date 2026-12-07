use tracing_subscriber::prelude::*;

pub fn init() -> anyhow::Result<tracing_appender::non_blocking::WorkerGuard> {
    // 定义日志过滤规则
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn,feishu_bot=info"));

    // 创建文件写入工具
    let file_appender = tracing_appender::rolling::RollingFileAppender::builder()
        .rotation(tracing_appender::rolling::Rotation::DAILY)
        .filename_prefix("feishu_bot")
        .filename_suffix("log")
        .max_log_files(14)
        .build("logs")?;

    // 后台写入器
    let (file_writer, guard) = tracing_appender::non_blocking(file_appender);

    let console_layer = tracing_subscriber::fmt::layer();

    let file_layer = tracing_subscriber::fmt::layer()
        .with_ansi(false)
        .with_writer(file_writer);

    tracing_subscriber::registry()
        .with(filter)
        .with(console_layer)
        .with(file_layer)
        .init();

    Ok(guard)
}
