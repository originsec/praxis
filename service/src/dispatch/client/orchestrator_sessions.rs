use common::ClientDirectMessage;

use crate::messaging::send_to_client;

use super::ServiceContext;

pub(super) async fn handle_orchestrator_session_list(
    ctx: &ServiceContext,
    client_id: String,
    limit: Option<usize>,
) {
    let sessions = match ctx.database.list_orchestrator_sessions(limit).await {
        Ok(list) => list,
        Err(e) => {
            common::log_error!("Failed to list orchestrator sessions: {}", e);
            Vec::new()
        }
    };

    let _ = send_to_client(
        &ctx.client_publish_channel,
        &client_id,
        ClientDirectMessage::OrchestratorSessionListResponse { sessions },
    )
    .await;
}

pub(super) async fn handle_orchestrator_session_get(
    ctx: &ServiceContext,
    client_id: String,
    session_id: String,
) {
    let session = match ctx.database.get_orchestrator_session(&session_id).await {
        Ok(s) => s,
        Err(e) => {
            common::log_error!(
                "Failed to fetch orchestrator session {}: {}",
                common::short_id(&session_id),
                e
            );
            None
        }
    };

    let _ = send_to_client(
        &ctx.client_publish_channel,
        &client_id,
        ClientDirectMessage::OrchestratorSessionGetResponse { session },
    )
    .await;
}

pub(super) async fn handle_orchestrator_session_delete(
    ctx: &ServiceContext,
    client_id: String,
    session_id: String,
) {
    let deleted = match ctx.database.delete_orchestrator_session(&session_id).await {
        Ok(ok) => ok,
        Err(e) => {
            common::log_error!(
                "Failed to delete orchestrator session {}: {}",
                common::short_id(&session_id),
                e
            );
            false
        }
    };

    let _ = send_to_client(
        &ctx.client_publish_channel,
        &client_id,
        ClientDirectMessage::OrchestratorSessionDeleteResponse {
            session_id,
            deleted,
        },
    )
    .await;
}
