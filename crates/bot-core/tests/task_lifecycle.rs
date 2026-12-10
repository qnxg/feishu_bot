use std::future;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use bot_core::task::{self, BackgroundTask, TaskRegistry};
use tokio::sync::Notify;
use tokio::time;
use tokio_util::sync::CancellationToken;

#[derive(Clone, Copy)]
enum Behavior {
    ReturnOk,
    ReturnError,
    Panic,
    GracefulStop,
    FailOnStop,
    IgnoreStop,
}

// 观察模拟任务何时启动、完成收尾及释放资源
#[derive(Default)]
struct Probe {
    started: Notify,
    cleaned: AtomicBool,
    dropped: AtomicBool,
}

struct MockTask {
    name: &'static str,
    behavior: Behavior,
    probe: Arc<Probe>,
}

impl MockTask {
    fn new(name: &'static str, behavior: Behavior) -> (Box<Self>, Arc<Probe>) {
        let probe = Arc::new(Probe::default());
        let task = Box::new(Self {
            name,
            behavior,
            probe: Arc::clone(&probe),
        });
        (task, probe)
    }
}

impl Drop for MockTask {
    fn drop(&mut self) {
        self.probe.dropped.store(true, Ordering::SeqCst);
    }
}

#[async_trait]
impl BackgroundTask for MockTask {
    fn name(&self) -> &'static str {
        self.name
    }

    async fn run(self: Box<Self>, shutdown: CancellationToken) -> anyhow::Result<()> {
        self.probe.started.notify_one();

        match self.behavior {
            Behavior::ReturnOk => Ok(()),
            Behavior::ReturnError => anyhow::bail!("模拟业务错误"),
            Behavior::Panic => panic!("模拟任务 panic"),
            Behavior::GracefulStop => {
                shutdown.cancelled().await;
                self.probe.cleaned.store(true, Ordering::SeqCst);
                Ok(())
            }
            Behavior::FailOnStop => {
                shutdown.cancelled().await;
                anyhow::bail!("模拟收尾错误")
            }
            Behavior::IgnoreStop => future::pending().await,
        }
    }
}

#[test]
fn rejects_duplicate_task_names() -> anyhow::Result<()> {
    let mut registry = TaskRegistry::new();
    registry.register(MockTask::new("test.same", Behavior::ReturnOk).0)?;
    let error = registry
        .register(MockTask::new("test.same", Behavior::ReturnError).0)
        .unwrap_err();
    assert!(format!("{error:#}").contains("test.same"));
    assert_eq!(registry.into_tasks().len(), 1);
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn empty_registry_waits_until_cancelled() -> anyhow::Result<()> {
    let shutdown = CancellationToken::new();
    let mut tasks = task::start_tasks(TaskRegistry::new(), &shutdown);

    // 空集合不应被误判为后台任务意外退出
    assert!(
        time::timeout(
            Duration::from_secs(1),
            task::wait_for_task_exit(&mut tasks, &shutdown),
        )
        .await
        .is_err()
    );

    shutdown.cancel();
    task::wait_for_task_exit(&mut tasks, &shutdown).await?;
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn unexpected_success_is_reported_as_failure() -> anyhow::Result<()> {
    let shutdown = CancellationToken::new();
    let mut registry = TaskRegistry::new();
    registry.register(MockTask::new("test.early_exit", Behavior::ReturnOk).0)?;
    let mut tasks = task::start_tasks(registry, &shutdown);
    let error = time::timeout(
        Duration::from_secs(1),
        task::wait_for_task_exit(&mut tasks, &shutdown),
    )
    .await?
    .unwrap_err();
    let message = format!("{error:#}");
    assert!(message.contains("意外结束"));
    assert!(message.contains("test.early_exit"));
    assert!(tasks.is_empty());
    assert!(tasks.pending_names().is_empty());
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn reports_original_error_and_task_name() -> anyhow::Result<()> {
    let shutdown = CancellationToken::new();
    let mut registry = TaskRegistry::new();
    registry.register(MockTask::new("test.error", Behavior::ReturnError).0)?;
    let mut tasks = task::start_tasks(registry, &shutdown);
    let error = time::timeout(
        Duration::from_secs(1),
        task::wait_for_task_exit(&mut tasks, &shutdown),
    )
    .await?
    .unwrap_err();
    let message = format!("{error:#}");
    assert!(message.contains("test.error"));
    assert!(message.contains("模拟业务错误"));
    assert!(tasks.pending_names().is_empty());
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn panic_retains_task_identity() -> anyhow::Result<()> {
    let shutdown = CancellationToken::new();
    let mut registry = TaskRegistry::new();
    registry.register(MockTask::new("test.panic", Behavior::Panic).0)?;
    let mut tasks = task::start_tasks(registry, &shutdown);
    let error = time::timeout(
        Duration::from_secs(1),
        task::wait_for_task_exit(&mut tasks, &shutdown),
    )
    .await?
    .unwrap_err();
    let message = format!("{error:#}");
    assert!(message.contains("test.panic"));
    assert!(message.contains("模拟任务 panic"));
    assert!(tasks.is_empty());
    assert!(tasks.pending_names().is_empty());
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn stop_waits_for_cooperative_cleanup() -> anyhow::Result<()> {
    let shutdown = CancellationToken::new();
    let mut registry = TaskRegistry::new();
    let (mock, probe) = MockTask::new("test.graceful", Behavior::GracefulStop);
    registry.register(mock)?;
    let mut tasks = task::start_tasks(registry, &shutdown);
    probe.started.notified().await;

    task::stop_tasks(&mut tasks, &shutdown, Duration::from_secs(1)).await?;

    assert!(shutdown.is_cancelled());
    assert!(probe.cleaned.load(Ordering::SeqCst));
    assert!(probe.dropped.load(Ordering::SeqCst));
    assert!(tasks.is_empty());
    assert!(tasks.pending_names().is_empty());
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn cleanup_error_does_not_skip_other_tasks() -> anyhow::Result<()> {
    let shutdown = CancellationToken::new();
    let mut registry = TaskRegistry::new();
    let (fail, failed_probe) = MockTask::new("test.bad_cleanup", Behavior::FailOnStop);
    let (ok, ok_probe) = MockTask::new("test.good_cleanup", Behavior::GracefulStop);
    registry.register(fail)?;
    registry.register(ok)?;
    let mut tasks = task::start_tasks(registry, &shutdown);

    let error = task::stop_tasks(&mut tasks, &shutdown, Duration::from_secs(1))
        .await
        .unwrap_err();
    let message = format!("{error:#}");
    assert!(message.contains("test.bad_cleanup"));
    assert!(message.contains("模拟收尾错误"));
    assert!(failed_probe.dropped.load(Ordering::SeqCst));
    assert!(ok_probe.cleaned.load(Ordering::SeqCst));
    assert!(ok_probe.dropped.load(Ordering::SeqCst));
    assert!(tasks.is_empty());
    assert!(tasks.pending_names().is_empty());
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn timeout_aborts_and_reports_only_unfinished_tasks() -> anyhow::Result<()> {
    let shutdown = CancellationToken::new();
    let mut registry = TaskRegistry::new();
    let (stuck, stuck_probe) = MockTask::new("test.stuck", Behavior::IgnoreStop);
    let (ok, ok_probe) = MockTask::new("test.finished", Behavior::GracefulStop);
    registry.register(stuck)?;
    registry.register(ok)?;
    let mut tasks = task::start_tasks(registry, &shutdown);
    stuck_probe.started.notified().await;
    ok_probe.started.notified().await;

    let error = task::stop_tasks(&mut tasks, &shutdown, Duration::from_secs(10))
        .await
        .unwrap_err();
    let message = format!("{error:#}");
    assert!(message.contains("收尾超时"));
    assert!(message.contains("test.stuck"));
    assert!(!message.contains("test.finished"));
    assert!(ok_probe.cleaned.load(Ordering::SeqCst));
    assert!(stuck_probe.dropped.load(Ordering::SeqCst));
    assert!(tasks.is_empty());
    assert!(tasks.pending_names().is_empty());
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn abort_keeps_name_until_result_is_reaped() -> anyhow::Result<()> {
    let shutdown = CancellationToken::new();
    let mut registry = TaskRegistry::new();
    let (mock, probe) = MockTask::new("test.aborted", Behavior::IgnoreStop);
    registry.register(mock)?;
    let mut tasks = task::start_tasks(registry, &shutdown);
    probe.started.notified().await;
    tasks.abort_all();

    assert_eq!(tasks.pending_names(), ["test.aborted"]);
    let exit = time::timeout(Duration::from_secs(1), tasks.join_next())
        .await?
        .unwrap();
    assert_eq!(exit.name, "test.aborted");
    assert!(exit.result.is_err());
    assert!(probe.dropped.load(Ordering::SeqCst));
    assert!(tasks.pending_names().is_empty());
    Ok(())
}
