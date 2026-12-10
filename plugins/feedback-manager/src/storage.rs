use bot_feedback_common::FeedbackMessageStore;
use sqlx::SqlitePool;

#[derive(Clone)]
pub struct FeedbackStorage {
    pool: SqlitePool,
    messages: FeedbackMessageStore,
}

impl FeedbackStorage {
    pub async fn new(pool: SqlitePool) -> anyhow::Result<Self> {
        let messages = FeedbackMessageStore::new(pool.clone()).await?;

        // 建立快捷回复表
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS fast_reply (
                id TEXT PRIMARY KEY,
                content TEXT NOT NULL
            )",
        )
        .execute(&pool)
        .await?;

        Ok(Self { pool, messages })
    }

    pub async fn save_feedback_message(
        &self,
        chat_id: &str,
        message_id: &str,
        feedback_id: u32,
    ) -> anyhow::Result<()> {
        self.messages
            .save_feedback_message(chat_id, message_id, feedback_id)
            .await
    }

    pub async fn find_feedback_id(
        &self,
        chat_id: &str,
        message_id: &str,
    ) -> anyhow::Result<Option<u32>> {
        self.messages.find_feedback_id(chat_id, message_id).await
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
}

#[cfg(test)]
mod tests {
    use super::FeedbackStorage;
    use bot_core::database;

    #[tokio::test]
    async fn fast_reply_crud() -> anyhow::Result<()> {
        let pool = database::open_database(":memory:").await?;
        let storage = FeedbackStorage::new(pool).await?;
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
}
