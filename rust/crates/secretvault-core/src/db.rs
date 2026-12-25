//! Schema and migrations. All user-authored text columns are encrypted by
//! `VaultCrypto` before reaching SQLite; token/tag/entity lookups use keyed
//! blind indexes. See docs/DATABASE.md.

use rusqlite::{Connection, OptionalExtension};

use crate::error::{Result, SvError};

pub const SCHEMA_VERSION: i64 = 6;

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

fn schema_version(conn: &Connection) -> Result<Option<i64>> {
    let has_meta: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='meta')",
        [],
        |r| r.get(0),
    )?;
    if !has_meta {
        return Ok(None);
    }
    let raw: Option<String> = conn
        .query_row(
            "SELECT value FROM meta WHERE key='schema_version'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    Ok(raw.and_then(|v| v.trim().parse::<i64>().ok()))
}

pub fn migrate(conn: &mut Connection) -> Result<()> {
    // Connection-local pragmas must run outside a transaction. Migration DDL
    // and repairs below are version-gated and transactional so reopening an
    // already-current vault never rewrites user data or drops live triggers.
    conn.execute_batch(
        "PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON; PRAGMA busy_timeout=5000; \
         PRAGMA synchronous=NORMAL; PRAGMA temp_store=MEMORY; PRAGMA cache_size=-4096;",
    )?;
    let current_version = schema_version(conn)?.unwrap_or(0);
    if current_version > SCHEMA_VERSION {
        return Err(SvError::new(
            "unsupported_schema",
            format!(
                "vault schema v{current_version} is newer than this app supports (v{SCHEMA_VERSION})"
            ),
        ));
    }
    if current_version == SCHEMA_VERSION {
        return Ok(());
    }

    let tx = conn.transaction()?;
    {
        let conn: &Connection = &tx;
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

        // v5: database-enforced project graph isolation and storage cleanup. The
        // Rust API already validates writes; these triggers make the same boundary
        // invariants hold for every connection, migration or future caller.
        conn.execute_batch(
            "
        -- Repair legacy scope metadata where endpoints still agree, then drop
        -- links that cross a project boundary or point at missing memories.
        UPDATE relationships SET project_id = (
            SELECT m.project_id FROM memories m WHERE m.id = relationships.from_id
        )
        WHERE EXISTS(SELECT 1 FROM memories m WHERE m.id = relationships.from_id)
          AND EXISTS(SELECT 1 FROM memories m WHERE m.id = relationships.to_id)
          AND (SELECT m.project_id FROM memories m WHERE m.id = relationships.from_id)
              IS (SELECT m.project_id FROM memories m WHERE m.id = relationships.to_id)
          AND project_id IS NOT (
              SELECT m.project_id FROM memories m WHERE m.id = relationships.from_id
          );
        DELETE FROM relationships
        WHERE NOT EXISTS(SELECT 1 FROM memories m WHERE m.id = relationships.from_id)
           OR NOT EXISTS(SELECT 1 FROM memories m WHERE m.id = relationships.to_id)
           OR (SELECT m.project_id FROM memories m WHERE m.id = relationships.from_id)
              IS NOT (SELECT m.project_id FROM memories m WHERE m.id = relationships.to_id);

        DROP TRIGGER IF EXISTS relationships_boundary_insert;
        DROP TRIGGER IF EXISTS relationships_boundary_update;
        DROP TRIGGER IF EXISTS memories_project_move_cleanup;
        DROP TRIGGER IF EXISTS memories_delete_cleanup;
        DROP TRIGGER IF EXISTS projects_delete_preferences;
        DROP TRIGGER IF EXISTS graph_preferences_scope_insert;
        DROP TRIGGER IF EXISTS graph_preferences_scope_update;

        CREATE TRIGGER relationships_boundary_insert
        BEFORE INSERT ON relationships
        BEGIN
            SELECT CASE
                WHEN NOT EXISTS(SELECT 1 FROM memories WHERE id = NEW.from_id)
                  OR NOT EXISTS(SELECT 1 FROM memories WHERE id = NEW.to_id)
                THEN RAISE(ABORT, 'relationship endpoints must exist')
                WHEN (SELECT project_id FROM memories WHERE id = NEW.from_id)
                     IS NOT (SELECT project_id FROM memories WHERE id = NEW.to_id)
                THEN RAISE(ABORT, 'relationship endpoints must share a project')
                WHEN NEW.project_id IS NOT (
                    SELECT project_id FROM memories WHERE id = NEW.from_id
                )
                THEN RAISE(ABORT, 'relationship project must match its endpoints')
            END;
        END;

        CREATE TRIGGER relationships_boundary_update
        BEFORE UPDATE ON relationships
        BEGIN
            SELECT CASE
                WHEN NOT EXISTS(SELECT 1 FROM memories WHERE id = NEW.from_id)
                  OR NOT EXISTS(SELECT 1 FROM memories WHERE id = NEW.to_id)
                THEN RAISE(ABORT, 'relationship endpoints must exist')
                WHEN (SELECT project_id FROM memories WHERE id = NEW.from_id)
                     IS NOT (SELECT project_id FROM memories WHERE id = NEW.to_id)
                THEN RAISE(ABORT, 'relationship endpoints must share a project')
                WHEN NEW.project_id IS NOT (
                    SELECT project_id FROM memories WHERE id = NEW.from_id
                )
                THEN RAISE(ABORT, 'relationship project must match its endpoints')
            END;
        END;

        -- Moving a memory into another project would make links to its former
        -- project cross the isolation boundary, so those links are removed.
        CREATE TRIGGER memories_project_move_cleanup
        BEFORE UPDATE OF project_id ON memories
        WHEN OLD.project_id IS NOT NEW.project_id
        BEGIN
            DELETE FROM relationships WHERE from_id = OLD.id OR to_id = OLD.id;
        END;

        CREATE TRIGGER memories_delete_cleanup
        AFTER DELETE ON memories
        BEGIN
            DELETE FROM relationships WHERE from_id = OLD.id OR to_id = OLD.id;
        END;

        CREATE TRIGGER projects_delete_preferences
        AFTER DELETE ON projects
        BEGIN
            DELETE FROM graph_preferences WHERE project_id = OLD.id;
        END;

        CREATE TRIGGER graph_preferences_scope_insert
        BEFORE INSERT ON graph_preferences
        BEGIN
            SELECT CASE
                WHEN NEW.project_id != '__global__'
                 AND NOT EXISTS(SELECT 1 FROM projects WHERE id = NEW.project_id)
                THEN RAISE(ABORT, 'graph preferences require an existing project')
            END;
        END;

        CREATE TRIGGER graph_preferences_scope_update
        BEFORE UPDATE ON graph_preferences
        BEGIN
            SELECT CASE
                WHEN NEW.project_id != '__global__'
                 AND NOT EXISTS(SELECT 1 FROM projects WHERE id = NEW.project_id)
                THEN RAISE(ABORT, 'graph preferences require an existing project')
            END;
        END;
        ",
        )?;

        // v6: persisted Rust-owned graph coordinates keyed by scope and layout so
        // repeated navigation/search/filtering never re-runs layout or moves nodes.
        conn.execute_batch(
            "
        CREATE TABLE IF NOT EXISTS graph_layout (
            scope_key TEXT NOT NULL,
            layout TEXT NOT NULL,
            node_id TEXT NOT NULL,
            x REAL NOT NULL,
            y REAL NOT NULL,
            updated_at INTEGER NOT NULL,
            PRIMARY KEY (scope_key, layout, node_id)
        );
        CREATE INDEX IF NOT EXISTS idx_graph_layout_scope
            ON graph_layout(scope_key, layout);
        DROP TRIGGER IF EXISTS projects_delete_graph_layout;
        CREATE TRIGGER projects_delete_graph_layout
        AFTER DELETE ON projects
        BEGIN
            DELETE FROM graph_layout WHERE scope_key = OLD.id;
        END;
        ",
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
    }
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::params;

    fn seed_project(conn: &Connection, id: &str) {
        conn.execute(
            "INSERT INTO projects(id,name_enc,description_enc,created_at,updated_at) VALUES(?1,'n','d',1,1)",
            [id],
        )
        .unwrap();
    }

    fn seed_memory(conn: &Connection, id: &str, project: Option<&str>) {
        conn.execute(
            "INSERT INTO memories(id,title_enc,content_enc,summary_enc,source_ref_enc,project_id,created_at,updated_at,content_hash) \
             VALUES(?1,'t','c','s','r',?2,1,1,?1)",
            params![id, project],
        )
        .unwrap();
    }

    #[test]
    fn schema_v6_migration_is_additive_and_preserves_existing_data() {
        let mut conn = Connection::open_in_memory().unwrap();
        migrate(&mut conn).unwrap();
        seed_project(&conn, "v5-project");
        seed_memory(&conn, "v5-memory", Some("v5-project"));
        conn.execute(
            "INSERT INTO graph_preferences(project_id,prefs_enc,updated_at) VALUES('v5-project','prefs',1)",
            [],
        )
        .unwrap();
        // Simulate a live v5 database reopened by v6 code: remove only the
        // new table/trigger and lower the stored schema version.
        conn.execute_batch(
            "DROP TRIGGER projects_delete_graph_layout; DROP TABLE graph_layout; UPDATE meta SET value='5' WHERE key='schema_version';",
        )
        .unwrap();
        migrate(&mut conn).unwrap();
        let version: String = conn
            .query_row(
                "SELECT value FROM meta WHERE key='schema_version'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION.to_string());
        let project_name: String = conn
            .query_row(
                "SELECT name_enc FROM projects WHERE id='v5-project'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(project_name, "n");
        let memory_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM memories WHERE id='v5-memory'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(memory_count, 1);
        let prefs: String = conn
            .query_row(
                "SELECT prefs_enc FROM graph_preferences WHERE project_id='v5-project'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(prefs, "prefs");
        // New layout rows persist and are cleaned up with project deletion.
        conn.execute(
            "INSERT INTO graph_layout(scope_key,layout,node_id,x,y,updated_at) VALUES('v5-project','force','v5-memory',0.25,-0.5,1)",
            [],
        )
        .unwrap();
        conn.execute("DELETE FROM projects WHERE id='v5-project'", [])
            .unwrap();
        let layouts: i64 = conn
            .query_row("SELECT COUNT(*) FROM graph_layout", [], |r| r.get(0))
            .unwrap();
        assert_eq!(layouts, 0);
    }

    #[test]
    fn migrate_is_noop_at_current_schema_version() {
        let mut conn = Connection::open_in_memory().unwrap();
        migrate(&mut conn).unwrap();
        seed_project(&conn, "p1");
        seed_memory(&conn, "m1", Some("p1"));
        // Add an app-owned trigger and a deliberately malformed legacy link
        // (bypassing the guard) to prove reopening a current-schema vault does
        // not rewrite user rows or recreate existing triggers.
        conn.execute_batch(
            "DROP TRIGGER relationships_boundary_insert;
             INSERT INTO relationships(id,from_id,to_id,relation,project_id,created_at)
                 VALUES('legacy-cross','m1','missing','rel','p1',1);
             CREATE TRIGGER test_preserve_trigger AFTER DELETE ON memories BEGIN SELECT 1; END;",
        )
        .unwrap();
        let pragma_before: i64 = conn
            .query_row("PRAGMA schema_version", [], |r| r.get(0))
            .unwrap();
        migrate(&mut conn).unwrap();
        let pragma_after: i64 = conn
            .query_row("PRAGMA schema_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(pragma_before, pragma_after);
        let preserved: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='trigger' AND name='test_preserve_trigger'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(preserved, 1);
        let legacy: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM relationships WHERE id='legacy-cross'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(legacy, 1);
    }

    #[test]
    fn failed_migration_rolls_back_all_schema_changes() {
        let mut conn = Connection::open_in_memory().unwrap();
        migrate(&mut conn).unwrap();
        seed_project(&conn, "p1");
        // Simulate a v5 database whose graph_layout table cannot accept the
        // v6 index; the whole migration must roll back, not leave a v5/v6 mix.
        conn.execute_batch(
            "DROP TRIGGER projects_delete_graph_layout;
             DROP TABLE graph_layout;
             CREATE TABLE graph_layout (legacy TEXT);
             UPDATE meta SET value='5' WHERE key='schema_version';",
        )
        .unwrap();
        let err = migrate(&mut conn).unwrap_err();
        assert_eq!(err.code, "storage_error");
        let version: String = conn
            .query_row(
                "SELECT value FROM meta WHERE key='schema_version'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(version, "5");
        let trigger: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='trigger' AND name='projects_delete_preferences'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(trigger, 1);
        let index: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='index' AND name='idx_graph_layout_scope'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(index, 0);
    }

    #[test]
    fn future_schema_version_is_rejected_without_changes() {
        let mut conn = Connection::open_in_memory().unwrap();
        migrate(&mut conn).unwrap();
        let future = SCHEMA_VERSION + 1;
        conn.execute(
            "UPDATE meta SET value=?1 WHERE key='schema_version'",
            [future.to_string()],
        )
        .unwrap();
        let err = migrate(&mut conn).unwrap_err();
        assert_eq!(err.code, "unsupported_schema");
        let version: String = conn
            .query_row(
                "SELECT value FROM meta WHERE key='schema_version'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(version, future.to_string());
    }

    #[test]
    fn schema_v5_enforces_project_graph_boundaries_in_sqlite() {
        let mut conn = Connection::open_in_memory().unwrap();
        migrate(&mut conn).unwrap();
        let version: String = conn
            .query_row(
                "SELECT value FROM meta WHERE key='schema_version'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION.to_string());
        seed_project(&conn, "p1");
        seed_project(&conn, "p2");
        seed_memory(&conn, "m1", Some("p1"));
        seed_memory(&conn, "m2", Some("p1"));
        seed_memory(&conn, "m3", Some("p2"));
        seed_memory(&conn, "m4", None);

        conn.execute(
            "INSERT INTO relationships(id,from_id,to_id,relation,project_id,created_at) VALUES('r1','m1','m2','rel',?1,1)",
            ["p1"],
        )
        .unwrap();
        // Cross-project link is rejected by the trigger even without Rust validation.
        assert!(conn
            .execute(
                "INSERT INTO relationships(id,from_id,to_id,relation,project_id,created_at) VALUES('r2','m1','m3','rel',?1,1)",
                ["p1"],
            )
            .is_err());
        // Project scope metadata must match both endpoints.
        assert!(conn
            .execute(
                "INSERT INTO relationships(id,from_id,to_id,relation,project_id,created_at) VALUES('r3','m1','m2','other',?1,1)",
                ["p2"],
            )
            .is_err());
        assert!(conn
            .execute(
                "INSERT INTO relationships(id,from_id,to_id,relation,project_id,created_at) VALUES('r4','m1','m4','rel',?1,1)",
                ["p1"],
            )
            .is_err());
        // Moving a memory across a boundary removes links attached to it.
        conn.execute("UPDATE memories SET project_id='p2' WHERE id='m2'", [])
            .unwrap();
        assert_eq!(
            conn.query_row("SELECT COUNT(*) FROM relationships", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
        // Preferences only exist for real projects (or explicit global key).
        conn.execute(
            "INSERT INTO graph_preferences(project_id,prefs_enc,updated_at) VALUES('missing','x',1)",
            [],
        )
        .unwrap_err();
        conn.execute(
            "INSERT INTO graph_preferences(project_id,prefs_enc,updated_at) VALUES('__global__','x',1)",
            [],
        )
        .unwrap();
        // Deleting a project removes its preferences automatically.
        seed_project(&conn, "p3");
        conn.execute(
            "INSERT INTO graph_preferences(project_id,prefs_enc,updated_at) VALUES('p3','x',1)",
            [],
        )
        .unwrap();
        conn.execute("DELETE FROM projects WHERE id='p3'", [])
            .unwrap();
        assert_eq!(
            conn.query_row(
                "SELECT COUNT(*) FROM graph_preferences WHERE project_id='p3'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            0
        );
    }
}
