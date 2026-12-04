use crate::model::{Change, Cursor, Message, Peer};
use anyhow::Result;
use rusqlite::{Connection, params};
use std::path::Path;

pub struct Store(Connection);

impl Store {
    pub fn open(path: Option<&Path>) -> Result<Self> {
        let mut db = match path {
            Some(path) => Connection::open(path)?,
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
        anyhow::ensure!(version <= 1, "Chat database was created by a newer version");
        if version == 0 {
            let tx = db.transaction()?;
            tx.execute_batch(
                "ALTER TABLE messages RENAME TO messages_v0;
                CREATE TABLE messages(
                    account TEXT NOT NULL, peer TEXT NOT NULL, ts INTEGER NOT NULL,
                    outgoing INTEGER NOT NULL, body TEXT, sender TEXT NOT NULL, sender_name TEXT,
                    PRIMARY KEY(account, peer, ts, outgoing, sender));
                INSERT INTO messages SELECT account,peer,ts,outgoing,body,'',NULL FROM messages_v0;
                DROP TABLE messages_v0;
                PRAGMA user_version=1;",
            )?;
            tx.commit()?;
        }
        Ok(Self(db))
    }

    pub fn change(&mut self, account: &str, peer: &Peer, change: &Change) -> Result<()> {
        let tx = self.0.transaction()?;
        tx.execute("INSERT INTO peers VALUES (?1,?2,?3,?4) ON CONFLICT(account,peer) DO UPDATE SET
             name=CASE WHEN excluded.name=excluded.peer OR excluded.name=excluded.number
                 OR (excluded.peer LIKE 'group:%' AND excluded.name='Signal group') THEN peers.name ELSE excluded.name END,
             number=COALESCE(excluded.number,peers.number)", params![account, peer.id, peer.name, peer.number])?;
        match change {
            Change::Text(m) => {
                tx.execute(
                    "INSERT OR IGNORE INTO messages VALUES (?1,?2,?3,?4,?5,?6,?7)",
                    params![
                        account,
                        peer.id,
                        m.timestamp,
                        m.outgoing,
                        m.text,
                        m.sender,
                        m.sender_name
                    ],
                )?;
            }
            Change::Delete {
                timestamp,
                outgoing,
                sender,
            } => {
                tx.execute(
                    "INSERT OR REPLACE INTO messages VALUES (?1,?2,?3,?4,NULL,?5,NULL)",
                    params![account, peer.id, timestamp, outgoing, sender],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn threads(&self, account: &str) -> Result<Vec<(Peer, Message)>> {
        let mut q = self.0.prepare("SELECT p.peer,p.name,p.number,m.ts,m.outgoing,m.body,m.sender,m.sender_name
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
            "SELECT ts,outgoing,body,sender,sender_name FROM messages WHERE account=?1 AND peer=?2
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
            &Change::Text(Message::new(42, false, "redelivered".into())),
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
    fn group_deletion_and_pagination_use_sender_as_part_of_the_key() -> Result<()> {
        let mut db = Store::open(None)?;
        let peer = Peer::new("group:abc", Some("Friends"), None);
        for n in 0..82 {
            let mut m = Message::new(42, false, format!("message {n}"));
            m.sender = format!("member{n:02}");
            m.sender_name = Some(format!("Member {n}"));
            db.change("me", &peer, &Change::Text(m))?;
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
        let text = Change::Text(Message::new(42, false, "hello".into()));
        db.change("one", &peer, &text)?;
        db.change("one", &peer, &text)?;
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
        db.change("one", &peer, &text)?;
        assert!(db.history("one", "a", None)?.is_empty());
        Ok(())
    }
}
