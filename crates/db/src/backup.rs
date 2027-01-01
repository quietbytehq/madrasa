//! Logical dump and restore of the whole database, plus the backup run history.
//!
//! The dump is a plain container of `COPY ... TO STDOUT` text per table (parents before
//! children, so a restore can load it in order). It carries no secrets beyond what the
//! database holds; encryption happens in `madrasa_core::backup::archive`. A restore empties
//! every table and loads the dump inside one transaction, with user triggers disabled so the
//! append-only audit log and the immutable receipts can be reloaded.

use crate::audit::{self, Action};
use crate::models::BackupRun;
use crate::{Actor, DbError, DbResult};
use futures_util::TryStreamExt;
use madrasa_core::hlc::Hlc;
use madrasa_core::ids::new_id;
use sqlx::{Connection, PgConnection};
use std::collections::{BTreeMap, HashMap, HashSet};
use uuid::Uuid;

const MAGIC: &[u8] = b"MDUMP1\n";
const SKIP: &[&str] = &["_sqlx_migrations"];

/// Tables whose row counts are shown in a restore preview.
pub const COUNTED_TABLES: &[&str] = &[
    "schools",
    "users",
    "staff",
    "students",
    "guardians",
    "fee_vouchers",
    "fee_receipts",
    "attendance_sheets",
    "mark_sheets",
    "audit_log",
];

pub async fn migration_versions(conn: &mut PgConnection) -> DbResult<Vec<i64>> {
    Ok(
        sqlx::query_scalar("SELECT version FROM _sqlx_migrations ORDER BY version")
            .fetch_all(conn)
            .await?,
    )
}

/// Every base table in dependency order: a table comes after the tables it references.
pub async fn table_order(conn: &mut PgConnection) -> DbResult<Vec<String>> {
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT table_name FROM information_schema.tables
         WHERE table_schema = 'public' AND table_type = 'BASE TABLE' ORDER BY table_name",
    )
    .fetch_all(&mut *conn)
    .await?;
    let tables: Vec<String> = tables
        .into_iter()
        .filter(|t| !SKIP.contains(&t.as_str()))
        .collect();
    // Asked of the catalogue itself. The same question put to `information_schema` (three
    // of its views joined) took a third of a second on a development PC and over a second
    // on a school's, four times for every backup and its check; this takes a millisecond.
    let edges: Vec<(String, String)> = sqlx::query_as(
        "SELECT child.relname::text AS child, parent.relname::text AS parent
         FROM pg_constraint fk
         JOIN pg_class child ON child.oid = fk.conrelid
         JOIN pg_class parent ON parent.oid = fk.confrelid
         JOIN pg_namespace ns ON ns.oid = child.relnamespace
         WHERE fk.contype = 'f' AND ns.nspname = 'public'",
    )
    .fetch_all(&mut *conn)
    .await?;
    let mut deps: HashMap<&str, HashSet<&str>> = tables
        .iter()
        .map(|t| (t.as_str(), HashSet::new()))
        .collect();
    for (child, parent) in &edges {
        if child != parent {
            if let Some(d) = deps.get_mut(child.as_str()) {
                d.insert(parent.as_str());
            }
        }
    }
    let mut ordered: Vec<String> = Vec::with_capacity(tables.len());
    let mut done: HashSet<&str> = HashSet::new();
    while ordered.len() < tables.len() {
        let next = tables
            .iter()
            .find(|t| {
                !done.contains(t.as_str()) && deps[t.as_str()].iter().all(|p| done.contains(p))
            })
            .ok_or_else(|| DbError::Conflict("circular table dependencies".into()))?;
        done.insert(next.as_str());
        ordered.push(next.clone());
    }
    Ok(ordered)
}

pub async fn columns(conn: &mut PgConnection, table: &str) -> DbResult<Vec<String>> {
    Ok(sqlx::query_scalar(
        "SELECT column_name FROM information_schema.columns
         WHERE table_schema = 'public' AND table_name = $1 ORDER BY ordinal_position",
    )
    .bind(table)
    .fetch_all(conn)
    .await?)
}

/// One name as a quoted SQL identifier (a `"` inside it is doubled).
fn ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

fn quoted(cols: &[String]) -> String {
    cols.iter().map(|c| ident(c)).collect::<Vec<_>>().join(", ")
}

/// Row counts of the tables shown in a preview.
pub async fn record_counts(conn: &mut PgConnection) -> DbResult<BTreeMap<String, i64>> {
    let mut out = BTreeMap::new();
    for t in COUNTED_TABLES {
        let n: i64 =
            sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM \"{t}\"")))
                .fetch_one(&mut *conn)
                .await?;
        out.insert((*t).to_string(), n);
    }
    Ok(out)
}

/// Rows of every table, by name.
pub type TableCounts = BTreeMap<String, i64>;

/// How much of a table goes into one record of the dump. A big table is written as several
/// records one after the other, so no more than this much of the database is ever held in
/// memory at a time, whatever the size of the school.
const SEGMENT: usize = 4 * 1024 * 1024;

/// Written after the last record, with the number of records before it: a dump that stops
/// early, even exactly between two tables, is known to be incomplete.
const END: [u8; 4] = [0xFF; 4];

fn io_failed(e: std::io::Error) -> DbError {
    DbError::Conflict(format!("the backup could not be written: {e}"))
}

fn write_record<W: std::io::Write>(
    out: &mut W,
    table: &str,
    cols: &str,
    data: &[u8],
) -> std::io::Result<()> {
    out.write_all(&(table.len() as u32).to_be_bytes())?;
    out.write_all(table.as_bytes())?;
    out.write_all(&(cols.len() as u32).to_be_bytes())?;
    out.write_all(cols.as_bytes())?;
    out.write_all(&(data.len() as u64).to_be_bytes())?;
    out.write_all(data)
}

/// Rows of every table (the tables a dump holds), counted now.
pub async fn table_counts(conn: &mut PgConnection) -> DbResult<TableCounts> {
    let tables = table_order(&mut *conn).await?;
    count_tables(conn, &tables).await
}

async fn count_tables(conn: &mut PgConnection, tables: &[String]) -> DbResult<TableCounts> {
    let mut out = BTreeMap::new();
    for t in tables {
        let n: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT count(*) FROM {}",
            ident(t)
        )))
        .fetch_one(&mut *conn)
        .await?;
        out.insert(t.clone(), n);
    }
    Ok(out)
}

/// Dump every table in one repeatable-read transaction, writing as it goes (into a
/// compressor, for a backup), and say how many rows of each table that snapshot held.
pub async fn dump_into<W: std::io::Write + Send>(
    conn: &mut PgConnection,
    out: &mut W,
) -> DbResult<TableCounts> {
    dump_segmented(conn, out, SEGMENT).await
}

/// [`dump_into`] with the record size given (tests make a small table span many records).
#[doc(hidden)]
pub async fn dump_segmented<W: std::io::Write + Send>(
    conn: &mut PgConnection,
    out: &mut W,
    segment_size: usize,
) -> DbResult<TableCounts> {
    let mut tx = conn.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await?;
    let tables = table_order(&mut tx).await?;
    out.write_all(MAGIC).map_err(io_failed)?;
    let mut segment: Vec<u8> = Vec::with_capacity(segment_size.min(SEGMENT) + 64 * 1024);
    let mut records = 0u64;
    for table in &tables {
        let cols = columns(&mut tx, table).await?;
        let sql = format!("COPY {} ({}) TO STDOUT", ident(table), quoted(&cols));
        let cols_joined = cols.join(",");
        let mut written = false;
        {
            let mut stream = tx.copy_out_raw(&sql).await?;
            while let Some(chunk) = stream.try_next().await? {
                segment.extend_from_slice(&chunk);
                if segment.len() >= segment_size {
                    write_record(out, table, &cols_joined, &segment).map_err(io_failed)?;
                    segment.clear();
                    written = true;
                    records += 1;
                }
            }
        }
        // An empty table is written too: a restore checks its columns.
        if !segment.is_empty() || !written {
            write_record(out, table, &cols_joined, &segment).map_err(io_failed)?;
            segment.clear();
            records += 1;
        }
    }
    out.write_all(&END).map_err(io_failed)?;
    out.write_all(&records.to_be_bytes()).map_err(io_failed)?;
    let counts = count_tables(&mut tx, &tables).await?;
    tx.commit().await?;
    Ok(counts)
}

/// [`dump_into`] a buffer: the whole dump in memory. For tests and small databases.
pub async fn dump(conn: &mut PgConnection) -> DbResult<Vec<u8>> {
    let mut out = Vec::new();
    dump_into(conn, &mut out).await?;
    Ok(out)
}

/// Tables and rows loaded by a restore.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoreReport {
    pub tables: usize,
    pub rows: u64,
}

/// Refuse a dump made with a different schema version.
pub fn check_schema(current: &[i64], backup: &[i64]) -> DbResult<()> {
    if current != backup {
        return Err(DbError::Conflict(
            "This backup was made with a different version of Madrasa; update the app to the version that made it before restoring".into(),
        ));
    }
    Ok(())
}

/// Replace every table's contents with the dump, in one transaction.
pub async fn restore(conn: &mut PgConnection, container: &[u8]) -> DbResult<RestoreReport> {
    let mut tx = conn.begin().await?;
    let report = restore_in(&mut tx, container).await?;
    tx.commit().await?;
    Ok(report)
}

/// [`restore`] inside a transaction the caller holds, so that what must happen with the
/// restore (keeping a school's link to its Nexus hub) commits or fails together with it.
pub async fn restore_in(tx: &mut PgConnection, container: &[u8]) -> DbResult<RestoreReport> {
    restore_stream(tx, container).await
}

/// One record's heading in a dump.
struct RecordHead {
    table: String,
    cols: Vec<String>,
    len: u64,
}

fn not_a_dump() -> DbError {
    DbError::Conflict("the backup contents are not a Madrasa dump".into())
}

/// The next record's heading, or `None` at the end marker when it names `seen` records.
/// A dump that simply stops, wherever it stops, is not a dump.
fn read_head<R: std::io::Read>(reader: &mut R, seen: u64) -> DbResult<Option<RecordHead>> {
    let mut len4 = [0u8; 4];
    reader.read_exact(&mut len4).map_err(|_| not_a_dump())?;
    if len4 == END {
        let mut count = [0u8; 8];
        reader.read_exact(&mut count).map_err(|_| not_a_dump())?;
        return if u64::from_be_bytes(count) == seen {
            Ok(None)
        } else {
            Err(not_a_dump())
        };
    }
    fn text<R: std::io::Read>(reader: &mut R, len: usize) -> DbResult<String> {
        // Names and column lists are short; a wild length means a damaged file.
        if len > 1024 * 1024 {
            return Err(not_a_dump());
        }
        let mut buf = vec![0u8; len];
        reader.read_exact(&mut buf).map_err(|_| not_a_dump())?;
        String::from_utf8(buf).map_err(|_| not_a_dump())
    }
    let table = text(reader, u32::from_be_bytes(len4) as usize)?;
    let mut cols_len = [0u8; 4];
    reader.read_exact(&mut cols_len).map_err(|_| not_a_dump())?;
    let cols = text(reader, u32::from_be_bytes(cols_len) as usize)?;
    let mut len8 = [0u8; 8];
    reader.read_exact(&mut len8).map_err(|_| not_a_dump())?;
    Ok(Some(RecordHead {
        table,
        cols: cols
            .split(',')
            .filter(|c| !c.is_empty())
            .map(str::to_owned)
            .collect(),
        len: u64::from_be_bytes(len8),
    }))
}

/// What a long restore does between two pieces of its work. A restore a person asked for
/// does nothing (`()`): it should be over as soon as it can. The test restore that checks a
/// backup steps aside here, so that it never takes the database from the people at work.
pub trait Between: Send {
    /// A megabyte of records has just been handed to the database.
    fn piece_done(&mut self) -> futures_util::future::BoxFuture<'_, ()>;
}

impl Between for () {
    fn piece_done(&mut self) -> futures_util::future::BoxFuture<'_, ()> {
        Box::pin(std::future::ready(()))
    }
}

/// Replace every table's contents with a dump that is read as it is loaded (from memory, or
/// straight out of a decompressor), inside the caller's transaction: a dump that turns out
/// to be damaged or from another version fails the transaction and changes nothing.
pub async fn restore_stream<R: std::io::Read + Send>(
    tx: &mut PgConnection,
    reader: R,
) -> DbResult<RestoreReport> {
    restore_paced(tx, reader, &mut ()).await
}

/// [`restore_stream`], with something done between its pieces (see [`Between`]).
pub async fn restore_paced<R: std::io::Read + Send, B: Between>(
    tx: &mut PgConnection,
    mut reader: R,
    between: &mut B,
) -> DbResult<RestoreReport> {
    let mut magic = [0u8; 7];
    debug_assert_eq!(magic.len(), MAGIC.len());
    if reader.read_exact(&mut magic).is_err() || magic != MAGIC {
        return Err(not_a_dump());
    }
    let existing = table_order(&mut *tx).await?;
    for name in &existing {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "ALTER TABLE {} DISABLE TRIGGER USER",
            ident(name)
        )))
        .execute(&mut *tx)
        .await?;
    }
    // Names come from the database's own catalogue; quoted properly all the same.
    let all = quoted(&existing);
    sqlx::query(sqlx::AssertSqlSafe(format!("TRUNCATE {all} CASCADE")))
        .execute(&mut *tx)
        .await?;
    let mut rows = 0u64;
    let mut tables = 0usize;
    let mut buf = vec![0u8; 1024 * 1024];
    // The dump lists parents before children, so loading in its order satisfies the foreign
    // keys. The records of one table follow each other and go into one COPY.
    let mut records = 0u64;
    let mut next = read_head(&mut reader, records)?;
    while let Some(head) = next.take() {
        records += 1;
        if !existing.contains(&head.table) {
            return Err(DbError::Conflict(format!(
                "the backup contains a table this version does not know: {}",
                head.table
            )));
        }
        if columns(&mut *tx, &head.table).await? != head.cols {
            return Err(DbError::Conflict(format!(
                "the columns of {} differ from this version",
                head.table
            )));
        }
        tables += 1;
        let sql = format!(
            "COPY {} ({}) FROM STDIN",
            ident(&head.table),
            quoted(&head.cols)
        );
        let mut sink = tx.copy_in_raw(&sql).await?;
        let mut left = head.len;
        loop {
            while left > 0 {
                let take = left.min(buf.len() as u64) as usize;
                if reader.read_exact(&mut buf[..take]).is_err() {
                    sink.abort("the backup ends in the middle of a table")
                        .await?;
                    return Err(not_a_dump());
                }
                sink.send(&buf[..take]).await?;
                left -= take as u64;
                between.piece_done().await;
            }
            match read_head(&mut reader, records) {
                Ok(Some(more)) if more.table == head.table && more.cols == head.cols => {
                    records += 1;
                    left = more.len;
                }
                Ok(other) => {
                    next = other;
                    break;
                }
                Err(e) => {
                    sink.abort("the backup is damaged").await?;
                    return Err(e);
                }
            }
        }
        rows += sink.finish().await?;
    }
    for name in &existing {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "ALTER TABLE {} ENABLE TRIGGER USER",
            ident(name)
        )))
        .execute(&mut *tx)
        .await?;
    }
    // Nexus sync: the restored queue of unsent changes keeps its sequence numbers, so the
    // counter must continue after them (an acknowledgement names changes by that number).
    sqlx::query(
        "SELECT setval('sync_change_seq',
            GREATEST((SELECT COALESCE(max(seq), 0) FROM sync_changes) + 1, nextval('sync_change_seq')))",
    )
    .execute(&mut *tx)
    .await?;
    Ok(RestoreReport { tables, rows })
}

// ---- the check of a backup: a test restore that writes nothing ---------------------------

/// How much of a table that no table refers to a test restore holds at a time; after that
/// much it is counted and let go.
const HELD_AT_A_TIME: usize = SEGMENT;

struct ForeignKey {
    child: String,
    parent: String,
    columns: Vec<String>,
    referenced: Vec<String>,
    match_full: bool,
}

/// A foreign key as the catalogue gives it: child, parent, columns, referenced columns,
/// whether it is `MATCH FULL`.
type KeyRow = (String, String, Vec<String>, Vec<String>, bool);

/// Every foreign key between the school's tables, with its columns in order.
async fn foreign_keys(conn: &mut PgConnection) -> DbResult<Vec<ForeignKey>> {
    let rows: Vec<KeyRow> = sqlx::query_as(
        "SELECT child.relname::text, parent.relname::text,
                ARRAY(SELECT a.attname::text
                      FROM unnest(fk.conkey) WITH ORDINALITY k(n, i)
                      JOIN pg_attribute a ON a.attrelid = fk.conrelid AND a.attnum = k.n
                      ORDER BY k.i),
                ARRAY(SELECT a.attname::text
                      FROM unnest(fk.confkey) WITH ORDINALITY k(n, i)
                      JOIN pg_attribute a ON a.attrelid = fk.confrelid AND a.attnum = k.n
                      ORDER BY k.i),
                fk.confmatchtype = 'f'
         FROM pg_constraint fk
         JOIN pg_class child ON child.oid = fk.conrelid
         JOIN pg_class parent ON parent.oid = fk.confrelid
         JOIN pg_namespace ns ON ns.oid = child.relnamespace
         JOIN pg_namespace pns ON pns.oid = parent.relnamespace
         WHERE fk.contype = 'f' AND ns.nspname = 'public' AND pns.nspname = 'public'
         ORDER BY child.relname, fk.conname",
    )
    .fetch_all(conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(
            |(child, parent, columns, referenced, match_full)| ForeignKey {
                child,
                parent,
                columns,
                referenced,
                match_full,
            },
        )
        .collect())
}

/// Try a dump out without changing anything: load it into temporary copies of the
/// school's tables and say how many rows of each table arrived.
///
/// This is the check of a backup (ADR 0016). What it proves: the dump is whole, every
/// table and column in it is one this version knows, and every row loads under the rules
/// of the school's own tables (types, `NOT NULL`, `CHECK`, primary and unique keys,
/// foreign keys).
///
/// **It costs the disk next to nothing**, which is the point of it. A temporary table
/// belongs to this connection alone: PostgreSQL keeps it out of the write-ahead log, out
/// of the memory the school's own tables share and out of every checkpoint, and never
/// waits for the disk on its behalf. (A test restore into a database of its own, as
/// before, wrote the whole school to the disk a second time, log and all, and every
/// sign-in and every save waited in the same queue.) A table that no other table refers
/// to is counted and emptied again every few megabytes, so however long the audit log
/// is, it is never held whole.
///
/// **It cannot touch the school's records.** Every statement that writes names its table
/// as `pg_temp.<table>`, which PostgreSQL resolves to this connection's temporary tables
/// and to nothing else; where such a table does not exist the statement fails.
///
/// The locks: making the copies takes a reading lock on each of the school's tables for
/// as long as that takes (well under a second, one transaction). The loading, which may
/// be long and rests in between (`between`), holds no lock on any of them.
///
/// Call it on a connection of its own. The temporary tables are removed at the end,
/// whatever happened, and are gone in any case when the connection closes.
///
/// Not proven, by design: that a primary key of a table nothing refers to is unique
/// across the whole table (it is checked within each few megabytes), and the steps of a
/// real restore that are not about the backup (emptying the tables, the triggers).
pub async fn test_restore<R: std::io::Read + Send, B: Between>(
    conn: &mut PgConnection,
    mut reader: R,
    between: &mut B,
) -> DbResult<TableCounts> {
    let found = load_into_copies(&mut *conn, &mut reader, between).await;
    // Whatever was left open is closed first, then the copies go.
    let _ = sqlx::raw_sql("ROLLBACK; DISCARD TEMP")
        .execute(&mut *conn)
        .await;
    found
}

async fn load_into_copies<R: std::io::Read + Send, B: Between>(
    conn: &mut PgConnection,
    reader: &mut R,
    between: &mut B,
) -> DbResult<TableCounts> {
    let mut magic = [0u8; 7];
    if reader.read_exact(&mut magic).is_err() || magic != MAGIC {
        return Err(not_a_dump());
    }
    let tables = table_order(&mut *conn).await?;
    let keys = foreign_keys(&mut *conn).await?;
    let referenced: HashSet<&str> = keys.iter().map(|k| k.parent.as_str()).collect();

    // The copies: every column, default, check, key and index of the school's table.
    // Foreign keys are not copied by LIKE; they are made again between the copies.
    let mut making = conn.begin().await?;
    for table in &tables {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "CREATE TEMPORARY TABLE pg_temp.{t} (LIKE public.{t} INCLUDING ALL)",
            t = ident(table)
        )))
        .execute(&mut *making)
        .await?;
    }
    for key in &keys {
        if !tables.contains(&key.child) || !tables.contains(&key.parent) {
            continue;
        }
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "ALTER TABLE pg_temp.{} ADD FOREIGN KEY ({}) REFERENCES pg_temp.{} ({}){}",
            ident(&key.child),
            quoted(&key.columns),
            ident(&key.parent),
            quoted(&key.referenced),
            if key.match_full { " MATCH FULL" } else { "" }
        )))
        .execute(&mut *making)
        .await?;
    }
    // Committed, so that the reading locks on the school's tables are given back before
    // the long part begins.
    making.commit().await?;
    between.piece_done().await;

    let mut found: TableCounts = tables.iter().map(|t| (t.clone(), 0)).collect();
    let mut loading = conn.begin().await?;
    let tx: &mut PgConnection = &mut loading;
    let mut buf = vec![0u8; 1024 * 1024];
    let mut records = 0u64;
    let mut next = read_head(reader, records)?;
    while let Some(head) = next.take() {
        records += 1;
        if !tables.contains(&head.table) {
            return Err(DbError::Conflict(format!(
                "the backup contains a table this version does not know: {}",
                head.table
            )));
        }
        if columns(&mut *tx, &head.table).await? != head.cols {
            return Err(DbError::Conflict(format!(
                "the columns of {} differ from this version",
                head.table
            )));
        }
        // Rows that other rows refer to stay until the end. The rest are counted and let
        // go, a few megabytes at a time.
        let kept = referenced.contains(head.table.as_str());
        let copy = format!(
            "COPY pg_temp.{} ({}) FROM STDIN",
            ident(&head.table),
            quoted(&head.cols)
        );
        let let_go = format!("TRUNCATE pg_temp.{}", ident(&head.table));
        let mut rows = 0u64;
        let mut held = 0usize;
        let mut sink = tx.copy_in_raw(&copy).await?;
        let mut left = head.len;
        loop {
            while left > 0 {
                let take = left.min(buf.len() as u64) as usize;
                if reader.read_exact(&mut buf[..take]).is_err() {
                    sink.abort("the backup ends in the middle of a table")
                        .await?;
                    return Err(not_a_dump());
                }
                left -= take as u64;
                let mut piece = &buf[..take];
                if !kept && held >= HELD_AT_A_TIME {
                    // COPY's text format writes a line break inside a value as `\n`: a
                    // real line break is always the end of a row, wherever it is found.
                    if let Some(end) = piece.iter().rposition(|b| *b == b'\n') {
                        sink.send(&piece[..=end]).await?;
                        rows += sink.finish().await?;
                        sqlx::query(sqlx::AssertSqlSafe(let_go.clone()))
                            .execute(&mut *tx)
                            .await?;
                        sink = tx.copy_in_raw(&copy).await?;
                        piece = &piece[end + 1..];
                        held = 0;
                    }
                }
                sink.send(piece).await?;
                held += piece.len();
                between.piece_done().await;
            }
            match read_head(reader, records) {
                Ok(Some(more)) if more.table == head.table && more.cols == head.cols => {
                    records += 1;
                    left = more.len;
                }
                Ok(other) => {
                    next = other;
                    break;
                }
                Err(e) => {
                    sink.abort("the backup is damaged").await?;
                    return Err(e);
                }
            }
        }
        rows += sink.finish().await?;
        if !kept {
            sqlx::query(sqlx::AssertSqlSafe(let_go))
                .execute(&mut *tx)
                .await?;
        }
        *found.entry(head.table.clone()).or_default() += rows as i64;
    }
    loading.rollback().await?;
    Ok(found)
}

// ---- run history --------------------------------------------------------------------------

pub async fn start_run(
    conn: &mut PgConnection,
    hlc: &Hlc,
    actor: Actor,
    school_id: Uuid,
    trigger: &str,
) -> DbResult<BackupRun> {
    let run = sqlx::query_as::<_, BackupRun>(
        "INSERT INTO backup_runs (id, school_id, trigger, status, updated_by, hlc)
         VALUES ($1, $2, $3, 'running', $4, $5)
         RETURNING id, school_id, trigger, status, started_at, finished_at, file_path, file_size, error, verify_status, verify_message, verified_at",
    )
    .bind(new_id())
    .bind(school_id)
    .bind(trigger)
    .bind(actor.user_id)
    .bind(hlc.now().to_string())
    .fetch_one(&mut *conn)
    .await?;
    // Audited at the start as well, so the entry is inside the dump the run produces and
    // survives a later restore of that backup.
    audit::record(
        conn,
        hlc,
        actor,
        Action::Backup,
        "backup",
        Some(run.id),
        None,
        Some(serde_json::json!({ "trigger": run.trigger, "status": "running" })),
    )
    .await?;
    Ok(run)
}

pub async fn finish_run(
    conn: &mut PgConnection,
    hlc: &Hlc,
    actor: Actor,
    id: Uuid,
    result: Result<(String, i64), String>,
) -> DbResult<BackupRun> {
    let (status, path, size, error) = match result {
        Ok((p, s)) => ("ok", Some(p), Some(s), None),
        Err(e) => ("failed", None, None, Some(e)),
    };
    let run = sqlx::query_as::<_, BackupRun>(
        "UPDATE backup_runs SET status = $2, finished_at = now(), file_path = $3, file_size = $4, error = $5,
            updated_at = now(), updated_by = $6, hlc = $7
         WHERE id = $1
         RETURNING id, school_id, trigger, status, started_at, finished_at, file_path, file_size, error, verify_status, verify_message, verified_at",
    )
    .bind(id)
    .bind(status)
    .bind(path)
    .bind(size)
    .bind(error)
    .bind(actor.user_id)
    .bind(hlc.now().to_string())
    .fetch_one(&mut *conn)
    .await?;
    audit::record(
        conn,
        hlc,
        actor,
        Action::Backup,
        "backup",
        Some(run.id),
        None,
        Some(serde_json::json!({
            "trigger": run.trigger, "status": run.status, "file_path": run.file_path,
            "file_size": run.file_size, "error": run.error,
        })),
    )
    .await?;
    Ok(run)
}

pub async fn last_ok_run(conn: &mut PgConnection, school_id: Uuid) -> DbResult<Option<BackupRun>> {
    Ok(sqlx::query_as::<_, BackupRun>(
        "SELECT id, school_id, trigger, status, started_at, finished_at, file_path, file_size, error, verify_status, verify_message, verified_at
         FROM backup_runs WHERE school_id = $1 AND status = 'ok' AND deleted_at IS NULL
         ORDER BY finished_at DESC LIMIT 1",
    )
    .bind(school_id)
    .fetch_optional(conn)
    .await?)
}

pub async fn recent_runs(
    conn: &mut PgConnection,
    school_id: Uuid,
    limit: i64,
) -> DbResult<Vec<BackupRun>> {
    Ok(sqlx::query_as::<_, BackupRun>(
        "SELECT id, school_id, trigger, status, started_at, finished_at, file_path, file_size, error, verify_status, verify_message, verified_at
         FROM backup_runs WHERE school_id = $1 AND deleted_at IS NULL
         ORDER BY started_at DESC LIMIT $2",
    )
    .bind(school_id)
    .bind(limit)
    .fetch_all(conn)
    .await?)
}

/// Record what the check of a finished backup found: `verified`, `failed` or `skipped`,
/// with a sentence a person can read.
pub async fn set_verification(
    conn: &mut PgConnection,
    hlc: &Hlc,
    actor: Actor,
    id: Uuid,
    status: &str,
    message: &str,
) -> DbResult<BackupRun> {
    let run = sqlx::query_as::<_, BackupRun>(
        "UPDATE backup_runs SET verify_status = $2, verify_message = $3, verified_at = now(),
            updated_at = now(), updated_by = $4, hlc = $5
         WHERE id = $1
         RETURNING id, school_id, trigger, status, started_at, finished_at, file_path, file_size, error, verify_status, verify_message, verified_at",
    )
    .bind(id)
    .bind(status)
    .bind(message)
    .bind(actor.user_id)
    .bind(hlc.now().to_string())
    .fetch_one(&mut *conn)
    .await?;
    audit::record(
        conn,
        hlc,
        actor,
        Action::Backup,
        "backup",
        Some(run.id),
        None,
        Some(serde_json::json!({ "check": status, "message": message })),
    )
    .await?;
    Ok(run)
}

/// Mark runs left 'running' by a crash as failed.
pub async fn fail_stale_runs(conn: &mut PgConnection, hlc: &Hlc) -> DbResult<u64> {
    Ok(sqlx::query(
        "UPDATE backup_runs SET status = 'failed', finished_at = now(), error = 'interrupted', updated_at = now(), hlc = $1
         WHERE status = 'running' AND started_at < now() - interval '2 hours'",
    )
    .bind(hlc.now().to_string())
    .execute(conn)
    .await?
    .rows_affected())
}
