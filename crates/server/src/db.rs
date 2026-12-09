use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OptionalExtension};

use crate::error::{ApiError, ApiResult};
use crate::models::*;
use crate::util;

pub const STORE_DIR_NAME: &str = ".glx-review";

pub struct StoredFile {
    pub id: String,
    pub version_id: String,
    pub rel_path: String,
    pub name: String,
    pub mime: String,
    pub size: i64,
    pub sha256: String,
    pub storage_path: String,
}

pub struct WorkspaceDb {
    pub root: PathBuf,
    pub store: PathBuf,
    pub conn: Connection,
}

const SCHEMA: &str = r#"
PRAGMA journal_mode = WAL;
PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS projects (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  brand TEXT NOT NULL DEFAULT '',
  project_date TEXT NOT NULL DEFAULT '',
  folder_path TEXT NOT NULL UNIQUE,
  created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS versions (
  id TEXT PRIMARY KEY,
  project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
  version_no INTEGER NOT NULL,
  label TEXT NOT NULL,
  note TEXT NOT NULL DEFAULT '',
  created_at TEXT NOT NULL,
  UNIQUE(project_id, version_no)
);

CREATE TABLE IF NOT EXISTS version_files (
  id TEXT PRIMARY KEY,
  version_id TEXT NOT NULL REFERENCES versions(id) ON DELETE CASCADE,
  rel_path TEXT NOT NULL,
  name TEXT NOT NULL,
  mime TEXT NOT NULL,
  kind TEXT NOT NULL,
  size INTEGER NOT NULL,
  sha256 TEXT NOT NULL,
  storage_path TEXT NOT NULL,
  UNIQUE(version_id, rel_path)
);

CREATE TABLE IF NOT EXISTS devices (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  kind TEXT NOT NULL,
  platform TEXT NOT NULL DEFAULT '',
  status TEXT NOT NULL,
  token_hash TEXT,
  pair_token TEXT,
  can_download INTEGER NOT NULL DEFAULT 0,
  host TEXT,
  port INTEGER,
  receive_root TEXT,
  created_at TEXT NOT NULL,
  authorized_at TEXT,
  last_seen_at TEXT
);

CREATE TABLE IF NOT EXISTS version_assignments (
  version_id TEXT NOT NULL REFERENCES versions(id) ON DELETE CASCADE,
  device_id TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
  created_at TEXT NOT NULL,
  PRIMARY KEY (version_id, device_id)
);

CREATE TABLE IF NOT EXISTS file_reviews (
  id TEXT PRIMARY KEY,
  version_id TEXT NOT NULL REFERENCES versions(id) ON DELETE CASCADE,
  file_id TEXT NOT NULL REFERENCES version_files(id) ON DELETE CASCADE,
  device_id TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
  decision TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  UNIQUE(file_id, device_id)
);

CREATE TABLE IF NOT EXISTS comments (
  id TEXT PRIMARY KEY,
  version_id TEXT NOT NULL REFERENCES versions(id) ON DELETE CASCADE,
  file_id TEXT NOT NULL REFERENCES version_files(id) ON DELETE CASCADE,
  device_id TEXT,
  author_name TEXT NOT NULL,
  author_role TEXT NOT NULL,
  body TEXT NOT NULL,
  timecode_ms INTEGER,
  created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS deliveries (
  id TEXT PRIMARY KEY,
  version_id TEXT NOT NULL REFERENCES versions(id) ON DELETE CASCADE,
  device_id TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
  status TEXT NOT NULL,
  total_bytes INTEGER NOT NULL,
  transferred_bytes INTEGER NOT NULL DEFAULT 0,
  target_path TEXT,
  error TEXT,
  created_at TEXT NOT NULL,
  finished_at TEXT
);

CREATE TABLE IF NOT EXISTS delivery_files (
  id TEXT PRIMARY KEY,
  delivery_id TEXT NOT NULL REFERENCES deliveries(id) ON DELETE CASCADE,
  file_id TEXT NOT NULL REFERENCES version_files(id) ON DELETE CASCADE,
  rel_path TEXT NOT NULL,
  size INTEGER NOT NULL,
  sha256 TEXT NOT NULL,
  transferred_bytes INTEGER NOT NULL DEFAULT 0,
  status TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_versions_project ON versions(project_id);
CREATE INDEX IF NOT EXISTS idx_files_version ON version_files(version_id);
CREATE INDEX IF NOT EXISTS idx_comments_version ON comments(version_id);
CREATE INDEX IF NOT EXISTS idx_deliveries_version ON deliveries(version_id);
"#;

impl WorkspaceDb {
    pub fn open(root: &Path) -> ApiResult<WorkspaceDb> {
        if !root.is_dir() {
            return Err(ApiError::BadRequest(format!(
                "工作区目录不存在：{}",
                root.display()
            )));
        }
        let store = root.join(STORE_DIR_NAME);
        std::fs::create_dir_all(store.join("snapshots"))?;
        let db_path = store.join("review.db");
        let conn = Connection::open(&db_path)?;
        conn.execute_batch(SCHEMA)?;
        Ok(WorkspaceDb {
            root: root.to_path_buf(),
            store,
            conn,
        })
    }

    pub fn snapshot_dir(&self, project_id: &str, version_id: &str) -> PathBuf {
        self.store
            .join("snapshots")
            .join(project_id)
            .join(version_id)
    }

    pub fn free_bytes(&self) -> u64 {
        fs2::available_space(&self.store).unwrap_or(0)
    }

    // ---------- 项目 ----------

    pub fn list_projects(&self) -> ApiResult<Vec<Project>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, brand, project_date, folder_path, created_at FROM projects ORDER BY created_at DESC",
        )?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let mut projects = Vec::new();
        for (id, name, brand, project_date, folder_path, created_at) in rows {
            let versions = self.list_versions(&id)?;
            let latest = versions.first().cloned();
            projects.push(Project {
                id,
                name,
                brand,
                project_date,
                folder_path,
                created_at,
                version_count: versions.len() as i64,
                latest_version: latest,
            });
        }
        Ok(projects)
    }

    pub fn get_project(&self, id: &str) -> ApiResult<Project> {
        let row = self
            .conn
            .query_row(
                "SELECT id, name, brand, project_date, folder_path, created_at FROM projects WHERE id = ?1",
                params![id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, String>(4)?,
                        row.get::<_, String>(5)?,
                    ))
                },
            )
            .optional()?;
        let (id, name, brand, project_date, folder_path, created_at) =
            row.ok_or_else(|| ApiError::NotFound("项目不存在".into()))?;
        let versions = self.list_versions(&id)?;
        Ok(Project {
            id,
            name,
            brand,
            project_date,
            folder_path,
            created_at,
            version_count: versions.len() as i64,
            latest_version: versions.first().cloned(),
        })
    }

    pub fn find_project_by_folder(&self, folder: &str) -> ApiResult<Option<Project>> {
        let id: Option<String> = self
            .conn
            .query_row(
                "SELECT id FROM projects WHERE folder_path = ?1",
                params![folder],
                |row| row.get(0),
            )
            .optional()?;
        match id {
            Some(id) => Ok(Some(self.get_project(&id)?)),
            None => Ok(None),
        }
    }

    pub fn insert_project(
        &self,
        name: &str,
        brand: &str,
        project_date: &str,
        folder: &str,
    ) -> ApiResult<Project> {
        let id = uuid::Uuid::new_v4().to_string();
        self.conn.execute(
            "INSERT INTO projects (id, name, brand, project_date, folder_path, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id, name, brand, project_date, folder, util::now_iso()],
        )?;
        self.get_project(&id)
    }

    // ---------- 版本 ----------

    pub fn next_version_no(&self, project_id: &str) -> ApiResult<i64> {
        let max: Option<i64> = self.conn.query_row(
            "SELECT MAX(version_no) FROM versions WHERE project_id = ?1",
            params![project_id],
            |row| row.get(0),
        )?;
        Ok(max.unwrap_or(0) + 1)
    }

    pub fn list_versions(&self, project_id: &str) -> ApiResult<Vec<VersionSummary>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, project_id, version_no, label, note, created_at FROM versions WHERE project_id = ?1 ORDER BY version_no DESC",
        )?;
        let rows = stmt
            .query_map(params![project_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        rows.into_iter()
            .map(|(id, project_id, version_no, label, note, created_at)| {
                self.build_version_summary(id, project_id, version_no, label, note, created_at)
            })
            .collect()
    }

    pub fn get_version_summary(&self, version_id: &str) -> ApiResult<VersionSummary> {
        let row = self
            .conn
            .query_row(
                "SELECT id, project_id, version_no, label, note, created_at FROM versions WHERE id = ?1",
                params![version_id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, i64>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, String>(4)?,
                        row.get::<_, String>(5)?,
                    ))
                },
            )
            .optional()?;
        let (id, project_id, version_no, label, note, created_at) =
            row.ok_or_else(|| ApiError::NotFound("版本不存在".into()))?;
        self.build_version_summary(id, project_id, version_no, label, note, created_at)
    }

    fn build_version_summary(
        &self,
        id: String,
        project_id: String,
        version_no: i64,
        label: String,
        note: String,
        created_at: String,
    ) -> ApiResult<VersionSummary> {
        let (file_count, total_bytes): (i64, i64) = self.conn.query_row(
            "SELECT COUNT(*), COALESCE(SUM(size), 0) FROM version_files WHERE version_id = ?1",
            params![id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let comment_count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM comments WHERE version_id = ?1",
            params![id],
            |row| row.get(0),
        )?;
        let delivered: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM deliveries WHERE version_id = ?1 AND status = 'completed'",
            params![id],
            |row| row.get(0),
        )?;
        let mut stmt = self.conn.prepare(
            "SELECT d.id, d.name FROM version_assignments a JOIN devices d ON d.id = a.device_id WHERE a.version_id = ?1 ORDER BY a.created_at",
        )?;
        let assigned_devices = stmt
            .query_map(params![id], |row| {
                Ok(AssignedDevice {
                    device_id: row.get(0)?,
                    device_name: row.get(1)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let status = self.compute_version_status(&id)?;
        Ok(VersionSummary {
            id,
            project_id,
            version_no,
            label,
            note,
            status,
            created_at,
            file_count,
            total_bytes,
            comment_count,
            delivered: delivered > 0,
            assigned_devices,
        })
    }

    /// 版本状态完全由“具体版本 + 具体文件”的审核决定推导出来：
    /// 任一文件被要求修改 → 需要修改；全部文件通过 → 审核通过；否则仍在审核中。
    pub fn compute_version_status(&self, version_id: &str) -> ApiResult<String> {
        let mut stmt = self.conn.prepare(
            "SELECT f.id,
                    (SELECT COUNT(*) FROM file_reviews r WHERE r.file_id = f.id AND r.decision = 'changes_requested'),
                    (SELECT COUNT(*) FROM file_reviews r WHERE r.file_id = f.id AND r.decision = 'approved')
             FROM version_files f WHERE f.version_id = ?1",
        )?;
        let rows = stmt
            .query_map(params![version_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, i64>(2)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        if rows.is_empty() {
            return Ok("submitted".to_string());
        }
        let mut all_approved = true;
        for (_, changes, approved) in &rows {
            if *changes > 0 {
                return Ok("changes_requested".to_string());
            }
            if *approved == 0 {
                all_approved = false;
            }
        }
        Ok(if all_approved {
            "approved".to_string()
        } else {
            "submitted".to_string()
        })
    }

    pub fn file_review_status(&self, file_id: &str) -> ApiResult<String> {
        let (changes, approved): (i64, i64) = self.conn.query_row(
            "SELECT
               (SELECT COUNT(*) FROM file_reviews WHERE file_id = ?1 AND decision = 'changes_requested'),
               (SELECT COUNT(*) FROM file_reviews WHERE file_id = ?1 AND decision = 'approved')",
            params![file_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        Ok(if changes > 0 {
            "changes_requested".to_string()
        } else if approved > 0 {
            "approved".to_string()
        } else {
            "pending".to_string()
        })
    }

    pub fn list_version_files(&self, version_id: &str) -> ApiResult<Vec<VersionFile>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, version_id, rel_path, name, mime, kind, size, sha256 FROM version_files WHERE version_id = ?1 ORDER BY rel_path",
        )?;
        let rows = stmt
            .query_map(params![version_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, i64>(6)?,
                    row.get::<_, String>(7)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let mut files = Vec::new();
        for (id, version_id, rel_path, name, mime, kind, size, sha256) in rows {
            let mut dstmt = self.conn.prepare(
                "SELECT r.device_id, d.name, r.decision, r.updated_at
                 FROM file_reviews r JOIN devices d ON d.id = r.device_id
                 WHERE r.file_id = ?1 ORDER BY r.updated_at",
            )?;
            let decisions = dstmt
                .query_map(params![id], |row| {
                    Ok(FileDecision {
                        device_id: row.get(0)?,
                        device_name: row.get(1)?,
                        decision: row.get(2)?,
                        updated_at: row.get(3)?,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;
            let review_status = self.file_review_status(&id)?;
            files.push(VersionFile {
                id,
                version_id,
                rel_path,
                name,
                mime,
                kind: kind.clone(),
                previewable: kind_is_previewable(&kind),
                size,
                sha256,
                review_status,
                decisions,
            });
        }
        Ok(files)
    }

    pub fn get_file(&self, file_id: &str) -> ApiResult<StoredFile> {
        self.conn
            .query_row(
                "SELECT id, version_id, rel_path, name, mime, size, sha256, storage_path FROM version_files WHERE id = ?1",
                params![file_id],
                |row| {
                    Ok(StoredFile {
                        id: row.get(0)?,
                        version_id: row.get(1)?,
                        rel_path: row.get(2)?,
                        name: row.get(3)?,
                        mime: row.get(4)?,
                        size: row.get(5)?,
                        sha256: row.get(6)?,
                        storage_path: row.get(7)?,
                    })
                },
            )
            .optional()?
            .ok_or_else(|| ApiError::NotFound("文件不存在".into()))
    }

    pub fn file_project_id(&self, file_id: &str) -> ApiResult<String> {
        self.conn
            .query_row(
                "SELECT v.project_id FROM version_files f JOIN versions v ON v.id = f.version_id WHERE f.id = ?1",
                params![file_id],
                |row| row.get(0),
            )
            .optional()?
            .ok_or_else(|| ApiError::NotFound("文件不存在".into()))
    }

    // ---------- 评论 ----------

    pub fn list_comments(&self, version_id: &str) -> ApiResult<Vec<Comment>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, version_id, file_id, device_id, author_name, author_role, body, timecode_ms, created_at
             FROM comments WHERE version_id = ?1 ORDER BY created_at",
        )?;
        let rows = stmt
            .query_map(params![version_id], |row| {
                Ok(Comment {
                    id: row.get(0)?,
                    version_id: row.get(1)?,
                    file_id: row.get(2)?,
                    device_id: row.get(3)?,
                    author_name: row.get(4)?,
                    author_role: row.get(5)?,
                    body: row.get(6)?,
                    timecode_ms: row.get(7)?,
                    created_at: row.get(8)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    #[expect(clippy::too_many_arguments, reason = "参数对应单条评论的存储字段")]
    pub fn insert_comment(
        &self,
        version_id: &str,
        file_id: &str,
        device_id: Option<&str>,
        author_name: &str,
        author_role: &str,
        body: &str,
        timecode_ms: Option<i64>,
    ) -> ApiResult<Comment> {
        let id = uuid::Uuid::new_v4().to_string();
        let created_at = util::now_iso();
        self.conn.execute(
            "INSERT INTO comments (id, version_id, file_id, device_id, author_name, author_role, body, timecode_ms, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![id, version_id, file_id, device_id, author_name, author_role, body, timecode_ms, created_at],
        )?;
        Ok(Comment {
            id,
            version_id: version_id.to_string(),
            file_id: file_id.to_string(),
            device_id: device_id.map(|d| d.to_string()),
            author_name: author_name.to_string(),
            author_role: author_role.to_string(),
            body: body.to_string(),
            timecode_ms,
            created_at,
        })
    }

    // ---------- 审核决定 ----------

    pub fn upsert_decision(
        &self,
        version_id: &str,
        file_id: &str,
        device_id: &str,
        decision: &str,
    ) -> ApiResult<()> {
        let id = uuid::Uuid::new_v4().to_string();
        self.conn.execute(
            "INSERT INTO file_reviews (id, version_id, file_id, device_id, decision, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(file_id, device_id) DO UPDATE SET decision = excluded.decision, updated_at = excluded.updated_at",
            params![id, version_id, file_id, device_id, decision, util::now_iso()],
        )?;
        Ok(())
    }

    // ---------- 设备 ----------

    pub fn list_devices(&self) -> ApiResult<Vec<Device>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, kind, platform, status, can_download, host, port, receive_root, created_at, authorized_at, last_seen_at
             FROM devices ORDER BY created_at DESC",
        )?;
        let rows = stmt
            .query_map([], |row| {
                Ok(Device {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    kind: row.get(2)?,
                    platform: row.get(3)?,
                    status: row.get(4)?,
                    can_download: row.get::<_, i64>(5)? != 0,
                    host: row.get(6)?,
                    port: row.get(7)?,
                    receive_root: row.get(8)?,
                    created_at: row.get(9)?,
                    authorized_at: row.get(10)?,
                    last_seen_at: row.get(11)?,
                    online: false,
                    assigned_version_count: 0,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let mut devices = rows;
        for device in devices.iter_mut() {
            device.assigned_version_count = self.conn.query_row(
                "SELECT COUNT(*) FROM version_assignments WHERE device_id = ?1",
                params![device.id],
                |row| row.get(0),
            )?;
        }
        Ok(devices)
    }

    pub fn get_device(&self, id: &str) -> ApiResult<Device> {
        self.conn
            .query_row(
                "SELECT id, name, kind, platform, status, can_download, host, port, receive_root, created_at, authorized_at, last_seen_at
                 FROM devices WHERE id = ?1",
                params![id],
                |row| {
                    Ok(Device {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        kind: row.get(2)?,
                        platform: row.get(3)?,
                        status: row.get(4)?,
                        can_download: row.get::<_, i64>(5)? != 0,
                        host: row.get(6)?,
                        port: row.get(7)?,
                        receive_root: row.get(8)?,
                        created_at: row.get(9)?,
                        authorized_at: row.get(10)?,
                        last_seen_at: row.get(11)?,
                        online: false,
                        assigned_version_count: 0,
                    })
                },
            )
            .optional()?
            .ok_or_else(|| ApiError::NotFound("设备不存在".into()))
    }

    pub fn find_device_by_token_hash(&self, token_hash: &str) -> ApiResult<Option<Device>> {
        let id: Option<String> = self
            .conn
            .query_row(
                "SELECT id FROM devices WHERE token_hash = ?1",
                params![token_hash],
                |row| row.get(0),
            )
            .optional()?;
        match id {
            Some(id) => Ok(Some(self.get_device(&id)?)),
            None => Ok(None),
        }
    }

    #[expect(clippy::too_many_arguments, reason = "参数对应单台设备的存储字段")]
    pub fn insert_device(
        &self,
        name: &str,
        kind: &str,
        platform: &str,
        status: &str,
        token_hash: Option<&str>,
        host: Option<&str>,
        port: Option<i64>,
    ) -> ApiResult<Device> {
        let id = uuid::Uuid::new_v4().to_string();
        self.conn.execute(
            "INSERT INTO devices (id, name, kind, platform, status, token_hash, can_download, host, port, created_at, last_seen_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, ?7, ?8, ?9, ?9)",
            params![id, name, kind, platform, status, token_hash, host, port, util::now_iso()],
        )?;
        self.get_device(&id)
    }

    pub fn set_device_token(&self, id: &str, token_hash: &str) -> ApiResult<()> {
        self.conn.execute(
            "UPDATE devices SET token_hash = ?2 WHERE id = ?1",
            params![id, token_hash],
        )?;
        Ok(())
    }

    /// 接收端的配对令牌需要原样保存，创作者服务端要用它向接收端发起传输。
    pub fn set_device_pair_token(&self, id: &str, token: &str) -> ApiResult<()> {
        self.conn.execute(
            "UPDATE devices SET pair_token = ?2 WHERE id = ?1",
            params![id, token],
        )?;
        Ok(())
    }

    pub fn device_pair_token(&self, id: &str) -> ApiResult<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT pair_token FROM devices WHERE id = ?1",
                params![id],
                |row| row.get::<_, Option<String>>(0),
            )
            .optional()?
            .flatten())
    }

    pub fn set_device_status(&self, id: &str, status: &str) -> ApiResult<()> {
        let authorized_at = if status == "authorized" {
            Some(util::now_iso())
        } else {
            None
        };
        self.conn.execute(
            "UPDATE devices SET status = ?2, authorized_at = COALESCE(?3, authorized_at) WHERE id = ?1",
            params![id, status, authorized_at],
        )?;
        Ok(())
    }

    pub fn update_device(
        &self,
        id: &str,
        name: Option<&str>,
        can_download: Option<bool>,
    ) -> ApiResult<Device> {
        if let Some(name) = name {
            self.conn.execute(
                "UPDATE devices SET name = ?2 WHERE id = ?1",
                params![id, name],
            )?;
        }
        if let Some(can_download) = can_download {
            self.conn.execute(
                "UPDATE devices SET can_download = ?2 WHERE id = ?1",
                params![id, can_download as i64],
            )?;
        }
        self.get_device(id)
    }

    pub fn set_device_endpoint(
        &self,
        id: &str,
        host: &str,
        port: i64,
        receive_root: Option<&str>,
    ) -> ApiResult<()> {
        self.conn.execute(
            "UPDATE devices SET host = ?2, port = ?3, receive_root = COALESCE(?4, receive_root) WHERE id = ?1",
            params![id, host, port, receive_root],
        )?;
        Ok(())
    }

    pub fn touch_device(&self, id: &str) -> ApiResult<()> {
        self.conn.execute(
            "UPDATE devices SET last_seen_at = ?2 WHERE id = ?1",
            params![id, util::now_iso()],
        )?;
        Ok(())
    }

    pub fn device_token_hash(&self, id: &str) -> ApiResult<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT token_hash FROM devices WHERE id = ?1",
                params![id],
                |row| row.get::<_, Option<String>>(0),
            )
            .optional()?
            .flatten())
    }

    pub fn is_assigned(&self, version_id: &str, device_id: &str) -> ApiResult<bool> {
        let count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM version_assignments WHERE version_id = ?1 AND device_id = ?2",
            params![version_id, device_id],
            |row| row.get(0),
        )?;
        Ok(count > 0)
    }

    pub fn assigned_device_ids(&self, version_id: &str) -> ApiResult<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT device_id FROM version_assignments WHERE version_id = ?1")?;
        let ids = stmt
            .query_map(params![version_id], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(ids)
    }

    pub fn assign_devices(&self, version_id: &str, device_ids: &[String]) -> ApiResult<()> {
        let now = util::now_iso();
        for device_id in device_ids {
            self.conn.execute(
                "INSERT OR IGNORE INTO version_assignments (version_id, device_id, created_at) VALUES (?1, ?2, ?3)",
                params![version_id, device_id, now],
            )?;
        }
        Ok(())
    }

    // ---------- 交付 ----------

    pub fn interrupt_deliveries(&self) -> ApiResult<()> {
        self.conn.execute(
            "UPDATE deliveries SET status = 'failed', error = ?1, finished_at = ?2
             WHERE status IN ('preparing', 'transferring')",
            params![
                "服务停止导致传输中断。请点击“继续传输”从断点恢复。",
                util::now_iso()
            ],
        )?;
        Ok(())
    }

    pub fn insert_delivery(
        &self,
        version_id: &str,
        device_id: &str,
        total_bytes: i64,
        files: &[(String, String, i64, String)],
    ) -> ApiResult<String> {
        let id = uuid::Uuid::new_v4().to_string();
        self.conn.execute(
            "INSERT INTO deliveries (id, version_id, device_id, status, total_bytes, transferred_bytes, created_at)
             VALUES (?1, ?2, ?3, 'preparing', ?4, 0, ?5)",
            params![id, version_id, device_id, total_bytes, util::now_iso()],
        )?;
        for (file_id, rel_path, size, sha256) in files {
            self.conn.execute(
                "INSERT INTO delivery_files (id, delivery_id, file_id, rel_path, size, sha256, transferred_bytes, status)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, 'pending')",
                params![uuid::Uuid::new_v4().to_string(), id, file_id, rel_path, size, sha256],
            )?;
        }
        Ok(id)
    }

    pub fn list_deliveries(&self, version_id: Option<&str>) -> ApiResult<Vec<Delivery>> {
        let mut stmt = self.conn.prepare(
            "SELECT d.id, d.version_id, v.label, v.project_id, p.name, d.device_id, dev.name, d.status,
                    d.total_bytes, d.transferred_bytes, d.target_path, d.error, d.created_at, d.finished_at
             FROM deliveries d
             JOIN versions v ON v.id = d.version_id
             JOIN projects p ON p.id = v.project_id
             JOIN devices dev ON dev.id = d.device_id
             WHERE (?1 IS NULL OR d.version_id = ?1)
             ORDER BY d.created_at DESC",
        )?;
        let rows = stmt
            .query_map(params![version_id], |row| {
                Ok(Delivery {
                    id: row.get(0)?,
                    version_id: row.get(1)?,
                    version_label: row.get(2)?,
                    project_id: row.get(3)?,
                    project_name: row.get(4)?,
                    device_id: row.get(5)?,
                    device_name: row.get(6)?,
                    status: row.get(7)?,
                    total_bytes: row.get(8)?,
                    transferred_bytes: row.get(9)?,
                    target_path: row.get(10)?,
                    error: row.get(11)?,
                    created_at: row.get(12)?,
                    finished_at: row.get(13)?,
                    files: Vec::new(),
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let mut deliveries = rows;
        for delivery in deliveries.iter_mut() {
            delivery.files = self.delivery_files(&delivery.id)?;
        }
        Ok(deliveries)
    }

    pub fn get_delivery(&self, id: &str) -> ApiResult<Delivery> {
        self.list_deliveries(None)?
            .into_iter()
            .find(|d| d.id == id)
            .ok_or_else(|| ApiError::NotFound("交付记录不存在".into()))
    }

    pub fn delivery_files(&self, delivery_id: &str) -> ApiResult<Vec<DeliveryFile>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, file_id, rel_path, size, sha256, transferred_bytes, status FROM delivery_files WHERE delivery_id = ?1 ORDER BY rel_path",
        )?;
        let rows = stmt
            .query_map(params![delivery_id], |row| {
                Ok(DeliveryFile {
                    id: row.get(0)?,
                    file_id: row.get(1)?,
                    rel_path: row.get(2)?,
                    size: row.get(3)?,
                    sha256: row.get(4)?,
                    transferred_bytes: row.get(5)?,
                    status: row.get(6)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn set_delivery_status(
        &self,
        id: &str,
        status: &str,
        error: Option<&str>,
        target_path: Option<&str>,
    ) -> ApiResult<()> {
        let finished = if status == "completed" || status == "failed" {
            Some(util::now_iso())
        } else {
            None
        };
        self.conn.execute(
            "UPDATE deliveries SET status = ?2, error = ?3, target_path = COALESCE(?4, target_path),
             finished_at = COALESCE(?5, finished_at) WHERE id = ?1",
            params![id, status, error, target_path, finished],
        )?;
        Ok(())
    }

    pub fn set_delivery_progress(&self, id: &str, transferred: i64) -> ApiResult<()> {
        self.conn.execute(
            "UPDATE deliveries SET transferred_bytes = ?2 WHERE id = ?1",
            params![id, transferred],
        )?;
        Ok(())
    }

    pub fn set_delivery_file_progress(
        &self,
        delivery_id: &str,
        file_id: &str,
        transferred: i64,
        status: &str,
    ) -> ApiResult<()> {
        self.conn.execute(
            "UPDATE delivery_files SET transferred_bytes = ?3, status = ?4 WHERE delivery_id = ?1 AND file_id = ?2",
            params![delivery_id, file_id, transferred, status],
        )?;
        Ok(())
    }
}

pub fn kind_is_previewable(kind: &str) -> bool {
    matches!(kind, "image" | "video" | "audio" | "pdf" | "text")
}
