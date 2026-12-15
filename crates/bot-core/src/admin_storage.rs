use sqlx::SqlitePool;

// 管理整个应用共用的管理员名单
pub struct AdminStorage {
    pool: SqlitePool,
}

impl AdminStorage {
    pub async fn new(pool: SqlitePool) -> anyhow::Result<Self> {
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS bot_admin (
                open_id TEXT NOT NULL PRIMARY KEY,
                name TEXT NOT NULL
            )",
        )
        .execute(&pool)
        .await?;

        Ok(AdminStorage { pool })
    }

    pub async fn is_admin(&self, open_id: &str) -> anyhow::Result<bool> {
        let result = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(
                SELECT 1 FROM bot_admin WHERE open_id = ?
            )",
        )
        .bind(open_id)
        .fetch_one(&self.pool)
        .await?;

        Ok(result)
    }

    // 仅供本地初始化入口使用
    pub async fn init_first_admin(&self, open_id: &str, name: &str) -> anyhow::Result<bool> {
        if open_id.trim().is_empty() {
            anyhow::bail!("管理员 open_id 不能为空");
        }
        if name.trim().is_empty() {
            anyhow::bail!("管理员名称不能为空");
        }

        let result = sqlx::query(
            "INSERT INTO bot_admin (open_id, name)
            SELECT ?, ?
            WHERE NOT EXISTS (
                SELECT 1 FROM bot_admin
            )",
        )
        .bind(open_id)
        .bind(name)
        .execute(&self.pool)
        .await?;

        Ok(result.rows_affected() == 1)
    }

    pub async fn add_admin(&self, open_id: &str, name: &str) -> anyhow::Result<bool> {
        if open_id.trim().is_empty() {
            anyhow::bail!("管理员 open_id 不能为空");
        }
        if name.trim().is_empty() {
            anyhow::bail!("管理员名称不能为空");
        }

        let result = sqlx::query(
            "INSERT INTO bot_admin (open_id, name)
            VALUES (?, ?)
            ON CONFLICT(open_id) DO NOTHING",
        )
        .bind(open_id)
        .bind(name)
        .execute(&self.pool)
        .await?;

        Ok(result.rows_affected() == 1)
    }

    pub async fn has_admin(&self) -> anyhow::Result<bool> {
        let exists = sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM bot_admin)")
            .fetch_one(&self.pool)
            .await?;
        Ok(exists)
    }
}

#[cfg(test)]
mod tests {
    use super::AdminStorage;
    use crate::database;

    #[tokio::test]
    async fn first_admin_initialization_requires_an_empty_table() -> anyhow::Result<()> {
        // 仅使用内存数据库，不读取运行配置或访问真实服务
        let pool = database::open_database(":memory:").await?;
        let storage = AdminStorage::new(pool.clone()).await?;

        for invalid in ["", " \t\n"] {
            assert!(
                storage
                    .init_first_admin(invalid, "首位管理员")
                    .await
                    .is_err()
            );
            assert!(
                storage
                    .init_first_admin("first-user", invalid)
                    .await
                    .is_err()
            );
        }
        assert!(!storage.is_admin("first-user").await?);
        assert!(storage.init_first_admin("first-user", "首位管理员").await?);
        assert!(storage.is_admin("first-user").await?);

        assert!(!storage.init_first_admin("first-user", "新名字").await?);
        assert!(
            !storage
                .init_first_admin("second-user", "第二位用户")
                .await?
        );
        assert!(!storage.is_admin("second-user").await?);
        let admins: Vec<(String, String)> = sqlx::query_as("SELECT open_id, name FROM bot_admin")
            .fetch_all(&pool)
            .await?;
        assert_eq!(
            admins,
            vec![("first-user".to_string(), "首位管理员".to_string())]
        );

        pool.close().await;
        Ok(())
    }

    #[tokio::test]
    async fn first_admin_initialization_preserves_existing_admins() -> anyhow::Result<()> {
        let pool = database::open_database(":memory:").await?;
        let storage = AdminStorage::new(pool.clone()).await?;
        assert!(storage.add_admin("existing-user", "已有管理员").await?);
        assert!(!storage.init_first_admin("new-user", "新用户").await?);
        assert!(storage.is_admin("existing-user").await?);
        assert!(!storage.is_admin("new-user").await?);

        pool.close().await;
        Ok(())
    }

    #[tokio::test]
    async fn admin_membership_and_duplicate_addition() -> anyhow::Result<()> {
        let pool = database::open_database(":memory:").await?;
        let storage = AdminStorage::new(pool.clone()).await?;

        assert!(!storage.is_admin("test-user").await?);
        assert!(storage.add_admin("test-user", "测试管理员").await?);
        assert!(storage.is_admin("test-user").await?);

        let name: String = sqlx::query_scalar("SELECT name FROM bot_admin WHERE open_id = ?")
            .bind("test-user")
            .fetch_one(&pool)
            .await?;
        assert_eq!(name, "测试管理员");

        // 重复添加不应覆盖原来保存的姓名
        assert!(!storage.add_admin("test-user", "另一个名字").await?);
        let name: String = sqlx::query_scalar("SELECT name FROM bot_admin WHERE open_id = ?")
            .bind("test-user")
            .fetch_one(&pool)
            .await?;
        assert_eq!(name, "测试管理员");
        assert!(!storage.is_admin("other-user").await?);

        for invalid in ["", " \t\n"] {
            assert!(storage.add_admin(invalid, "测试管理员").await.is_err());
            assert!(
                storage
                    .add_admin("invalid-name-user", invalid)
                    .await
                    .is_err()
            );
        }
        assert!(!storage.is_admin("invalid-name-user").await?);
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM bot_admin")
            .fetch_one(&pool)
            .await?;
        assert_eq!(count, 1);

        pool.close().await;
        Ok(())
    }
}
