pub struct Storage {
    // 数据库连接池
    pool: sqlx::SqlitePool,
}

impl Storage {
    // 打开数据库并创建关联表
    pub async fn open(path: &str) -> anyhow::Result<Self> {
        let options = sqlx::sqlite::SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true);
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await?;

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS feedback_message (
                chat_id TEXT NOT NULL,
                message_id TEXT NOT NULL,
                feedback_id INTEGER NOT NULL,
                PRIMARY KEY (chat_id, message_id)
            )",
        )
        .execute(&pool)
        .await?;

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS fast_reply (
                id TEXT PRIMARY KEY,
                content TEXT NOT NULL
            )",
        )
        .execute(&pool)
        .await?;

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS received_event (
                event_key TEXT PRIMARY KEY,
                received_at INTEGER NOT NULL
            )",
        )
        .execute(&pool)
        .await?;

        Ok(Self { pool })
    }

    pub async fn save_feedback_message(
        &self,
        chat_id: &str,
        message_id: &str,
        feedback_id: u32,
    ) -> anyhow::Result<()> {
        sqlx::query(
            "INSERT INTO feedback_message (chat_id, message_id, feedback_id)
            VALUES (?, ?, ?)
            ON CONFLICT(chat_id, message_id)
            DO UPDATE SET feedback_id = excluded.feedback_id",
        )
        .bind(chat_id)
        .bind(message_id)
        .bind(i64::from(feedback_id))
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    // 由于工作台业务使用u32，而SQLite使用i64，所以这里频繁的转换feedback_id的类型
    pub async fn find_feedback_id(
        &self,
        chat_id: &str,
        message_id: &str,
    ) -> anyhow::Result<Option<u32>> {
        let find_result = sqlx::query_scalar::<_, i64>(
            "
            SELECT feedback_id
            FROM feedback_message
            WHERE chat_id = ? AND message_id = ?",
        )
        .bind(chat_id)
        .bind(message_id)
        .fetch_optional(&self.pool)
        .await?;

        match find_result {
            Some(id) => Ok(Some(u32::try_from(id)?)),
            None => Ok(None),
        }
    }

    // 新增或更新快捷回复
    pub async fn save_fast_reply(&self, id: &str, content: &str) -> anyhow::Result<()> {
        sqlx::query(
            "
            INSERT INTO fast_reply (id, content)
            VALUES (?, ?)
            ON CONFLICT(id)
            DO UPDATE SET content = excluded.content",
        )
        .bind(id)
        .bind(content)
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    // 按id查询正文
    pub async fn find_fast_reply(&self, id: &str) -> anyhow::Result<Option<String>> {
        let content =
            sqlx::query_scalar::<_, String>("SELECT content FROM fast_reply WHERE id = ?")
                .bind(id)
                .fetch_optional(&self.pool)
                .await?;

        Ok(content)
    }

    // 删除快捷回复，返回是否删除了记录
    pub async fn delete_fast_reply(&self, id: &str) -> anyhow::Result<bool> {
        let result = sqlx::query("DELETE FROM fast_reply WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;

        Ok(result.rows_affected() > 0)
    }

    // 按id排序获取快捷回复列表
    pub async fn list_fast_replies(&self) -> anyhow::Result<Vec<(String, String)>> {
        let replies =
            sqlx::query_as::<_, (String, String)>("SELECT id, content FROM fast_reply ORDER BY id")
                .fetch_all(&self.pool)
                .await?;

        Ok(replies)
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
    use super::Storage;

    #[tokio::test]
    async fn fast_reply_crud() -> anyhow::Result<()> {
        let storage = Storage::open(":memory:").await?;
        assert!(storage.list_fast_replies().await?.is_empty());
        assert_eq!(storage.find_fast_reply("鸡蛋").await?, None);
        assert!(!storage.delete_fast_reply("鸡蛋").await?);

        storage.save_fast_reply("鸡蛋", "西红柿炒鸡蛋").await?;
        storage.save_fast_reply("1", "第一条").await?;
        let content = "西红柿炒西红柿。\n鸡蛋炒鸡蛋。";
        storage.save_fast_reply("鸡蛋", content).await?;
        assert_eq!(
            storage.find_fast_reply("鸡蛋").await?.as_deref(),
            Some(content)
        );
        assert_eq!(
            storage.list_fast_replies().await?,
            vec![
                ("1".to_string(), "第一条".to_string()),
                ("鸡蛋".to_string(), content.to_string()),
            ]
        );

        assert!(storage.delete_fast_reply("鸡蛋").await?);
        assert_eq!(storage.find_fast_reply("鸡蛋").await?, None);
        assert!(!storage.delete_fast_reply("鸡蛋").await?);
        assert_eq!(storage.list_fast_replies().await?.len(), 1);
        storage.pool.close().await;
        Ok(())
    }

    #[tokio::test]
    async fn feedback_message_survives_reopen() -> anyhow::Result<()> {
        let path = "/tmp/feishu-message-test.db";

        let storage = Storage::open(path).await?;

        // 保存与查找正常使用
        storage
            .save_feedback_message("chat_a", "message_a", 114514)
            .await?;
        assert_eq!(
            storage.find_feedback_id("chat_a", "message_a").await?,
            Some(114514)
        );

        // 同一消息id在其他群中没有关联
        assert_eq!(storage.find_feedback_id("chat_b", "message_a").await?, None);

        // 重复保存时更新原关联
        storage
            .save_feedback_message("chat_a", "message_a", 114514)
            .await?;
        assert_eq!(
            storage.find_feedback_id("chat_a", "message_a").await?,
            Some(114514)
        );
        storage.pool.close().await;

        // 重新打开后仍能读取已保存的关联
        let reopened = Storage::open(path).await?;
        assert_eq!(
            reopened.find_feedback_id("chat_a", "message_a").await?,
            Some(114514)
        );
        reopened.pool.close().await;

        // 清理测试数据库
        std::fs::remove_file(path)?;

        Ok(())
    }

    #[tokio::test]
    async fn event_claim_rejects_duplicates() -> anyhow::Result<()> {
        let storage = Storage::open(":memory:").await?;

        // 验证重复时间将被忽略
        assert!(storage.claim_event("message:a").await?);
        assert!(!storage.claim_event("message:a").await?);
        assert!(storage.claim_event("message:b").await?);
        assert!(storage.claim_event("card:a").await?);
        assert!(!storage.claim_event("card:a").await?);

        Ok(())
    }

    #[tokio::test]
    async fn event_cleanup_preserves_recent_records() -> anyhow::Result<()> {
        let storage = Storage::open(":memory:").await?;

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
