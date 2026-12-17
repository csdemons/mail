//! UID MOVE / COPY. Состояние живёт вне future, поэтому переживает её отмену по таймауту.
use super::uid_set;
use crate::error::{AppError, Result};
use async_imap::types::{Capability, Fetch, Flag};
use tokio::io::{AsyncRead, AsyncWrite};

pub(super) fn capability_name(cap: &Capability) -> String {
    match cap {
        Capability::Atom(name) => name.clone(),
        Capability::Imap4rev1 => "IMAP4rev1".into(),
        Capability::Auth(method) => format!("AUTH={method}"),
    }
}

pub(super) fn visible(f: &Fetch) -> bool {
    !f.flags().any(|flag| matches!(flag, Flag::Deleted))
}

pub(super) fn visible_query(criteria: &str, utf8: bool) -> String {
    let charset = if utf8 { "CHARSET UTF-8 " } else { "" };
    format!("{charset}UNDELETED {criteria}")
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MovePhase {
    #[default]
    Idle,
    Moving,
    Copying,
    Copied,
}

impl MovePhase {
    // Вызывается до общей обработки ошибок соединения и постановки в очередь.
    pub(crate) fn finish<T>(&mut self, result: Result<T>) -> Result<T> {
        let phase = std::mem::take(self);
        match (phase, result) {
            (Self::Idle, r) => r,
            (_, Ok(value)) => Ok(value),
            (Self::Copied, Err(e)) => Err(AppError::MoveUncertain(format!(
                "Копирование подтверждено, удаление оригиналов не подтверждено ({e}). Проверьте обе папки."
            ))),
            (Self::Moving | Self::Copying, Err(e)) => Err(AppError::MoveUncertain(format!(
                "Перенос не подтверждён ({e}). Проверьте обе папки перед повтором."
            ))),
        }
    }
}

pub(super) async fn mark_deleted<T>(imap: &mut async_imap::Session<T>, uids: &[u32]) -> Result<()>
where T: AsyncRead + AsyncWrite + Unpin + std::fmt::Debug + Send {
    // В строку команды попадает только числовой UID-set. Требуем финальный tagged OK.
    let cmd = format!("UID STORE {} +FLAGS.SILENT (\\Deleted)", uid_set(uids));
    imap.run_command_and_check_ok(cmd).await?;
    Ok(())
}

pub(super) async fn expunge_selected<T>(imap: &mut async_imap::Session<T>, uids: &[u32]) -> Result<()>
where T: AsyncRead + AsyncWrite + Unpin + std::fmt::Debug + Send {
    imap.run_command_and_check_ok(format!("UID EXPUNGE {}", uid_set(uids))).await?;
    Ok(())
}

pub(super) async fn transfer<T>(
    imap: &mut async_imap::Session<T>,
    phase: &mut MovePhase,
    uids: &[u32],
    target: &str,
    can_move: bool,
) -> Result<()>
where T: AsyncRead + AsyncWrite + Unpin + std::fmt::Debug + Send {
    let ids = uid_set(uids);
    if can_move {
        *phase = MovePhase::Moving;
        imap.uid_mv(ids, target).await?;
        return Ok(());
    }

    // Не копируем уже помеченные оригиналы при повторном выборе из старого окна.
    // Проверяем всю группу перед первой записью, включая отсутствие части UID.
    let live = imap.uid_search(format!("UNDELETED UID {ids}")).await?;
    if !uids.iter().all(|uid| live.contains(uid)) {
        return Err(AppError::Other("Часть писем уже удалена или перемещена. Обновите список.".into()));
    }
    *phase = MovePhase::Copying;
    imap.uid_copy(&ids, target).await?;
    *phase = MovePhase::Copied;
    mark_deleted(imap, uids).await
}

/// Не запрашиваем полный список UID большой папки только ради счётчика.
pub(super) async fn visible_counts<T>(
    imap: &mut async_imap::Session<T>, exists: u32,
) -> async_imap::error::Result<(u32, u32)>
where T: AsyncRead + AsyncWrite + Unpin + std::fmt::Debug + Send {
    if exists == 0 { return Ok((0, 0)); }
    let deleted = imap.uid_search("DELETED").await?.len() as u32;
    let total = exists.saturating_sub(deleted);
    if total == 0 { return Ok((0, 0)); }
    let unseen = imap.uid_search("UNDELETED UNSEEN").await?.len() as u32;
    Ok((total, unseen.min(total)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::TryStreamExt;
    use tokio::io::{duplex, AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream};

    // Настоящий парсер async-imap, вторая сторона соединения — сценарий теста в памяти.
    async fn pair() -> (async_imap::Session<DuplexStream>, BufReader<DuplexStream>) {
        let (client, server) = duplex(4096);
        let mut server = BufReader::new(server);
        let login = async_imap::Client::new(client).login("test", "test");
        let (session, ()) = tokio::join!(login, reply(&mut server, "LOGIN ", "", "OK login"));
        (session.map_err(|(e, _)| e).unwrap(), server)
    }

    async fn command(s: &mut BufReader<DuplexStream>, expected: &str) -> String {
        let mut line = String::new();
        s.read_line(&mut line).await.unwrap();
        let (tag, body) = line.trim_end().split_once(' ').unwrap();
        assert!(body.starts_with(expected), "expected {expected}, got {body}");
        tag.to_owned()
    }

    async fn reply(s: &mut BufReader<DuplexStream>, expected: &str, data: &str, status: &str) {
        let tag = command(s, expected).await;
        s.get_mut().write_all(format!("{data}{tag} {status}\r\n").as_bytes()).await.unwrap();
    }

    #[tokio::test]
    async fn warm_folders_need_one_status_each_and_flags_invalidate_counts() {
        let (mut client, mut server) = pair().await;
        let scenario = async {
            reply(&mut server, "CAPABILITY", "* CAPABILITY IMAP4rev1 CONDSTORE\r\n", "OK").await;
            for round in 0..3 {
                for n in 0..100 {
                    let changed = round == 2 && n == 7;
                    let seq = if changed { 12 } else { 11 };
                    if round > 0 || n == 0 {
                        let data = format!("* STATUS F{n} (UIDVALIDITY 1 UIDNEXT 21 MESSAGES 3 HIGHESTMODSEQ {seq})\r\n");
                        reply(&mut server, &format!("STATUS \"F{n}\" (UIDVALIDITY UIDNEXT MESSAGES HIGHESTMODSEQ)"), &data, "OK").await;
                    }
                    if round == 0 || changed {
                        let data = format!("* 3 EXISTS\r\n* OK [UIDVALIDITY 1] valid\r\n* OK [UIDNEXT 21] next\r\n* OK [HIGHESTMODSEQ {seq}] modseq\r\n");
                        reply(&mut server, "EXAMINE", &data, "OK").await;
                        reply(&mut server, "UID SEARCH DELETED", if changed { "* SEARCH 9 10\r\n" } else { "* SEARCH 9\r\n" }, "OK").await;
                        reply(&mut server, "UID SEARCH UNDELETED UNSEEN", "* SEARCH 7\r\n", "OK").await;
                    }
                }
            }
        };
        let request = async {
            let mut cache = super::super::counts::Counts::default();
            for round in 0..3 {
                for n in 0..100 {
                    let count = cache.get(&mut client, &format!("F{n}"), false).await.unwrap();
                    assert_eq!(count, if round == 2 && n == 7 { (1, 1) } else { (2, 1) });
                }
            }
        };
        tokio::join!(request, scenario);
    }

    #[tokio::test]
    async fn missing_modseq_never_hides_a_deleted_flag_change() {
        let (mut client, mut server) = pair().await;
        let scenario = async {
            reply(&mut server, "CAPABILITY", "* CAPABILITY IMAP4rev1\r\n", "OK").await;
            for i in 0..2 {
                reply(&mut server, "EXAMINE", "* 2 EXISTS\r\n* OK [UIDVALIDITY 1] valid\r\n* OK [UIDNEXT 21] next\r\n", "OK").await;
                reply(&mut server, "UID SEARCH DELETED", if i == 0 { "* SEARCH\r\n" } else { "* SEARCH 7\r\n" }, "OK").await;
                reply(&mut server, "UID SEARCH UNDELETED UNSEEN", if i == 0 { "* SEARCH 7\r\n" } else { "* SEARCH\r\n" }, "OK").await;
            }
        };
        let request = async {
            let mut cache = super::super::counts::Counts::default();
            assert_eq!(cache.get(&mut client, "F", false).await.unwrap(), (2, 1));
            assert_eq!(cache.get(&mut client, "F", false).await.unwrap(), (1, 0));
        };
        tokio::join!(request, scenario);
    }

    #[tokio::test]
    async fn server_atoms_are_not_debug_strings() {
        let (mut client, mut server) = pair().await;
        let (caps, ()) = tokio::join!(client.capabilities(),
            reply(&mut server, "CAPABILITY", "* CAPABILITY IMAP4rev1 MOVE UIDPLUS\r\n", "OK capabilities"));
        let names: Vec<_> = caps.unwrap().iter().map(capability_name).collect();
        assert!(names.iter().any(|c| c == "MOVE"));
        assert!(names.iter().any(|c| c == "UIDPLUS"));
    }

    #[tokio::test]
    async fn deleted_messages_do_not_reappear_in_counts_or_fetch() {
        let (mut client, mut server) = pair().await;
        let scenario = async {
            reply(&mut server, "EXAMINE", "* 3 EXISTS\r\n* OK [UIDVALIDITY 1] valid\r\n", "OK selected").await;
            reply(&mut server, "UID SEARCH DELETED", "* SEARCH 9\r\n", "OK found").await;
            reply(&mut server, "UID SEARCH UNDELETED UNSEEN", "* SEARCH 7\r\n", "OK found").await;
            reply(&mut server, "UID FETCH", "* 1 FETCH (UID 7 FLAGS ())\r\n* 2 FETCH (UID 9 FLAGS (\\Deleted))\r\n", "OK fetched").await;
        };
        let request = async {
            let mb = client.examine("INBOX").await.unwrap();
            assert_eq!(visible_counts(&mut client, mb.exists).await.unwrap(), (2, 1));
            let flags: Vec<Fetch> = client.uid_fetch("7,9", "(UID FLAGS)").await.unwrap().try_collect().await.unwrap();
            assert_eq!(flags.iter().filter(|f| visible(f)).filter_map(|f| f.uid).collect::<Vec<_>>(), vec![7]);
        };
        tokio::join!(request, scenario);
        assert_eq!(visible_query("UNSEEN", false), "UNDELETED UNSEEN");
        assert_eq!(visible_query("TEXT x", true), "CHARSET UTF-8 UNDELETED TEXT x");
    }

    #[tokio::test]
    async fn copy_accepted_store_rejected_never_becomes_offline_retry() {
        let (mut client, mut server) = pair().await;
        let mut phase = MovePhase::Idle;
        let scenario = async {
            reply(&mut server, "UID SEARCH UNDELETED UID 7", "* SEARCH 7\r\n", "OK found").await;
            reply(&mut server, "UID COPY 7", "", "OK copied").await;
            reply(&mut server, "UID STORE 7 +FLAGS.SILENT (\\Deleted)", "", "NO read-only").await;
        };
        let (res, ()) = tokio::join!(transfer(&mut client, &mut phase, &[7], "Trash", false), scenario);
        assert_eq!(phase, MovePhase::Copied);
        let err = phase.finish(res).unwrap_err();
        assert!(matches!(err, AppError::MoveUncertain(_)));
        assert!(!err.is_connection() && !err.is_offline());
        assert_eq!(phase, MovePhase::Idle);
    }

    #[tokio::test]
    async fn lost_copy_reply_has_different_policy_from_preflight() {
        for started in [false, true] {
            let (mut client, mut server) = pair().await;
            let mut phase = MovePhase::Idle;
            let scenario = async move {
                if started {
                    reply(&mut server, "UID SEARCH UNDELETED UID 7", "* SEARCH 7\r\n", "OK found").await;
                    command(&mut server, "UID COPY 7").await;
                } else {
                    command(&mut server, "UID SEARCH").await;
                }
                drop(server);
            };
            let (res, ()) = tokio::join!(transfer(&mut client, &mut phase, &[7], "Trash", false), scenario);
            let err = phase.finish(res).unwrap_err();
            assert_eq!(matches!(err, AppError::MoveUncertain(_)), started);
        }
    }

    #[tokio::test]
    async fn stale_selection_cannot_repeat_a_completed_copy() {
        let (mut client, mut server) = pair().await;
        let mut phase = MovePhase::Idle;
        let scenario = async {
            reply(&mut server, "UID SEARCH UNDELETED UID 7", "* SEARCH 7\r\n", "OK found").await;
            reply(&mut server, "UID COPY 7", "", "OK copied").await;
            reply(&mut server, "UID STORE 7 +FLAGS.SILENT (\\Deleted)", "", "OK stored").await;
            reply(&mut server, "UID SEARCH UNDELETED UID 7", "* SEARCH\r\n", "OK empty").await;
            // После повторного выбора не должно быть ни COPY, ни общего EXPUNGE.
            reply(&mut server, "NOOP", "", "OK done").await;
        };
        let request = async {
            let first = transfer(&mut client, &mut phase, &[7], "Trash", false).await;
            phase.finish(first).unwrap();
            let second = transfer(&mut client, &mut phase, &[7], "Trash", false).await;
            assert!(matches!(phase.finish(second), Err(AppError::Other(_))));
            client.noop().await.unwrap();
        };
        tokio::join!(request, scenario);
    }

    #[tokio::test]
    async fn rejected_uid_expunge_is_not_success() {
        let (mut client, mut server) = pair().await;
        let (res, ()) = tokio::join!(expunge_selected(&mut client, &[7, 9]),
            reply(&mut server, "UID EXPUNGE 7,9", "", "NO denied"));
        assert!(matches!(res, Err(AppError::Imap(_))));
        let mut phase = MovePhase::Copied;
        assert!(matches!(phase.finish(res), Err(AppError::MoveUncertain(_))));
    }

    #[tokio::test]
    async fn native_move_is_one_command() {
        let (mut client, mut server) = pair().await;
        let mut phase = MovePhase::Idle;
        let (res, ()) = tokio::join!(transfer(&mut client, &mut phase, &[7], "Trash", true),
            reply(&mut server, "UID MOVE 7", "", "OK moved"));
        phase.finish(res).unwrap();
        assert_eq!(phase, MovePhase::Idle);
    }

    #[test]
    fn timeout_does_not_erase_phase() {
        for mut phase in [MovePhase::Moving, MovePhase::Copying, MovePhase::Copied] {
            assert!(matches!(phase.finish::<()>(Err(AppError::Timeout)), Err(AppError::MoveUncertain(_))));
        }
        assert!(MovePhase::Idle.finish::<()>(Err(AppError::Timeout)).unwrap_err().is_connection());
    }
}
