use sqlx::SqlitePool;

pub struct EventStorage {
    pool: SqlitePool,
}

impl EventStorage {
    pub async fn new(pool: SqlitePool) -> anyhow::Result<Self> {
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS received_event (
                event_key TEXT PRIMARY KEY,
                received_at INTEGER NOT NULL
            )",
        )
        .execute(&pool)
        .await?;

        Ok(EventStorage { pool })
    }

    // 登记事件，防止重复执行
    pub async fn claim_event(&self, event_key: &str) -> anyhow::Result<bool> {
        let result = sqlx::query(
            "INSERT INTO received_event (event_key, received_at)
            VALUES (?, ?)
            ON CONFLICT(event_key) DO NOTHING",
        )
        .bind(event_key)
        .bind(chrono::Utc::now().timestamp())
        .execute(&self.pool)
        .await?;

        Ok(result.rows_affected() == 1)
    }

    // 清理指定时间之前的事件记录
    pub async fn delete_received_events_before(&self, cutoff: i64) -> anyhow::Result<u64> {
        let result = sqlx::query(
            "DELETE FROM received_event
            WHERE received_at < ?",
        )
        .bind(cutoff)
        .execute(&self.pool)
        .await?;

        // 返回删除的行数
        Ok(result.rows_affected())
    }
}

#[cfg(test)]
mod tests {
    use super::EventStorage;
    use crate::database;

    #[tokio::test]
    async fn event_claim_rejects_duplicates() -> anyhow::Result<()> {
        let pool = database::open_database(":memory:").await?;
        let storage = EventStorage::new(pool).await?;

        // 验证重复事件将被忽略
        assert!(storage.claim_event("message:a").await?);
        assert!(!storage.claim_event("message:a").await?);
        assert!(storage.claim_event("message:b").await?);
        assert!(storage.claim_event("card:a").await?);
        assert!(!storage.claim_event("card:a").await?);

        Ok(())
    }

    #[tokio::test]
    async fn event_cleanup_preserves_recent_records() -> anyhow::Result<()> {
        let pool = database::open_database(":memory:").await?;
        let storage = EventStorage::new(pool).await?;

        sqlx::query(
            "INSERT INTO received_event (event_key, received_at)
            VALUES ('message:old', 100),
            ('message:boundary', 200),
            ('message:new', 300)",
        )
        .execute(&storage.pool)
        .await?;

        assert_eq!(storage.delete_received_events_before(200).await?, 1);

        assert!(storage.claim_event("message:old").await?);
        assert!(!storage.claim_event("message:boundary").await?);
        assert!(!storage.claim_event("message:new").await?);

        Ok(())
    }
}
