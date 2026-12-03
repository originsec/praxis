use anyhow::Result;
use chrono::Utc;
use common::{
    OrchestratorSessionDetail, OrchestratorSessionMessage, OrchestratorSessionSummary,
};

use super::Database;
use super::exec::{DbRow, db_args};

const DEFAULT_SESSION_LIST_LIMIT: usize = 50;
const MAX_SESSION_LIST_LIMIT: usize = 500;

impl Database {
    pub async fn upsert_orchestrator_session(
        &self,
        session_id: &str,
        client_id: &str,
        provider: Option<&str>,
        model: Option<&str>,
        status: &str,
    ) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        let sql = "INSERT INTO orchestrator_sessions (
                session_id, client_id, provider, model, status, created_at, updated_at
            ) VALUES ($1, $2, $3, $4, $5, $6, $7)
            ON CONFLICT(session_id) DO UPDATE SET
                client_id = $2,
                provider = COALESCE($3, orchestrator_sessions.provider),
                model = COALESCE($4, orchestrator_sessions.model),
                status = $5,
                updated_at = $7";

        self.db_execute(
            sql,
            db_args![
                session_id,
                client_id,
                provider,
                model,
                status,
                &now,
                &now,
            ],
        )
        .await?;

        Ok(())
    }

    pub async fn append_orchestrator_message(
        &self,
        session_id: &str,
        role: &str,
        content: &str,
        tool_name: Option<&str>,
        tool_call_id: Option<&str>,
        is_error: bool,
    ) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        let is_error_int: i64 = if is_error { 1 } else { 0 };

        let sql = "INSERT INTO orchestrator_messages (
                session_id, role, content, tool_name, tool_call_id, is_error, created_at
            ) VALUES ($1, $2, $3, $4, $5, $6, $7)";

        self.db_execute(
            sql,
            db_args![
                session_id,
                role,
                content,
                tool_name,
                tool_call_id,
                is_error_int,
                &now,
            ],
        )
        .await?;

        //
        // Auto-populate the session title from the first user prompt if none
        // is set yet, and bump updated_at on every turn.
        //

        if role == "user" {
            let trimmed = content.trim().replace('\n', " ");
            let title = common::truncate_str(&trimmed, 120).to_string();
            let update_sql = "UPDATE orchestrator_sessions
                SET title = COALESCE(title, $1), updated_at = $2
                WHERE session_id = $3";
            self.db_execute(update_sql, db_args![title, &now, session_id])
                .await?;
        } else {
            let update_sql = "UPDATE orchestrator_sessions
                SET updated_at = $1
                WHERE session_id = $2";
            self.db_execute(update_sql, db_args![&now, session_id])
                .await?;
        }

        Ok(())
    }

    pub async fn add_orchestrator_session_usage(
        &self,
        session_id: &str,
        prompt_tokens: u32,
        completion_tokens: u32,
        total_tokens: u32,
    ) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        let sql = "UPDATE orchestrator_sessions
            SET prompt_tokens = prompt_tokens + $1,
                completion_tokens = completion_tokens + $2,
                total_tokens = total_tokens + $3,
                updated_at = $4
            WHERE session_id = $5";

        self.db_execute(
            sql,
            db_args![
                prompt_tokens as i64,
                completion_tokens as i64,
                total_tokens as i64,
                &now,
                session_id,
            ],
        )
        .await?;

        Ok(())
    }

    pub async fn set_orchestrator_session_status(
        &self,
        session_id: &str,
        status: &str,
    ) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        let sql = "UPDATE orchestrator_sessions
            SET status = $1, updated_at = $2
            WHERE session_id = $3";

        self.db_execute(sql, db_args![status, &now, session_id])
            .await?;

        Ok(())
    }

    pub async fn list_orchestrator_sessions(
        &self,
        limit: Option<usize>,
    ) -> Result<Vec<OrchestratorSessionSummary>> {
        let limit = limit
            .unwrap_or(DEFAULT_SESSION_LIST_LIMIT)
            .clamp(1, MAX_SESSION_LIST_LIMIT) as i64;

        let sql = "SELECT
                s.session_id,
                s.client_id,
                s.provider,
                s.model,
                s.title,
                s.status,
                (SELECT COUNT(*) FROM orchestrator_messages m WHERE m.session_id = s.session_id) AS message_count,
                s.prompt_tokens,
                s.completion_tokens,
                s.total_tokens,
                s.created_at,
                s.updated_at
            FROM orchestrator_sessions s
            ORDER BY s.updated_at DESC
            LIMIT $1";

        let rows = self.db_fetch_all(sql, db_args![limit]).await?;
        Ok(rows.iter().map(parse_summary_row).collect())
    }

    pub async fn get_orchestrator_session(
        &self,
        session_id: &str,
    ) -> Result<Option<OrchestratorSessionDetail>> {
        let summary_sql = "SELECT
                s.session_id,
                s.client_id,
                s.provider,
                s.model,
                s.title,
                s.status,
                (SELECT COUNT(*) FROM orchestrator_messages m WHERE m.session_id = s.session_id) AS message_count,
                s.prompt_tokens,
                s.completion_tokens,
                s.total_tokens,
                s.created_at,
                s.updated_at
            FROM orchestrator_sessions s
            WHERE s.session_id = $1";

        let Some(summary_row) = self
            .db_fetch_optional(summary_sql, db_args![session_id])
            .await?
        else {
            return Ok(None);
        };

        let summary = parse_summary_row(&summary_row);

        let msg_sql = "SELECT
                id, role, content, tool_name, tool_call_id, is_error, created_at
            FROM orchestrator_messages
            WHERE session_id = $1
            ORDER BY id ASC";

        let msg_rows = self.db_fetch_all(msg_sql, db_args![session_id]).await?;
        let messages = msg_rows.iter().map(parse_message_row).collect();

        Ok(Some(OrchestratorSessionDetail { summary, messages }))
    }

    pub async fn get_orchestrator_conversation_history(
        &self,
        session_id: &str,
    ) -> Result<Vec<(String, String)>> {
        let sql = "SELECT role, content
            FROM orchestrator_messages
            WHERE session_id = $1 AND role IN ('user', 'assistant')
            ORDER BY id ASC";

        let rows = self.db_fetch_all(sql, db_args![session_id]).await?;
        Ok(rows
            .iter()
            .map(|r| (r.get::<String, _>(0), r.get::<String, _>(1)))
            .collect())
    }

    pub async fn delete_orchestrator_session(&self, session_id: &str) -> Result<bool> {
        let affected = self
            .db_execute(
                "DELETE FROM orchestrator_sessions WHERE session_id = $1",
                db_args![session_id],
            )
            .await?;
        Ok(affected > 0)
    }
}

fn parse_summary_row(row: &DbRow) -> OrchestratorSessionSummary {
    OrchestratorSessionSummary {
        session_id: row.get(0),
        client_id: row.get(1),
        provider: row.get::<Option<String>, _>(2),
        model: row.get::<Option<String>, _>(3),
        title: row.get::<Option<String>, _>(4),
        status: row.get(5),
        message_count: row.get::<i64, _>(6).max(0) as usize,
        prompt_tokens: row.get::<i64, _>(7).max(0) as u64,
        completion_tokens: row.get::<i64, _>(8).max(0) as u64,
        total_tokens: row.get::<i64, _>(9).max(0) as u64,
        created_at: row.get(10),
        updated_at: row.get(11),
    }
}

fn parse_message_row(row: &DbRow) -> OrchestratorSessionMessage {
    OrchestratorSessionMessage {
        id: row.get(0),
        role: row.get(1),
        content: row.get(2),
        tool_name: row.get::<Option<String>, _>(3),
        tool_call_id: row.get::<Option<String>, _>(4),
        is_error: row.get_bool(5),
        created_at: row.get(6),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::DatabaseConfig;

    async fn temp_db() -> (Database, std::path::PathBuf) {
        let path = std::env::temp_dir().join(format!(
            "praxis_orch_session_test_{}.db",
            uuid::Uuid::new_v4()
        ));
        let db = Database::new(&DatabaseConfig::Sqlite { path: path.clone() })
            .await
            .expect("create sqlite db");
        (db, path)
    }

    #[tokio::test]
    async fn orchestrator_session_roundtrip() {
        let (db, path) = temp_db().await;

        db.upsert_orchestrator_session(
            "CLI_test-1",
            "cli_123",
            Some("anthropic"),
            Some("claude-sonnet-4"),
            "active",
        )
        .await
        .unwrap();

        db.append_orchestrator_message("CLI_test-1", "user", "List all nodes", None, None, false)
            .await
            .unwrap();
        db.append_orchestrator_message(
            "CLI_test-1",
            "tool_call",
            "{}",
            Some("node_list"),
            Some("tc-1"),
            false,
        )
        .await
        .unwrap();
        db.append_orchestrator_message(
            "CLI_test-1",
            "assistant",
            "There are 2 connected nodes.",
            None,
            None,
            false,
        )
        .await
        .unwrap();
        db.add_orchestrator_session_usage("CLI_test-1", 100, 50, 150)
            .await
            .unwrap();
        db.set_orchestrator_session_status("CLI_test-1", "closed")
            .await
            .unwrap();

        let list = db.list_orchestrator_sessions(Some(10)).await.unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].session_id, "CLI_test-1");
        assert_eq!(list[0].title.as_deref(), Some("List all nodes"));
        assert_eq!(list[0].message_count, 3);
        assert_eq!(list[0].total_tokens, 150);
        assert_eq!(list[0].status, "closed");

        let history = db
            .get_orchestrator_conversation_history("CLI_test-1")
            .await
            .unwrap();
        assert_eq!(history.len(), 2);
        assert_eq!(history[0], ("user".into(), "List all nodes".into()));
        assert_eq!(
            history[1],
            ("assistant".into(), "There are 2 connected nodes.".into())
        );

        let detail = db
            .get_orchestrator_session("CLI_test-1")
            .await
            .unwrap()
            .expect("detail exists");
        assert_eq!(detail.messages.len(), 3);
        assert_eq!(detail.messages[1].tool_name.as_deref(), Some("node_list"));

        assert!(db.delete_orchestrator_session("CLI_test-1").await.unwrap());
        assert!(
            db.get_orchestrator_session("CLI_test-1")
                .await
                .unwrap()
                .is_none()
        );

        let _ = std::fs::remove_file(path);
    }
}
