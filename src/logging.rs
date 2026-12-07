pub fn init() {
    // 定义日志过滤规则
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn,feishu_bot=info"));

    // 将规则安装至日志输出工具
    tracing_subscriber::fmt().with_env_filter(filter).init();
}
