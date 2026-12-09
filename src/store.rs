use crate::model::{AttachmentKind, Change, Cursor, Message, Peer};
use crate::settings::private_file;
use anyhow::Result;
use rusqlite::{Connection, OpenFlags, params};
use std::path::Path;

pub struct Store(Connection);

impl Store {
    pub fn open(path: Option<&Path>) -> Result<Self> {
        let mut db = match path {
            Some(path) => {
                // Validate existing sidecars before SQLite can read or recover them.
                for suffix in ["-journal", "-wal", "-shm"] {
                    let mut sidecar = path.as_os_str().to_os_string();
                    sidecar.push(suffix);
                    drop(private_file(Path::new(&sidecar), false)?);
                }
                drop(private_file(path, true)?);
                Connection::open_with_flags(
                    path,
                    OpenFlags::SQLITE_OPEN_READ_WRITE
                        | OpenFlags::SQLITE_OPEN_NO_MUTEX
                        | OpenFlags::SQLITE_OPEN_NOFOLLOW,
                )?
            }
            None => Connection::open_in_memory()?,
        };
        db.execute_batch(
            "PRAGMA secure_delete=ON;
            CREATE TABLE IF NOT EXISTS peers(
                account TEXT NOT NULL, peer TEXT NOT NULL, name TEXT NOT NULL, number TEXT,
                PRIMARY KEY(account, peer));
            CREATE TABLE IF NOT EXISTS messages(
                account TEXT NOT NULL, peer TEXT NOT NULL, ts INTEGER NOT NULL,
                outgoing INTEGER NOT NULL, body TEXT,
                PRIMARY KEY(account, peer, ts, outgoing));",
        )?;
        let version: u32 = db.pragma_query_value(None, "user_version", |row| row.get(0))?;
        anyhow::ensure!(version <= 3, "Chat database was created by a newer version");
        if version < 2 {
            let tx = db.transaction()?;
            if version == 0 {
                tx.execute_batch(
                    "ALTER TABLE messages RENAME TO messages_v0;
                     CREATE TABLE messages(
                         account TEXT NOT NULL, peer TEXT NOT NULL, ts INTEGER NOT NULL,
                         outgoing INTEGER NOT NULL, body TEXT, sender TEXT NOT NULL, sender_name TEXT,
                         PRIMARY KEY(account, peer, ts, outgoing, sender));
                     INSERT INTO messages SELECT account,peer,ts,outgoing,body,'',NULL FROM messages_v0;
                     DROP TABLE messages_v0;",
                )?;
            }
            tx.execute_batch(
                "ALTER TABLE messages ADD COLUMN attachment_kind INTEGER;
                 PRAGMA user_version=2;",
            )?;
            tx.commit()?;
        }
        if version < 3 {
            let tx = db.transaction()?;
            tx.execute_batch(
                "CREATE TABLE image_refs(
                    account TEXT NOT NULL, peer TEXT NOT NULL, ts INTEGER NOT NULL,
                    outgoing INTEGER NOT NULL, sender TEXT NOT NULL, handle TEXT NOT NULL,
                    PRIMARY KEY(account, peer, ts, outgoing, sender));
                 CREATE INDEX image_refs_by_handle ON image_refs(account, handle);
                 CREATE TABLE image_purge(
                    account TEXT NOT NULL, handle TEXT NOT NULL, PRIMARY KEY(account, handle));
                 PRAGMA user_version=3;",
            )?;
            tx.commit()?;
        }
        Ok(Self(db))
    }

    /// Returns whether a message row was written, independently of peer metadata updates.
    pub fn change(&mut self, account: &str, peer: &Peer, change: &Change) -> Result<bool> {
        self.change_with_image(account, peer, change, None)
    }

    pub fn change_with_image(
        &mut self,
        account: &str,
        peer: &Peer,
        change: &Change,
        image: Option<&crate::media::ImageRef>,
    ) -> Result<bool> {
        let tx = self.0.transaction()?;
        tx.execute("INSERT INTO peers VALUES (?1,?2,?3,?4) ON CONFLICT(account,peer) DO UPDATE SET
             name=CASE WHEN excluded.name=excluded.peer OR excluded.name=excluded.number
                 OR (excluded.peer LIKE 'group:%' AND excluded.name='Signal group') THEN peers.name ELSE excluded.name END,
             number=COALESCE(excluded.number,peers.number)", params![account, peer.id, peer.name, peer.number])?;
        let written = match change {
            Change::Message(m) => tx.execute(
                "INSERT OR IGNORE INTO messages
                 (account,peer,ts,outgoing,body,sender,sender_name,attachment_kind) VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
                params![
                    account,
                    peer.id,
                    m.timestamp,
                    m.outgoing,
                    m.text,
                    m.sender,
                    m.sender_name,
                    m.attachment.map(|kind| kind as i64)
                ],
            )?,
            Change::Delete {
                timestamp,
                outgoing,
                sender,
            } => tx.execute(
                "INSERT OR REPLACE INTO messages (account,peer,ts,outgoing,sender) VALUES (?1,?2,?3,?4,?5)",
                params![account, peer.id, timestamp, outgoing, sender],
            )?,
        };
        let (cursor, handle) = match change {
            Change::Message(m) => (m.cursor(), image.map(crate::media::ImageRef::handle)),
            Change::Delete {
                timestamp,
                outgoing,
                sender,
            } => ((*timestamp, *outgoing, sender.clone()), None),
        };
        if handle.is_some() || matches!(change, Change::Delete { .. }) {
            let key = params![account, peer.id, cursor.0, cursor.1, cursor.2];
            // Queue only an unshared old handle and keep the request durable across restart.
            tx.execute(
                "INSERT OR IGNORE INTO image_purge
                 SELECT account,handle FROM image_refs AS old
                 WHERE account=?1 AND peer=?2 AND ts=?3 AND outgoing=?4 AND sender=?5 AND handle LIKE 'v1-%'
                 AND NOT EXISTS(SELECT 1 FROM image_refs AS other
                    WHERE other.account=old.account AND other.handle=old.handle
                    AND other.rowid<>old.rowid)",
                key,
            )?;
            tx.execute(
                "DELETE FROM image_refs WHERE account=?1 AND peer=?2 AND ts=?3 AND outgoing=?4 AND sender=?5",
                key,
            )?;
            if let Some(handle) = handle {
                tx.execute(
                    "INSERT INTO image_refs
                     SELECT account,peer,ts,outgoing,sender,?6 FROM messages
                     WHERE account=?1 AND peer=?2 AND ts=?3 AND outgoing=?4 AND sender=?5
                     AND body IS NOT NULL AND attachment_kind=?7",
                    params![
                        account,
                        peer.id,
                        cursor.0,
                        cursor.1,
                        cursor.2,
                        handle,
                        AttachmentKind::Image as i64
                    ],
                )?;
                // A replay of a tombstoned message can still deposit a file in
                // the backend cache. Do not reattach it to the deleted message.
                tx.execute(
                    "INSERT OR IGNORE INTO image_purge SELECT ?1,?2
                     WHERE ?2 LIKE 'v1-%' AND NOT EXISTS(SELECT 1 FROM image_refs WHERE account=?1 AND handle=?2)",
                    params![account, handle],
                )?;
                tx.execute(
                    "DELETE FROM image_purge WHERE account=?1 AND handle=?2
                     AND EXISTS(SELECT 1 FROM image_refs WHERE account=?1 AND handle=?2)",
                    params![account, handle],
                )?;
            }
        }
        tx.commit()?;
        Ok(written != 0)
    }

    pub fn pending_image_purge(&self, account: &str) -> Result<Vec<String>> {
        let mut query = self.0.prepare_cached(
            "SELECT handle FROM image_purge WHERE account=?1 AND handle LIKE 'v1-%' LIMIT 16",
        )?;
        Ok(query
            .query_map([account], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn finish_image_purge(&mut self, account: &str, handles: &[String]) -> Result<()> {
        let tx = self.0.transaction()?;
        for handle in handles {
            tx.execute(
                "DELETE FROM image_purge WHERE account=?1 AND handle=?2",
                params![account, handle],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// A replay can restore an image reference, but not a deleted
    /// message or a row that was saved without an image.
    pub fn has_image(&self, account: &str, peer: &str, cursor: &Cursor) -> Result<bool> {
        Ok(self
            .0
            .prepare_cached(
                "SELECT EXISTS(SELECT 1 FROM messages
                WHERE account=?1 AND peer=?2 AND ts=?3 AND outgoing=?4 AND sender=?5
                    AND body IS NOT NULL AND attachment_kind=?6)",
            )?
            .query_row(
                params![
                    account,
                    peer,
                    cursor.0,
                    cursor.1,
                    cursor.2,
                    AttachmentKind::Image as i64
                ],
                |row| row.get(0),
            )?)
    }

    pub fn image_handle(
        &self,
        account: &str,
        peer: &str,
        cursor: &Cursor,
    ) -> Result<Option<String>> {
        Ok(self
            .0
            .prepare_cached(
                "SELECT (SELECT r.handle FROM image_refs r JOIN messages m
                USING(account,peer,ts,outgoing,sender)
                WHERE r.account=?1 AND r.peer=?2 AND r.ts=?3 AND r.outgoing=?4 AND r.sender=?5
                AND m.body IS NOT NULL AND m.attachment_kind=?6)",
            )?
            .query_row(
                params![
                    account,
                    peer,
                    cursor.0,
                    cursor.1,
                    cursor.2,
                    AttachmentKind::Image as i64
                ],
                |row| row.get(0),
            )?)
    }

    pub fn recent_image_handles(
        &self,
        account: &str,
        peer: &str,
        limit: usize,
    ) -> Result<Vec<(Cursor, String)>> {
        let mut query = self.0.prepare_cached(
            "SELECT r.ts,r.outgoing,r.sender,r.handle FROM image_refs r JOIN messages m
             USING(account,peer,ts,outgoing,sender)
             WHERE r.account=?1 AND r.peer=?2 AND m.body IS NOT NULL AND m.attachment_kind=?3
             ORDER BY r.ts DESC,r.outgoing DESC,r.sender DESC LIMIT ?4",
        )?;
        let rows = query.query_map(
            params![
                account,
                peer,
                AttachmentKind::Image as i64,
                i64::try_from(limit)?
            ],
            |row| Ok(((row.get(0)?, row.get(1)?, row.get(2)?), row.get(3)?)),
        )?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn threads(&self, account: &str) -> Result<Vec<(Peer, Message)>> {
        let mut q = self.0.prepare("SELECT p.peer,p.name,p.number,m.ts,m.outgoing,m.body,m.sender,m.sender_name,m.attachment_kind
             FROM peers p JOIN messages m ON m.rowid=(SELECT rowid FROM messages
                WHERE account=p.account AND peer=p.peer AND body IS NOT NULL ORDER BY ts DESC, outgoing DESC, sender DESC LIMIT 1)
             WHERE p.account=?1 ORDER BY m.ts DESC")?;
        let rows = q.query_map([account], |row| {
            Ok((
                Peer {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    number: row.get(2)?,
                },
                Message {
                    timestamp: row.get(3)?,
                    outgoing: row.get(4)?,
                    text: row.get(5)?,
                    sender: row.get(6)?,
                    sender_name: row.get(7)?,
                    attachment: row.get::<_, Option<i64>>(8)?.map(AttachmentKind::from_code),
                },
            ))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn history(
        &self,
        account: &str,
        peer: &str,
        before: Option<&Cursor>,
    ) -> Result<Vec<Message>> {
        let mut q = self.0.prepare_cached(
            "SELECT ts,outgoing,body,sender,sender_name,attachment_kind FROM messages WHERE account=?1 AND peer=?2
            AND body IS NOT NULL AND (ts,outgoing,sender) < (?3,?4,?5)
            ORDER BY ts DESC,outgoing DESC,sender DESC LIMIT 80",
        )?;
        let (time, out, sender) =
            before
                .map(|(t, o, s)| (*t, *o, s.as_str()))
                .unwrap_or((i64::MAX, true, ""));
        let rows = q.query_map(params![account, peer, time, out, sender], |row| {
            Ok(Message {
                timestamp: row.get(0)?,
                outgoing: row.get(1)?,
                text: row.get(2)?,
                sender: row.get(3)?,
                sender_name: row.get(4)?,
                attachment: row.get::<_, Option<i64>>(5)?.map(AttachmentKind::from_code),
            })
        })?;
        let mut output: Vec<_> = rows.collect::<rusqlite::Result<_>>()?;
        output.reverse();
        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        os::unix::fs::{MetadataExt, PermissionsExt, symlink},
    };

    #[test]
    fn history_and_sqlite_sidecars_are_private() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("chats.sqlite3");
        let assert_private = |name: &str| -> Result<()> {
            let meta = fs::symlink_metadata(dir.path().join(name))?;
            assert!(meta.is_file());
            assert_eq!(meta.mode() & 0o777, 0o600, "{name}");
            assert_eq!(meta.uid(), rustix::process::geteuid().as_raw());
            assert_eq!(meta.nlink(), 1);
            Ok(())
        };
        drop(Store::open(Some(&path))?);
        assert_private("chats.sqlite3")?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644))?;
        let mut store = Store::open(Some(&path))?;
        assert_private("chats.sqlite3")?;
        {
            let tx = store.0.transaction()?;
            tx.execute_batch("INSERT INTO peers VALUES ('test', 'peer', 'Synthetic', NULL);")?;
            assert_private("chats.sqlite3-journal")?;
            tx.rollback()?;
        }
        store.0.execute_batch(
            "PRAGMA journal_mode = WAL;
             INSERT INTO peers VALUES ('test', 'peer', 'Synthetic', NULL);",
        )?;
        assert_private("chats.sqlite3-wal")?;
        assert_private("chats.sqlite3-shm")?;
        Ok(())
    }

    #[test]
    fn history_and_sidecars_reject_unsafe_paths_without_touching_target() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("chats.sqlite3");
        let target = dir.path().join("sentinel");
        fs::write(&target, b"fixture")?;
        for name in [
            "chats.sqlite3",
            "chats.sqlite3-journal",
            "chats.sqlite3-wal",
            "chats.sqlite3-shm",
        ] {
            let candidate = dir.path().join(name);
            symlink(&target, &candidate)?;
            assert!(Store::open(Some(&path)).is_err(), "followed {name}");
            fs::remove_file(&candidate)?;
            fs::hard_link(&target, &candidate)?;
            assert!(
                Store::open(Some(&path)).is_err(),
                "accepted hard link {name}"
            );
            fs::remove_file(&candidate)?;
        }
        fs::create_dir(&path)?;
        assert!(Store::open(Some(&path)).is_err());
        assert_eq!(fs::read(&target)?, b"fixture");
        Ok(())
    }
    #[test]
    fn migrates_existing_direct_chat_and_preserves_tombstones() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("chats.sqlite3");
        {
            let old = Connection::open(&path)?;
            old.execute_batch("CREATE TABLE peers(account TEXT, peer TEXT, name TEXT, number TEXT, PRIMARY KEY(account,peer));
                CREATE TABLE messages(account TEXT,peer TEXT,ts INTEGER,outgoing INTEGER,body TEXT, PRIMARY KEY(account,peer,ts,outgoing));
                INSERT INTO peers VALUES ('me','p','Pat',NULL);
                INSERT INTO messages VALUES ('me','p',41,0,'existing'), ('me','p',42,0,NULL);")?;
        }
        let mut db = Store::open(Some(&path))?;
        db.change(
            "me",
            &Peer::new("p", Some("Pat"), None),
            &Change::Message(Message::new(42, false, "redelivered".into())),
        )?;
        assert_eq!(
            db.history("me", "p", None)?,
            vec![Message::new(41, false, "existing".into())]
        );
        assert_eq!(db.threads("me")?[0].0.name, "Pat");
        assert_eq!(Store::open(Some(&path))?.history("me", "p", None)?.len(), 1);
        Ok(())
    }

    #[test]
    fn attachment_summary_migrates_reopens_and_respects_deletion() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("chats.sqlite3");
        {
            let old = Connection::open(&path)?;
            old.execute_batch("CREATE TABLE peers(account TEXT, peer TEXT, name TEXT, number TEXT, PRIMARY KEY(account,peer));
                CREATE TABLE messages(account TEXT,peer TEXT,ts INTEGER,outgoing INTEGER,body TEXT,
                    sender TEXT NOT NULL,sender_name TEXT,PRIMARY KEY(account,peer,ts,outgoing,sender));
                INSERT INTO peers VALUES ('me','group:abc','Friends',NULL);
                INSERT INTO messages VALUES ('me','group:abc',41,0,'existing','member','Member'),
                                            ('me','group:abc',42,0,NULL,'member',NULL);
                PRAGMA user_version=1;")?;
        }
        let peer = Peer::new("group:abc", Some("Friends"), None);
        let mut attachment = Message::new(42, false, String::new());
        attachment.sender = "member".into();
        attachment.attachment = Some(AttachmentKind::Image);
        let mut store = Store::open(Some(&path))?;
        assert!(!store.change("me", &peer, &Change::Message(attachment.clone()))?);
        let old = &store.history("me", &peer.id, None)?[0];
        assert_eq!(old.text, "existing");
        assert_eq!(old.sender, "member");
        assert_eq!(old.attachment, None);
        attachment.timestamp = 43;
        let item = Change::Message(attachment.clone());
        assert!(store.change("me", &peer, &item)?);
        assert!(!store.change("me", &peer, &item)?);
        drop(store);

        let mut reopened = Store::open(Some(&path))?;
        assert_eq!(reopened.history("me", &peer.id, None)?[1], attachment);
        assert_eq!(reopened.threads("me")?[0].1, attachment);
        assert!(reopened.has_image("me", &peer.id, &attachment.cursor())?);
        assert!(!reopened.has_image("other", &peer.id, &attachment.cursor())?);
        assert!(!reopened.has_image("me", &peer.id, &(43, false, "other".into()))?);
        assert!(!reopened.has_image("me", &peer.id, &(41, false, "member".into()))?);
        assert!(reopened.history("other", &peer.id, None)?.is_empty());
        reopened.change(
            "me",
            &peer,
            &Change::Delete {
                timestamp: 43,
                outgoing: false,
                sender: "member".into(),
            },
        )?;
        assert!(!reopened.change("me", &peer, &item)?);
        assert!(!reopened.has_image("me", &peer.id, &attachment.cursor())?);
        assert_eq!(reopened.history("me", &peer.id, None)?.len(), 1);
        Ok(())
    }

    #[test]
    fn group_deletion_and_pagination_use_sender_as_part_of_the_key() -> Result<()> {
        let mut db = Store::open(None)?;
        let peer = Peer::new("group:abc", Some("Friends"), None);
        for n in 0..82 {
            let mut m = Message::new(42, false, format!("message {n}"));
            m.sender = format!("member{n:02}");
            m.sender_name = Some(format!("Member {n}"));
            db.change("me", &peer, &Change::Message(m))?;
        }
        db.change(
            "me",
            &peer,
            &Change::Delete {
                timestamp: 42,
                outgoing: false,
                sender: "member10".into(),
            },
        )?;
        let page = db.history("me", &peer.id, None)?;
        assert_eq!(page.len(), 80);
        assert!(!page.iter().any(|m| m.sender == "member10"));
        let earlier = db.history("me", &peer.id, Some(&page[0].cursor()))?;
        assert_eq!(earlier.len(), 1);
        assert_eq!(earlier[0].sender_name.as_deref(), Some("Member 0"));
        Ok(())
    }

    #[test]
    fn scopes_history_and_never_restores_a_deleted_message() -> Result<()> {
        let mut db = Store::open(None)?;
        let peer = Peer::new("a", Some("Alice"), None);
        let text = Change::Message(Message::new(42, false, "hello".into()));
        assert!(db.change("one", &peer, &text)?);
        assert!(!db.change("one", &peer, &text)?);
        assert_eq!(db.history("one", "a", None)?.len(), 1);
        assert!(db.threads("two")?.is_empty());
        db.change(
            "one",
            &peer,
            &Change::Delete {
                timestamp: 42,
                outgoing: false,
                sender: String::new(),
            },
        )?;
        assert!(!db.change("one", &peer, &text)?);
        assert!(db.history("one", "a", None)?.is_empty());
        Ok(())
    }
}
#[test]
fn queues_image_cleanup_only_after_last_reference_and_survives_restart() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("history.sqlite3");
    let mut store = Store::open(Some(&path))?;
    let peer = Peer::new("peer", None, None);
    let other = Peer::new("other", None, None);
    let image = crate::media::ImageRef::from_wire(&serde_json::json!({
        "sgiCacheHandle": format!("v1-{}", "a".repeat(64)), "size": 32, "contentType": "image/png"
    }))
    .unwrap();
    let mut message = Message::new(42, false, String::new());
    message.attachment = Some(AttachmentKind::Image);
    let received = Change::Message(message);
    let deleted = Change::Delete {
        timestamp: 42,
        outgoing: false,
        sender: String::new(),
    };
    let queued = |store: &Store| -> Result<u32> {
        Ok(store.0.query_row(
            "SELECT COUNT(*) FROM image_purge WHERE account='me'",
            [],
            |row| row.get(0),
        )?)
    };
    store.change_with_image("me", &peer, &received, Some(&image))?;
    store.change_with_image("me", &other, &received, Some(&image))?;
    store.change_with_image("another-account", &peer, &received, Some(&image))?;
    store.change("me", &peer, &deleted)?;
    assert_eq!(queued(&store)?, 0);
    assert!(!store.change_with_image("me", &peer, &received, Some(&image))?);
    assert_eq!(queued(&store)?, 0);
    drop(store);
    let mut store = Store::open(Some(&path))?;
    let cursor = (42, false, String::new());
    assert_eq!(store.image_handle("me", &peer.id, &cursor)?, None);
    assert_eq!(
        store.image_handle("me", &other.id, &cursor)?.as_deref(),
        Some(image.handle())
    );
    assert_eq!(
        store.recent_image_handles("me", &other.id, 64)?,
        vec![(cursor, image.handle().into())]
    );
    store.change("me", &other, &deleted)?;
    assert_eq!(queued(&store)?, 1);
    drop(store);
    let store = Store::open(Some(&path))?;
    assert_eq!(queued(&store)?, 1);
    Ok(())
}
