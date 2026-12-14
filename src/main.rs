mod config;
mod logging;
mod plugins;

use std::path::Path;
use std::time::Duration;

use bot_core::{
    admin_storage::AdminStorage,
    database,
    event_storage::EventStorage,
    feishu::{client::FeishuClient, task::FeishuEventTask},
    task,
};
use tokio_util::sync::CancellationToken;

use config::Config;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // 初始化日志
    let _log_guard = logging::init()?;
    // 加载各项配置
    let config = Config::load(Path::new("config.toml"))?;
    tracing::info!("配置加载成功");

    // 创建停止开关
    let shutdown = CancellationToken::new();

    // 准备共享数据库、事件存储和已启用插件
    let pool = database::open_database(&config.database.path).await?;
    let event_storage = EventStorage::new(pool.clone()).await?;
    let (command_registry, card_registry, mut task_registry) =
        plugins::build_registry(&config, &pool).await?;
    let admin_storage = AdminStorage::new(pool.clone()).await?;

    // 创建各群的插件权限政策
    let access_policy = config.build_access_policy();

    // 飞书事件任务由宿主直接注册，接管已完成注册的指令和卡片注册表
    let event_task = FeishuEventTask::new(
        config.feishu.clone(),
        event_storage,
        command_registry,
        card_registry,
        access_policy,
        admin_storage,
    );
    task_registry.register(Box::new(event_task))?;

    // 统一启动框架任务和插件任务
    let mut tasks = task::start_tasks(task_registry, &shutdown);

    // 等待停机信号或任一后台任务意外退出
    let (run_result, service_name) = tokio::select! {
        result = task::wait_for_task_exit(&mut tasks, &shutdown) => {
            (result, "后台任务")
        }
        signal_result = tokio::signal::ctrl_c() => {
            tracing::info!("收到停止信号，等待程序结束");
            (signal_result.map_err(anyhow::Error::from), "停机信号")
        }
    };

    shutdown.cancel();

    // 故障通知与收尾并行，避免通知阻碍任务管理器的停机期限
    let notice = async {
        if let Err(error) = &run_result {
            tracing::error!(error = %format_args!("{error:#}"), service = service_name, "运行异常");
            match tokio::time::timeout(
                Duration::from_secs(5),
                notify_failure(&config, service_name),
            )
            .await
            {
                Ok(Err(error)) => {
                    tracing::warn!(error = %format_args!("{error:#}"), "故障通知发送失败");
                }
                Err(error) => {
                    tracing::warn!(error = %error, "故障通知发送超时");
                }
                _ => {}
            }
        }
    };
    let (cleanup_result, ()) = tokio::join!(
        task::stop_tasks(&mut tasks, &shutdown, Duration::from_secs(10)),
        notice,
    );

    if let Err(error) = &cleanup_result {
        tracing::warn!(error = %error, "后台任务收尾时出现错误");
    }

    run_result?;
    cleanup_result?;

    tracing::info!("机器人正常停止");
    Ok(())
}

async fn notify_failure(config: &Config, service_name: &str) -> anyhow::Result<()> {
    // 创建客户端并发送故障通知
    let mut feishu_client_temp = FeishuClient::new(config.feishu.clone())?;
    let notice = format!("{service_name}异常结束，机器人即将下线，请检查运行日志");

    feishu_client_temp
        .send_text(&config.bot.target_chat_id, &notice)
        .await?;
    Ok(())
}
