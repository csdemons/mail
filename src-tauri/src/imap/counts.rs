//! Только для текущего соединения. После переподключения начинаем с пустого кэша.
use async_imap::{error::{Error, Result}, types::Mailbox, Session};
use std::collections::{HashMap, HashSet};
use tokio::io::{AsyncRead, AsyncWrite};

use super::transfer::visible_counts;

#[derive(Clone, Copy, PartialEq)]
struct Version {
    validity: u32,
    next: u32,
    exists: u32,
    modseq: u64,
}

fn version(m: &Mailbox) -> Option<Version> {
    Some(Version {
        validity: m.uid_validity.filter(|v| *v != 0)?,
        next: m.uid_next.filter(|v| *v != 0)?,
        exists: m.exists,
        modseq: m.highest_modseq.filter(|v| *v != 0)?,
    })
}

#[derive(Default)]
pub(super) struct Counts {
    condstore: Option<bool>,
    enabled: bool,
    pub(super) cursor: (Option<u32>, Option<u32>),
    values: HashMap<String, (Version, (u32, u32))>,
}

impl Counts {
    pub(super) fn retain(&mut self, names: HashSet<&str>) {
        self.values.retain(|name, _| names.contains(name.as_str()));
    }

    pub(super) async fn get<T>(&mut self, imap: &mut Session<T>, folder: &str, selected: bool)
        -> Result<(u32, u32)>
    where T: AsyncRead + AsyncWrite + Unpin + std::fmt::Debug + Send {
        self.cursor = (None, None);
        if self.condstore.is_none() {
            self.condstore = Some(match imap.capabilities().await {
                Ok(caps) => caps.iter().any(|c| matches!(c, async_imap::types::Capability::Atom(v) if v.eq_ignore_ascii_case("CONDSTORE"))),
                Err(Error::Bad(_) | Error::No(_)) => false,
                Err(e) => return Err(e),
            });
        }
        let cached = self.values.remove(folder);
        // Первый STATUS включает CONDSTORE (RFC 7162). Холодные папки затем сразу
        // открываем через EXAMINE. Не выдаём сырые MESSAGES/UNSEEN за видимые числа.
        if self.condstore == Some(true) && !selected && (!self.enabled || cached.is_some()) {
            match imap.status(folder, "(UIDVALIDITY UIDNEXT MESSAGES HIGHESTMODSEQ)").await {
                Ok(status) => {
                    self.enabled = true;
                    if let Some((key, counts)) = cached {
                        if version(&status) == Some(key) {
                            self.values.insert(folder.to_owned(), (key, counts));
                            self.cursor = (Some(key.validity), Some(key.next));
                            return Ok(counts);
                        }
                    }
                }
                Err(Error::Bad(_)) => self.condstore = Some(false),
                Err(Error::No(_)) => {}
                Err(e) => return Err(e),
            }
        }
        // Ключ снимается ДО поиска. Изменение во время поиска заставит пересчитать
        // результат в следующем цикле. Без версии флагов пропускать поиск нельзя.
        let mb = imap.examine(folder).await?;
        self.cursor = (mb.uid_validity.filter(|v| *v > 0), mb.uid_next.filter(|v| *v > 0));
        let key = version(&mb);
        let counts = match (key, cached) {
            (Some(current), Some((old, counts))) if current == old => counts,
            _ => visible_counts(imap, mb.exists).await?,
        };
        if let Some(v) = key {
            self.values.insert(folder.to_owned(), (v, counts));
        }
        Ok(counts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_requires_persistent_flags_and_same_uid_namespace() {
        let mut m = Mailbox {
            exists: 30, uid_next: Some(50), uid_validity: Some(1),
            highest_modseq: Some(99), ..Default::default()
        };
        let original = version(&m);
        assert!(original.is_some());
        m.uid_validity = Some(2);
        assert!(version(&m) != original);
        m.uid_validity = Some(1);
        m.highest_modseq = Some(0);
        assert!(version(&m).is_none());
        m.highest_modseq = Some(99);
        m.uid_next = None;
        assert!(version(&m).is_none());
    }
}
