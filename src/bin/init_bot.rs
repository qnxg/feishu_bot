use anyhow::Context;
use bot_core::{admin_storage::AdminStorage, database};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let content = std::fs::read_to_string("config.toml").context("无法打开 config.toml")?;
    let config = toml::from_str::<InitConfig>(&content)
        .map_err(|_| anyhow::anyhow!("无法读取 config.toml 中的 database.path"))?;

    let database_path = &config.database.path;
    if database_path.trim().is_empty() {
        anyhow::bail!("database.path 不能为空");
    }

    let pool = database::open_database(database_path).await?;

    init_admin_interactive(&pool).await?;

    Ok(())
}

#[derive(serde::Deserialize)]
struct InitConfig {
    database: DatabaseConfig,
}

#[derive(serde::Deserialize)]
struct DatabaseConfig {
    path: String,
}

fn read_required_line(prompt: &str) -> anyhow::Result<String> {
    println!("{prompt}");
    let mut input = String::new();
    std::io::stdin().read_line(&mut input)?;
    let input = input.trim();

    if input.is_empty() {
        anyhow::bail!("输入不能为空");
    }

    Ok(input.to_string())
}

async fn init_admin_interactive(pool: &sqlx::SqlitePool) -> anyhow::Result<()> {
    let storage = AdminStorage::new(pool.clone()).await?;
    if storage.has_admin().await? {
        println!("已有管理员，跳过此项");
        return Ok(());
    }

    let open_id = read_required_line("输入首位管理员的 open_id")?;
    let name = read_required_line("输入首位管理员的姓名")?;

    // 等待输入期间可能有另一个初始化进程先完成写入
    if storage.init_first_admin(&open_id, &name).await? {
        println!("管理员初始化成功");
    } else {
        println!("已有管理员，跳过此项");
    }

    Ok(())
}
