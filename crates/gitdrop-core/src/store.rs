// SPDX-License-Identifier: Apache-2.0
//! Local SQLite store: settings, recent workspaces, the event timeline,
//! notification rules and delivery history. Secrets never go in here; they
//! live in the OS credential vault.

use crate::Result;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub struct Store {
    conn: Connection,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct EventRecord {
    pub id: String,
    pub ts: i64,
    /// e.g. `commit.created`, `push.completed`, `workflow.failed`.
    pub kind: String,
    pub repo: String,
    pub branch: String,
    /// `local`, `github` or `relay`.
    pub source: String,
    /// `info`, `success`, `warning` or `error`.
    pub status: String,
    /// Commit SHA, workflow run id, PR number…
    pub ref_id: String,
    pub message: String,
    /// Optional JSON detail.
    pub detail: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EventFilter {
    pub repo: Option<String>,
    pub kind_prefix: Option<String>,
    pub branch: Option<String>,
    pub status: Option<String>,
    pub source: Option<String>,
    pub since: Option<i64>,
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DeliveryRecord {
    pub id: String,
    pub event_id: String,
    pub rule_id: String,
    pub destination: String,
    pub status: String,
    pub attempts: u32,
    pub ts: i64,
    pub response_code: Option<u16>,
    pub error: String,
    pub payload: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentWorkspace {
    pub path: String,
    pub name: String,
    pub last_opened: i64,
    pub pinned: bool,
}

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS workspaces (path TEXT PRIMARY KEY, name TEXT NOT NULL, last_opened INTEGER NOT NULL, pinned INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS events (
  id TEXT PRIMARY KEY, ts INTEGER NOT NULL, kind TEXT NOT NULL, repo TEXT NOT NULL, branch TEXT NOT NULL,
  source TEXT NOT NULL, status TEXT NOT NULL, ref_id TEXT NOT NULL, message TEXT NOT NULL, detail TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS events_ts ON events(ts DESC);
CREATE TABLE IF NOT EXISTS rules (id TEXT PRIMARY KEY, json TEXT NOT NULL, updated INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS workflows (id TEXT PRIMARY KEY, json TEXT NOT NULL, updated INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS deliveries (
  id TEXT PRIMARY KEY, event_id TEXT NOT NULL, rule_id TEXT NOT NULL, destination TEXT NOT NULL, status TEXT NOT NULL,
  attempts INTEGER NOT NULL, ts INTEGER NOT NULL, response_code INTEGER, error TEXT NOT NULL, payload TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS deliveries_ts ON deliveries(ts DESC);
PRAGMA user_version = 1;
"#;

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "busy_timeout", 5000)?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.execute_batch(SCHEMA)?;
        Ok(Self { conn })
    }

    // ---- settings ----
    pub fn get_setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT value FROM settings WHERE key=?1", [key], |r| {
                r.get(0)
            })
            .optional()?)
    }
    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO settings(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![key, value],
        )?;
        Ok(())
    }
    pub fn all_settings(&self) -> Result<Vec<(String, String)>> {
        let mut st = self
            .conn
            .prepare("SELECT key,value FROM settings ORDER BY key")?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    // ---- workspaces ----
    pub fn touch_workspace(&self, path: &str, name: &str, now: i64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO workspaces(path,name,last_opened) VALUES(?1,?2,?3)
             ON CONFLICT(path) DO UPDATE SET last_opened=excluded.last_opened, name=excluded.name",
            params![path, name, now],
        )?;
        Ok(())
    }
    pub fn recent_workspaces(&self, limit: u32) -> Result<Vec<RecentWorkspace>> {
        let mut st = self
            .conn
            .prepare("SELECT path,name,last_opened,pinned FROM workspaces ORDER BY pinned DESC, last_opened DESC LIMIT ?1")?;
        let rows = st.query_map([limit], |r| {
            Ok(RecentWorkspace {
                path: r.get(0)?,
                name: r.get(1)?,
                last_opened: r.get(2)?,
                pinned: r.get::<_, i64>(3)? != 0,
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }
    pub fn set_workspace_pinned(&self, path: &str, pinned: bool) -> Result<()> {
        self.conn.execute(
            "UPDATE workspaces SET pinned=?2 WHERE path=?1",
            params![path, pinned as i64],
        )?;
        Ok(())
    }
    pub fn forget_workspace(&self, path: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM workspaces WHERE path=?1", [path])?;
        Ok(())
    }

    // ---- events ----
    /// Insert an event. Returns `false` if an event with the same id already
    /// existed (duplicate suppression).
    pub fn insert_event(&self, e: &EventRecord) -> Result<bool> {
        let n = self.conn.execute(
            "INSERT OR IGNORE INTO events(id,ts,kind,repo,branch,source,status,ref_id,message,detail)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            params![e.id, e.ts, e.kind, e.repo, e.branch, e.source, e.status, e.ref_id, e.message, e.detail],
        )?;
        Ok(n == 1)
    }

    pub fn list_events(&self, f: &EventFilter) -> Result<Vec<EventRecord>> {
        let mut sql = String::from("SELECT id,ts,kind,repo,branch,source,status,ref_id,message,detail FROM events WHERE 1=1");
        let mut args: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
        let mut add = |clause: &str, v: Box<dyn rusqlite::ToSql>| {
            args.push(v);
            sql.push_str(&clause.replace('?', &format!("?{}", args.len())));
        };
        if let Some(v) = &f.repo {
            add(" AND repo=?", Box::new(v.clone()));
        }
        if let Some(v) = &f.kind_prefix {
            add(" AND kind LIKE ?", Box::new(format!("{v}%")));
        }
        if let Some(v) = &f.branch {
            add(" AND branch=?", Box::new(v.clone()));
        }
        if let Some(v) = &f.status {
            add(" AND status=?", Box::new(v.clone()));
        }
        if let Some(v) = &f.source {
            add(" AND source=?", Box::new(v.clone()));
        }
        if let Some(v) = f.since {
            add(" AND ts>=?", Box::new(v));
        }
        sql.push_str(&format!(
            " ORDER BY ts DESC LIMIT {}",
            f.limit.unwrap_or(500).min(5000)
        ));
        let mut st = self.conn.prepare(&sql)?;
        let refs: Vec<&dyn rusqlite::ToSql> = args.iter().map(|b| b.as_ref()).collect();
        let rows = st.query_map(refs.as_slice(), |r| {
            Ok(EventRecord {
                id: r.get(0)?,
                ts: r.get(1)?,
                kind: r.get(2)?,
                repo: r.get(3)?,
                branch: r.get(4)?,
                source: r.get(5)?,
                status: r.get(6)?,
                ref_id: r.get(7)?,
                message: r.get(8)?,
                detail: r.get(9)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn get_event(&self, id: &str) -> Result<Option<EventRecord>> {
        Ok(self
            .conn
            .query_row("SELECT id,ts,kind,repo,branch,source,status,ref_id,message,detail FROM events WHERE id=?1", [id], |r| {
                Ok(EventRecord {
                    id: r.get(0)?,
                    ts: r.get(1)?,
                    kind: r.get(2)?,
                    repo: r.get(3)?,
                    branch: r.get(4)?,
                    source: r.get(5)?,
                    status: r.get(6)?,
                    ref_id: r.get(7)?,
                    message: r.get(8)?,
                    detail: r.get(9)?,
                })
            })
            .optional()?)
    }

    pub fn clear_events(&self) -> Result<usize> {
        Ok(self.conn.execute("DELETE FROM events", [])?)
    }

    // ---- rules & workflows (JSON documents) ----
    fn upsert_doc(&self, table: &str, id: &str, json: &str, now: i64) -> Result<()> {
        self.conn.execute(
            &format!("INSERT INTO {table}(id,json,updated) VALUES(?1,?2,?3) ON CONFLICT(id) DO UPDATE SET json=excluded.json, updated=excluded.updated"),
            params![id, json, now],
        )?;
        Ok(())
    }
    fn list_docs(&self, table: &str) -> Result<Vec<String>> {
        let mut st = self
            .conn
            .prepare(&format!("SELECT json FROM {table} ORDER BY updated DESC"))?;
        let rows = st.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }
    pub fn upsert_rule(&self, id: &str, json: &str, now: i64) -> Result<()> {
        self.upsert_doc("rules", id, json, now)
    }
    pub fn list_rules(&self) -> Result<Vec<String>> {
        self.list_docs("rules")
    }
    pub fn delete_rule(&self, id: &str) -> Result<()> {
        self.conn.execute("DELETE FROM rules WHERE id=?1", [id])?;
        Ok(())
    }
    pub fn upsert_workflow(&self, id: &str, json: &str, now: i64) -> Result<()> {
        self.upsert_doc("workflows", id, json, now)
    }
    pub fn list_workflows(&self) -> Result<Vec<String>> {
        self.list_docs("workflows")
    }
    pub fn delete_workflow(&self, id: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM workflows WHERE id=?1", [id])?;
        Ok(())
    }

    // ---- deliveries ----
    pub fn upsert_delivery(&self, d: &DeliveryRecord) -> Result<()> {
        self.conn.execute(
            "INSERT INTO deliveries(id,event_id,rule_id,destination,status,attempts,ts,response_code,error,payload)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)
             ON CONFLICT(id) DO UPDATE SET status=excluded.status, attempts=excluded.attempts, ts=excluded.ts,
               response_code=excluded.response_code, error=excluded.error",
            params![d.id, d.event_id, d.rule_id, d.destination, d.status, d.attempts, d.ts, d.response_code, d.error, d.payload],
        )?;
        Ok(())
    }
    pub fn delivery_exists(&self, event_id: &str, rule_id: &str) -> Result<bool> {
        Ok(self
            .conn
            .query_row(
                "SELECT 1 FROM deliveries WHERE event_id=?1 AND rule_id=?2 AND status='delivered' LIMIT 1",
                params![event_id, rule_id],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }
    pub fn get_delivery(&self, id: &str) -> Result<Option<DeliveryRecord>> {
        Ok(self
            .list_deliveries_where("WHERE id=?1", id, 1)?
            .into_iter()
            .next())
    }
    pub fn list_deliveries(&self, limit: u32) -> Result<Vec<DeliveryRecord>> {
        self.list_deliveries_where("WHERE ?1=?1", "", limit)
    }
    fn list_deliveries_where(
        &self,
        clause: &str,
        arg: &str,
        limit: u32,
    ) -> Result<Vec<DeliveryRecord>> {
        let mut st = self.conn.prepare(&format!(
            "SELECT id,event_id,rule_id,destination,status,attempts,ts,response_code,error,payload FROM deliveries {clause} ORDER BY ts DESC LIMIT {limit}"
        ))?;
        let rows = st.query_map([arg], |r| {
            Ok(DeliveryRecord {
                id: r.get(0)?,
                event_id: r.get(1)?,
                rule_id: r.get(2)?,
                destination: r.get(3)?,
                status: r.get(4)?,
                attempts: r.get(5)?,
                ts: r.get(6)?,
                response_code: r.get(7)?,
                error: r.get(8)?,
                payload: r.get(9)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(id: &str, ts: i64, kind: &str) -> EventRecord {
        EventRecord {
            id: id.into(),
            ts,
            kind: kind.into(),
            repo: "r".into(),
            branch: "main".into(),
            source: "local".into(),
            status: "success".into(),
            ref_id: "abc".into(),
            message: "m".into(),
            detail: "{}".into(),
        }
    }

    #[test]
    fn events_dedupe_and_filter() {
        let s = Store::open_in_memory().unwrap();
        assert!(s.insert_event(&ev("1", 10, "commit.created")).unwrap());
        assert!(
            !s.insert_event(&ev("1", 10, "commit.created")).unwrap(),
            "duplicate suppressed"
        );
        s.insert_event(&ev("2", 20, "push.completed")).unwrap();
        let all = s.list_events(&EventFilter::default()).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].id, "2");
        let f = EventFilter {
            kind_prefix: Some("commit".into()),
            ..Default::default()
        };
        assert_eq!(s.list_events(&f).unwrap().len(), 1);
        let f = EventFilter {
            since: Some(15),
            ..Default::default()
        };
        assert_eq!(s.list_events(&f).unwrap().len(), 1);
    }

    #[test]
    fn settings_workspaces_rules() {
        let s = Store::open_in_memory().unwrap();
        s.set_setting("theme", "dark").unwrap();
        s.set_setting("theme", "light").unwrap();
        assert_eq!(s.get_setting("theme").unwrap().as_deref(), Some("light"));
        s.touch_workspace("C:/a", "a", 1).unwrap();
        s.touch_workspace("C:/b", "b", 2).unwrap();
        assert_eq!(s.recent_workspaces(10).unwrap()[0].name, "b");
        s.set_workspace_pinned("C:/a", true).unwrap();
        assert_eq!(s.recent_workspaces(10).unwrap()[0].name, "a");
        s.upsert_rule("r1", "{}", 1).unwrap();
        assert_eq!(s.list_rules().unwrap().len(), 1);
        s.delete_rule("r1").unwrap();
        assert!(s.list_rules().unwrap().is_empty());
    }

    #[test]
    fn deliveries() {
        let s = Store::open_in_memory().unwrap();
        let mut d = DeliveryRecord {
            id: "d1".into(),
            event_id: "e".into(),
            rule_id: "r".into(),
            destination: "discord".into(),
            status: "failed".into(),
            attempts: 1,
            ts: 1,
            response_code: Some(500),
            error: "x".into(),
            payload: "{}".into(),
        };
        s.upsert_delivery(&d).unwrap();
        assert!(!s.delivery_exists("e", "r").unwrap());
        d.status = "delivered".into();
        d.attempts = 2;
        s.upsert_delivery(&d).unwrap();
        assert!(s.delivery_exists("e", "r").unwrap());
        assert_eq!(s.get_delivery("d1").unwrap().unwrap().attempts, 2);
        assert_eq!(s.list_deliveries(10).unwrap().len(), 1);
    }
}
