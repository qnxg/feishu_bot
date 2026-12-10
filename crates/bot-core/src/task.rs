use std::collections::HashMap;
use std::time::Duration;

use async_trait::async_trait;
use tokio::task::{Id, JoinSet};
use tokio_util::sync::CancellationToken;

// 常驻后台任务，由宿主统一启动和停止
#[async_trait]
pub trait BackgroundTask: Send + 'static {
    fn name(&self) -> &'static str;

    // 启动任务会移交所有权，直到收到取消信号之后完成收尾再返回
    async fn run(self: Box<Self>, shutdown: CancellationToken) -> anyhow::Result<()>;
}

// 任务注册表
pub struct TaskRegistry {
    tasks: Vec<Box<dyn BackgroundTask>>,
}

impl TaskRegistry {
    pub fn new() -> Self {
        TaskRegistry { tasks: vec![] }
    }

    // 检查重名并注册新任务
    pub fn register(&mut self, task: Box<dyn BackgroundTask>) -> anyhow::Result<()> {
        if self
            .tasks
            .iter()
            .any(|registered| registered.name() == task.name())
        {
            anyhow::bail!("任务出现重名错误：{}", task.name());
        } else {
            self.tasks.push(task);
            Ok(())
        }
    }

    // 一次性的取出方法（之后任务的所有权转交宿主）
    pub fn into_tasks(self) -> Vec<Box<dyn BackgroundTask>> {
        self.tasks
    }
}

// 任务退出信息
pub struct TaskExit {
    pub name: &'static str,
    pub result: anyhow::Result<()>,
}

// 启动已经注册的任务，每个任务记得使用独立的子取消信号
pub fn start_tasks(registry: TaskRegistry, shutdown: &CancellationToken) -> TaskManager {
    let mut tasks = TaskManager::new();
    for task in registry.into_tasks() {
        tasks.spawn(task, shutdown);
    }

    tasks
}

// 等待停机通知或首个任务退出
pub async fn wait_for_task_exit(
    tasks: &mut TaskManager,
    shutdown: &CancellationToken,
) -> anyhow::Result<()> {
    tokio::select! {
        biased;

        // 正常停机
        _ = shutdown.cancelled() => {
            Ok(())
        }

        // 不正常停机
        completed = tasks.join_next(), if !tasks.is_empty() => {
            match completed {
                // 管理器已将业务错误、panic 和中止统一为带名称的结果
                Some(exit) => {
                    match exit.result {
                        Ok(()) => {
                            anyhow::bail!("后台任务意外结束: {}", exit.name);
                        },
                        Err(error) => {
                            Err(error.context(format!(
                                "后台任务 {} 执行失败",
                                exit.name,
                            )))
                        }
                    }
                },
                None => {
                    anyhow::bail!("任务集合意外为空")
                }
            }
        }
    }
}

// 停机后收集全部剩余结果，返回收尾阶段遇到的第一个错误
pub async fn drain_tasks(tasks: &mut TaskManager) -> anyhow::Result<()> {
    let mut first_cleanup_error: Option<anyhow::Error> = None;

    while let Some(exit) = tasks.join_next().await {
        let error = match exit.result {
            Ok(()) => None,
            Err(error) => Some(error.context(format!("后台任务 {} 收尾失败", exit.name))),
        };

        // 记录错误
        if let Some(error) = error {
            tracing::warn!(error = %format_args!("{error:#}"), "后台任务收尾失败");

            if first_cleanup_error.is_none() {
                first_cleanup_error = Some(error);
            }
        }
    }

    match first_cleanup_error {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

// 请求停止并限时等待收尾；超时后中止剩余任务并回收结果
pub async fn stop_tasks(
    tasks: &mut TaskManager,
    shutdown: &CancellationToken,
    grace: Duration,
) -> anyhow::Result<()> {
    shutdown.cancel();

    let result = tokio::time::timeout(grace, drain_tasks(tasks)).await;

    match result {
        Ok(cleanup_result) => cleanup_result,
        Err(error) => {
            let names = tasks.pending_names();
            tracing::warn!(
                remaining_tasks = tasks.len(),
                task_names = ?names,
                grace_secs = grace.as_secs_f64(),
                "后台任务收尾超时，准备强制终止剩余任务"
            );

            tasks.abort_all();

            while tasks.join_next().await.is_some() {}
            Err(anyhow::Error::new(error).context(format!(
                "后台任务收尾超时，已请求中止剩余任务：{}",
                names.join(", ")
            )))
        }
    }
}

// 管理任务及其名称
pub struct TaskManager {
    tasks: JoinSet<TaskExit>,
    names: HashMap<Id, &'static str>,
}

impl TaskManager {
    pub fn new() -> Self {
        TaskManager {
            tasks: JoinSet::new(),
            names: HashMap::new(),
        }
    }

    // 启动任务，并记录其 ID 与名称，供退出和超时定位
    pub fn spawn(&mut self, task: Box<dyn BackgroundTask>, shutdown: &CancellationToken) {
        // 保存名称并创建子信号
        let name = task.name();
        let task_shutdown = shutdown.child_token();

        // 启动任务，保存返回的句柄
        let handle = self.tasks.spawn(async move {
            let result = task.run(task_shutdown).await;
            TaskExit { name, result }
        });

        // 登记id和名称
        self.names.insert(handle.id(), name);
    }

    // 回收任务结果，移除名称记录
    pub async fn join_next(&mut self) -> Option<TaskExit> {
        let completed = self.tasks.join_next_with_id().await;

        match completed {
            Some(Ok((id, exit))) => {
                self.names.remove(&id);
                Some(exit)
            }
            Some(Err(error)) => {
                let name = self.names.remove(&error.id()).unwrap_or("未登记任务");

                Some(TaskExit {
                    name,
                    result: Err(anyhow::Error::new(error)
                        .context(format!("后台任务 {name} panic 或被终止"))),
                })
            }
            None => None,
        }
    }

    // 判断任务集合是否为空
    pub fn is_empty(&self) -> bool {
        self.tasks.is_empty()
    }

    // 获取尚未回收的任务数量
    pub fn len(&self) -> usize {
        self.tasks.len()
    }

    // 请求中止全部任务，仍需 join_next 回收结果和名称记录
    pub fn abort_all(&mut self) {
        self.tasks.abort_all();
    }

    // 返回尚未回收的任务的名称快照，供收尾超时日志使用
    pub fn pending_names(&self) -> Vec<&'static str> {
        let mut names: Vec<&'static str> = self.names.values().copied().collect();
        names.sort_unstable();

        names
    }
}
