//! Schema and migrations. All user-authored text columns are encrypted by
//! `VaultCrypto` before reaching SQLite; token/tag/entity lookups use keyed
//! blind indexes. See docs/DATABASE.md.

use rusqlite::Connection;

use crate::error::Result;

pub const SCHEMA_VERSION: i64 = 4;

const MIGRATION_V1: &str = r#"
CREATE TABLE IF NOT EXISTS meta (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS projects (
    id TEXT PRIMARY KEY,
    name_enc TEXT NOT NULL,
    description_enc TEXT NOT NULL,
    color TEXT NOT NULL DEFAULT '#8B5CF6',
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    archived INTEGER NOT NULL DEFAULT 0,
    revision INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS memories (
    id TEXT PRIMARY KEY,
    kind TEXT NOT NULL DEFAULT 'note',
    layer TEXT NOT NULL DEFAULT 'raw',
    title_enc TEXT NOT NULL,
    content_enc TEXT NOT NULL,
    summary_enc TEXT NOT NULL,
    source_type TEXT NOT NULL DEFAULT 'manual',
    source_ref_enc TEXT NOT NULL,
    folder_enc TEXT NOT NULL DEFAULT '',
    project_id TEXT REFERENCES projects(id) ON DELETE SET NULL,
    status TEXT NOT NULL DEFAULT 'active',
    sensitivity TEXT NOT NULL DEFAULT 'normal',
    locked INTEGER NOT NULL DEFAULT 0,
    pinned INTEGER NOT NULL DEFAULT 0,
    importance REAL NOT NULL DEFAULT 0.5,
    confidence REAL NOT NULL DEFAULT 1.0,
    deleted_at INTEGER,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    revision INTEGER NOT NULL DEFAULT 1,
    content_hash TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_memories_updated ON memories(updated_at DESC);
CREATE INDEX IF NOT EXISTS idx_memories_project ON memories(project_id);
CREATE INDEX IF NOT EXISTS idx_memories_layer ON memories(layer);
CREATE INDEX IF NOT EXISTS idx_memories_hash ON memories(content_hash);
CREATE INDEX IF NOT EXISTS idx_memories_deleted ON memories(deleted_at);
CREATE INDEX IF NOT EXISTS idx_memories_project_layer ON memories(project_id, layer);
CREATE INDEX IF NOT EXISTS idx_memories_filter ON memories(deleted_at, sensitivity, locked, updated_at DESC);
CREATE INDEX IF NOT EXISTS idx_memories_kind_updated ON memories(deleted_at, kind, updated_at DESC);

CREATE TABLE IF NOT EXISTS memory_tokens (
    memory_id TEXT NOT NULL REFERENCES memories(id) ON DELETE CASCADE,
    token_hash TEXT NOT NULL,
    PRIMARY KEY (memory_id, token_hash)
);
CREATE INDEX IF NOT EXISTS idx_memory_tokens_hash ON memory_tokens(token_hash);

CREATE TABLE IF NOT EXISTS memory_versions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    memory_id TEXT NOT NULL REFERENCES memories(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL,
    title_enc TEXT NOT NULL,
    content_enc TEXT NOT NULL,
    summary_enc TEXT NOT NULL,
    changed_by TEXT NOT NULL,
    change_reason TEXT NOT NULL,
    created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_versions_memory ON memory_versions(memory_id, created_at DESC);

CREATE TABLE IF NOT EXISTS tags (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name_hash TEXT NOT NULL UNIQUE,
    name_enc TEXT NOT NULL,
    created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS memory_tags (
    memory_id TEXT NOT NULL REFERENCES memories(id) ON DELETE CASCADE,
    tag_id INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
    PRIMARY KEY (memory_id, tag_id)
);
CREATE INDEX IF NOT EXISTS idx_memory_tags_tag ON memory_tags(tag_id);

CREATE TABLE IF NOT EXISTS entities (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name_hash TEXT NOT NULL UNIQUE,
    name_enc TEXT NOT NULL,
    kind TEXT NOT NULL DEFAULT 'concept',
    created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS memory_entities (
    memory_id TEXT NOT NULL REFERENCES memories(id) ON DELETE CASCADE,
    entity_id INTEGER NOT NULL REFERENCES entities(id) ON DELETE CASCADE,
    PRIMARY KEY (memory_id, entity_id)
);
CREATE INDEX IF NOT EXISTS idx_memory_entities_entity ON memory_entities(entity_id);

CREATE TABLE IF NOT EXISTS relationships (
    id TEXT PRIMARY KEY,
    from_id TEXT NOT NULL,
    to_id TEXT NOT NULL,
    relation TEXT NOT NULL,
    confidence REAL NOT NULL DEFAULT 1.0,
    confirmed INTEGER NOT NULL DEFAULT 0,
    origin TEXT NOT NULL DEFAULT 'user',
    evidence_enc TEXT NOT NULL DEFAULT '',
    created_at INTEGER NOT NULL,
    UNIQUE(from_id, to_id, relation)
);
CREATE INDEX IF NOT EXISTS idx_relationships_from ON relationships(from_id);
CREATE INDEX IF NOT EXISTS idx_relationships_to ON relationships(to_id);

CREATE TABLE IF NOT EXISTS attachments (
    id TEXT PRIMARY KEY,
    memory_id TEXT NOT NULL REFERENCES memories(id) ON DELETE CASCADE,
    filename_enc TEXT NOT NULL,
    mime TEXT NOT NULL,
    size INTEGER NOT NULL,
    sha256 TEXT NOT NULL,
    storage_name TEXT NOT NULL,
    extracted INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_attachments_memory ON attachments(memory_id);

CREATE TABLE IF NOT EXISTS mcp_clients (
    id TEXT PRIMARY KEY,
    name_enc TEXT NOT NULL,
    token_hash TEXT NOT NULL UNIQUE,
    token_prefix TEXT NOT NULL,
    scopes TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    last_used_at INTEGER,
    revoked_at INTEGER,
    expires_at INTEGER
);

CREATE TABLE IF NOT EXISTS audit_log (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    actor TEXT NOT NULL,
    action TEXT NOT NULL,
    resource_type TEXT NOT NULL,
    resource_id TEXT NOT NULL DEFAULT '',
    detail_enc TEXT NOT NULL DEFAULT '',
    created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_audit_created ON audit_log(created_at DESC);

CREATE TABLE IF NOT EXISTS rate_limits (
    bucket TEXT PRIMARY KEY,
    window_start INTEGER NOT NULL,
    count INTEGER NOT NULL
);
"#;

pub fn migrate(conn: &mut Connection) -> Result<()> {
    conn.execute_batch(
        "PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON; PRAGMA busy_timeout=5000; \
         PRAGMA synchronous=NORMAL; PRAGMA temp_store=MEMORY; PRAGMA cache_size=-4096;",
    )?;
    conn.execute_batch(MIGRATION_V1)?;

    // v2: encrypted folder/collection path on every memory. Existing vaults are
    // upgraded in place without rewriting user rows.
    let has_folder: bool = {
        let mut stmt = conn.prepare("PRAGMA table_info(memories)")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(1))?;
        let mut found = false;
        for name in rows {
            if name? == "folder_enc" {
                found = true;
                break;
            }
        }
        found
    };
    if !has_folder {
        conn.execute(
            "ALTER TABLE memories ADD COLUMN folder_enc TEXT NOT NULL DEFAULT ''",
            [],
        )?;
    }
    // Cloud sync was removed in favor of phone-only operation; drop the legacy
    // outbox so no stale change records remain on disk.
    conn.execute_batch("DROP TABLE IF EXISTS sync_outbox;")?;

    // v3: focused scoped-graph and list indexes. Purely additive; existing
    // encrypted rows and project assignments are never rewritten.
    conn.execute_batch(
        "
        CREATE INDEX IF NOT EXISTS idx_memories_project_updated
            ON memories(project_id, deleted_at, updated_at DESC);
        CREATE INDEX IF NOT EXISTS idx_memories_active_updated
            ON memories(deleted_at, updated_at DESC);
        CREATE INDEX IF NOT EXISTS idx_memory_entities_memory
            ON memory_entities(memory_id, entity_id);
        CREATE INDEX IF NOT EXISTS idx_relationships_from_to
            ON relationships(from_id, to_id);
        CREATE INDEX IF NOT EXISTS idx_relationships_to_from
            ON relationships(to_id, from_id);
        ",
    )?;

    // v4: project-scoped relationships, per-project graph preferences, and
    // tracked maintenance metadata. Additive only; encrypted user content is
    // never rewritten by this migration.
    let has_rel_project: bool = {
        let mut stmt = conn.prepare("PRAGMA table_info(relationships)")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(1))?;
        let mut found = false;
        for name in rows {
            if name? == "project_id" {
                found = true;
                break;
            }
        }
        found
    };
    if !has_rel_project {
        conn.execute("ALTER TABLE relationships ADD COLUMN project_id TEXT", [])?;
    }
    conn.execute_batch(
        "
        CREATE INDEX IF NOT EXISTS idx_relationships_project
            ON relationships(project_id);
        CREATE TABLE IF NOT EXISTS graph_preferences (
            project_id TEXT PRIMARY KEY,
            prefs_enc TEXT NOT NULL,
            updated_at INTEGER NOT NULL
        );
        ",
    )?;
    // Backfill only relationships whose endpoints are both in the same real
    // project. Cross-project legacy rows stay untouched but are never returned
    // by a scoped graph and are blocked by new relationship writes.
    conn.execute(
        "UPDATE relationships SET project_id = (
             SELECT m.project_id FROM memories m WHERE m.id = relationships.from_id
         )
         WHERE project_id IS NULL
           AND (SELECT m.project_id FROM memories m WHERE m.id = relationships.from_id) IS NOT NULL
           AND (SELECT m.project_id FROM memories m WHERE m.id = relationships.from_id)
             = (SELECT m.project_id FROM memories m WHERE m.id = relationships.to_id)",
        [],
    )?;

    let current: Option<String> = conn
        .query_row(
            "SELECT value FROM meta WHERE key='schema_version'",
            [],
            |r| r.get(0),
        )
        .ok();
    if current.is_none() {
        conn.execute(
            "INSERT INTO meta(key, value) VALUES('schema_version', ?1)",
            [SCHEMA_VERSION.to_string()],
        )?;
        conn.execute(
            "INSERT OR IGNORE INTO meta(key, value) VALUES('created_at', ?1)",
            [crate::now_ms().to_string()],
        )?;
    } else if current
        .as_deref()
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(0)
        < SCHEMA_VERSION
    {
        conn.execute(
            "UPDATE meta SET value=?1 WHERE key='schema_version'",
            [SCHEMA_VERSION.to_string()],
        )?;
    }
    Ok(())
}
