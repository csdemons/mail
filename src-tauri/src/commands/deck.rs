//! Задачи Nextcloud Deck.

use super::*;

#[tauri::command]
pub async fn deck_boards(state: State<'_, AppState>) -> Result<Vec<nextcloud::DeckBoard>> {
    let ctx = state.ctx().await?;
    nc(&ctx).await?.deck_boards().await
}

#[tauri::command]
pub async fn deck_stacks(state: State<'_, AppState>, board_id: i64) -> Result<Vec<nextcloud::DeckStack>> {
    let ctx = state.ctx().await?;
    nc(&ctx).await?.deck_stacks(board_id).await
}

#[tauri::command]
pub async fn deck_archived_stacks(state: State<'_, AppState>, board_id: i64) -> Result<Vec<nextcloud::DeckStack>> {
    let ctx = state.ctx().await?;
    nc(&ctx).await?.deck_archived_stacks(board_id).await
}

#[tauri::command]
pub async fn deck_create_card(
    state: State<'_, AppState>,
    board_id: i64,
    stack_id: i64,
    title: String,
    description: String,
    duedate: Option<String>,
) -> Result<i64> {
    let ctx = state.ctx().await?;
    nc(&ctx).await?.deck_create_card(board_id, stack_id, &title, &description, duedate.as_deref()).await
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn deck_update_card(
    state: State<'_, AppState>,
    board_id: i64,
    stack_id: i64,
    card_id: i64,
    title: String,
    description: String,
    duedate: Option<String>,
    done: bool,
    color: Option<String>,
    startdate: Option<String>,
) -> Result<()> {
    let ctx = state.ctx().await?;
    nc(&ctx).await?.deck_update_card(board_id, stack_id, card_id, &title, &description, duedate.as_deref(), done, color.as_deref(), startdate.as_deref()).await
}

#[tauri::command]
pub async fn deck_move_card(
    state: State<'_, AppState>,
    board_id: i64,
    stack_id: i64,
    card_id: i64,
    target_stack_id: i64,
    order: i64,
) -> Result<()> {
    let ctx = state.ctx().await?;
    nc(&ctx).await?.deck_move_card(board_id, stack_id, card_id, target_stack_id, order).await
}

#[tauri::command]
pub async fn deck_delete_card(state: State<'_, AppState>, board_id: i64, stack_id: i64, card_id: i64) -> Result<()> {
    let ctx = state.ctx().await?;
    nc(&ctx).await?.deck_delete_card(board_id, stack_id, card_id).await
}

#[tauri::command]
pub async fn deck_board_details(state: State<'_, AppState>, board_id: i64) -> Result<nextcloud::DeckBoardDetails> {
    let ctx = state.ctx().await?;
    nc(&ctx).await?.deck_board_details(board_id).await
}

#[tauri::command]
pub async fn deck_assign(state: State<'_, AppState>, board_id: i64, stack_id: i64, card_id: i64, uid: String, assign: bool) -> Result<()> {
    let ctx = state.ctx().await?;
    nc(&ctx).await?.deck_assign(board_id, stack_id, card_id, &uid, assign).await
}

#[tauri::command]
pub async fn deck_label(state: State<'_, AppState>, board_id: i64, stack_id: i64, card_id: i64, label_id: i64, add: bool) -> Result<()> {
    let ctx = state.ctx().await?;
    nc(&ctx).await?.deck_label(board_id, stack_id, card_id, label_id, add).await
}

#[tauri::command]
pub async fn deck_create_label(state: State<'_, AppState>, board_id: i64, title: String, color: String) -> Result<()> {
    let ctx = state.ctx().await?;
    nc(&ctx).await?.deck_create_label(board_id, &title, &color).await
}

#[tauri::command]
pub async fn deck_update_label(state: State<'_, AppState>, board_id: i64, label_id: i64, title: String, color: String) -> Result<()> {
    let ctx = state.ctx().await?;
    nc(&ctx).await?.deck_update_label(board_id, label_id, &title, &color).await
}

#[tauri::command]
pub async fn deck_delete_label(state: State<'_, AppState>, board_id: i64, label_id: i64) -> Result<()> {
    let ctx = state.ctx().await?;
    nc(&ctx).await?.deck_delete_label(board_id, label_id).await
}

#[tauri::command]
pub async fn deck_acl_add(state: State<'_, AppState>, board_id: i64, kind: i64, participant: String, edit: bool, share: bool, manage: bool) -> Result<()> {
    let ctx = state.ctx().await?;
    nc(&ctx).await?.deck_acl_add(board_id, kind, &participant, edit, share, manage).await
}

#[tauri::command]
pub async fn deck_acl_update(state: State<'_, AppState>, board_id: i64, acl_id: i64, edit: bool, share: bool, manage: bool) -> Result<()> {
    let ctx = state.ctx().await?;
    nc(&ctx).await?.deck_acl_update(board_id, acl_id, edit, share, manage).await
}

#[tauri::command]
pub async fn deck_acl_delete(state: State<'_, AppState>, board_id: i64, acl_id: i64) -> Result<()> {
    let ctx = state.ctx().await?;
    nc(&ctx).await?.deck_acl_delete(board_id, acl_id).await
}

#[tauri::command]
pub async fn deck_depend(state: State<'_, AppState>, board_id: i64, stack_id: i64, card_id: i64, dependent_id: i64, add: bool) -> Result<()> {
    let ctx = state.ctx().await?;
    nc(&ctx).await?.deck_depend(board_id, stack_id, card_id, dependent_id, add).await
}

#[tauri::command]
pub async fn deck_comments(state: State<'_, AppState>, card_id: i64, limit: Option<u32>, offset: Option<u32>) -> Result<Vec<nextcloud::DeckComment>> {
    let ctx = state.ctx().await?;
    nc(&ctx).await?.deck_comments(card_id, limit, offset).await
}

#[tauri::command]
pub async fn deck_comment_add(state: State<'_, AppState>, card_id: i64, message: String) -> Result<()> {
    let ctx = state.ctx().await?;
    nc(&ctx).await?.deck_comment_add(card_id, &message).await
}

#[tauri::command]
pub async fn deck_comment_delete(state: State<'_, AppState>, card_id: i64, comment_id: i64) -> Result<()> {
    let ctx = state.ctx().await?;
    nc(&ctx).await?.deck_comment_delete(card_id, comment_id).await
}

#[tauri::command]
pub async fn deck_comment_update(state: State<'_, AppState>, card_id: i64, comment_id: i64, message: String) -> Result<()> {
    let ctx = state.ctx().await?;
    nc(&ctx).await?.deck_comment_update(card_id, comment_id, &message).await
}

#[tauri::command]
pub async fn deck_comments_read(state: State<'_, AppState>, card_id: i64) -> Result<()> {
    let ctx = state.ctx().await?;
    nc(&ctx).await?.deck_comments_read(card_id).await
}

/// Добавить к карточке файл, выбранный через `pick_attachments` (не больше 50 МБ).
#[tauri::command]
pub async fn deck_attachment_add(state: State<'_, AppState>, board_id: i64, stack_id: i64, card_id: i64, attachment: String) -> Result<()> {
    let ctx = state.ctx().await?;
    let path = ctx.picked.lock().await.get(&attachment).map(|r| r.path.clone()).ok_or_else(|| AppError::Other("Файл не найден, выберите его заново".into()))?;
    if tokio::fs::metadata(&path).await?.len() > 50 * 1024 * 1024 {
        return Err(AppError::Other("Файл больше 50 МБ — положите его в Nextcloud и добавьте ссылку".into()));
    }
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "file".into());
    let data = tokio::fs::read(&path).await?;
    nc(&ctx).await?.deck_attachment_upload(board_id, stack_id, card_id, &name, data).await?;
    ctx.picked.lock().await.remove(&attachment);
    Ok(())
}

#[tauri::command]
pub async fn deck_attachment_delete(state: State<'_, AppState>, board_id: i64, stack_id: i64, card_id: i64, attachment_id: i64, kind: String) -> Result<()> {
    let ctx = state.ctx().await?;
    nc(&ctx).await?.deck_attachment_delete(board_id, stack_id, card_id, attachment_id, &kind).await
}

#[tauri::command]
pub async fn deck_attachment_restore(state: State<'_, AppState>, board_id: i64, stack_id: i64, card_id: i64, attachment_id: i64, kind: String) -> Result<()> {
    let ctx = state.ctx().await?;
    nc(&ctx).await?.deck_attachment_restore(board_id, stack_id, card_id, attachment_id, &kind).await
}

#[tauri::command]
pub async fn deck_archive(state: State<'_, AppState>, board_id: i64, stack_id: i64, card_id: i64, archive: bool) -> Result<()> {
    let ctx = state.ctx().await?;
    nc(&ctx).await?.deck_archive(board_id, stack_id, card_id, archive).await
}

#[tauri::command]
pub async fn deck_activity(state: State<'_, AppState>, card_id: i64) -> Result<Vec<nextcloud::DeckActivity>> {
    let ctx = state.ctx().await?;
    nc(&ctx).await?.deck_activity(card_id).await
}

#[tauri::command]
pub async fn deck_attachments(state: State<'_, AppState>, board_id: i64, stack_id: i64, card_id: i64) -> Result<Vec<nextcloud::DeckAttachment>> {
    let ctx = state.ctx().await?;
    nc(&ctx).await?.deck_attachments(board_id, stack_id, card_id).await
}

#[tauri::command]
pub async fn deck_create_board(state: State<'_, AppState>, title: String, color: String, stacks: Vec<String>) -> Result<nextcloud::DeckBoard> {
    let ctx = state.ctx().await?;
    nc(&ctx).await?.deck_create_board(&title, &color, &stacks).await
}

#[tauri::command]
pub async fn deck_update_board(state: State<'_, AppState>, board_id: i64, title: String, color: String, archived: bool) -> Result<()> {
    let ctx = state.ctx().await?;
    nc(&ctx).await?.deck_update_board(board_id, &title, &color, archived).await
}

#[tauri::command]
pub async fn deck_delete_board(state: State<'_, AppState>, board_id: i64) -> Result<()> {
    let ctx = state.ctx().await?;
    nc(&ctx).await?.deck_delete_board(board_id).await
}

#[tauri::command]
pub async fn deck_restore_board(state: State<'_, AppState>, board_id: i64) -> Result<()> {
    let ctx = state.ctx().await?;
    nc(&ctx).await?.deck_restore_board(board_id).await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn deck_clone_board(state: State<'_, AppState>, board_id: i64, with_cards: bool, with_assignments: bool, with_labels: bool, with_due_date: bool, move_cards_to_left_stack: bool, restore_archived_cards: bool) -> Result<nextcloud::DeckBoard> {
    let ctx = state.ctx().await?;
    nc(&ctx).await?.deck_clone_board(board_id, with_cards, with_assignments, with_labels, with_due_date, move_cards_to_left_stack, restore_archived_cards).await
}

#[tauri::command]
pub async fn deck_create_stack(state: State<'_, AppState>, board_id: i64, title: String) -> Result<()> {
    let ctx = state.ctx().await?;
    nc(&ctx).await?.deck_create_stack(board_id, &title).await
}

#[tauri::command]
pub async fn deck_update_stack(state: State<'_, AppState>, board_id: i64, stack_id: i64, title: String, order: i64) -> Result<()> {
    let ctx = state.ctx().await?;
    nc(&ctx).await?.deck_update_stack(board_id, stack_id, &title, order).await
}

#[tauri::command]
pub async fn deck_delete_stack(state: State<'_, AppState>, board_id: i64, stack_id: i64) -> Result<()> {
    let ctx = state.ctx().await?;
    nc(&ctx).await?.deck_delete_stack(board_id, stack_id).await
}

#[tauri::command]
pub async fn deck_reorder_stack(state: State<'_, AppState>, board_id: i64, stack_id: i64, order: i64) -> Result<()> {
    let ctx = state.ctx().await?;
    nc(&ctx).await?.deck_reorder_stack(board_id, stack_id, order).await
}
