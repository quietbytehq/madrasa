//! Migration 0034 (in-app updates, ADR 0015): schools that exist already get
//! `updates.manage` for their principal and administrators and for nobody else, and the
//! database accepts the backup made before an update and the update's audit entries.
//! Needs PostgreSQL via `MADRASA_TEST_DATABASE_URL`; skipped otherwise.

use madrasa_core::edition::Edition;
use madrasa_core::hlc::Hlc;
use madrasa_db::testing::TestDb;
use madrasa_db::{roles, schools, Actor, MIGRATOR};
use sqlx::migrate::Migrator;

const THIS: i64 = 34;

fn hlc() -> Hlc {
    Hlc::new(0xabc)
}

/// The program as it was before this migration.
fn before() -> Migrator {
    Migrator::with_migrations(
        MIGRATOR
            .iter()
            .filter(|m| m.version < THIS)
            .cloned()
            .collect(),
    )
}

async fn holders(pool: &sqlx::PgPool) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT r.code FROM permissions p JOIN roles r ON r.id = p.role_id
          WHERE p.code = 'updates.manage' AND p.deleted_at IS NULL ORDER BY r.code",
    )
    .fetch_all(pool)
    .await
    .unwrap()
}

/// Record a backup run with this trigger. `Err` holds the database's error code
/// (23514: a CHECK constraint refused the row).
async fn backup_run(
    pool: &sqlx::PgPool,
    school_id: uuid::Uuid,
    trigger: &str,
) -> Result<(), String> {
    sqlx::query(
        "INSERT INTO backup_runs (id, school_id, trigger, status, hlc)
         VALUES (gen_random_uuid(), $1, $2, 'running', '0000000000000-00000-000000000000')",
    )
    .bind(school_id)
    .bind(trigger)
    .execute(pool)
    .await
    .map(|_| ())
    .map_err(|e| match e.as_database_error().and_then(|d| d.code()) {
        Some(code) => code.to_string(),
        None => e.to_string(),
    })
}

#[tokio::test]
async fn an_existing_school_gets_the_permission_for_its_principal_and_administrators_only() {
    let Some(db) = TestDb::empty().await else {
        return;
    };
    before().run(&db.pool).await.unwrap();
    let mut c = db.pool.acquire().await.unwrap();
    let school = schools::create(
        &mut c,
        &hlc(),
        Actor::SYSTEM,
        schools::NewSchool {
            name: "Test School".into(),
            code: "tst01".into(),
            city: "Karachi".into(),
            is_demo: false,
            academic_year_start_month: 4,
            currency: "PKR".into(),
            country: "PK".into(),
            time_zone: "Asia/Karachi".into(),
        },
    )
    .await
    .unwrap();
    let actor = Actor::system_for(school.id);
    roles::create_defaults(&mut c, &hlc(), actor, school.id, Edition::Standard)
        .await
        .unwrap();
    // A role the school made itself, named like a built-in one would never be.
    roles::create(&mut c, &hlc(), actor, school.id, "office", "Office", false)
        .await
        .unwrap();
    // The program of before knew nothing of this permission.
    sqlx::query("DELETE FROM permissions WHERE code = 'updates.manage'")
        .execute(&mut *c)
        .await
        .unwrap();
    // Before: the new trigger and the new audit action are refused by the database.
    let refused = backup_run(&db.pool, school.id, "pre_update").await;
    assert_eq!(
        refused,
        Err("23514".to_string()),
        "the test must start from before the migration"
    );
    drop(c);
    assert!(holders(&db.pool).await.is_empty());

    MIGRATOR.run(&db.pool).await.unwrap();

    assert_eq!(holders(&db.pool).await, ["admin", "principal"]);
    // Rows as every other row: a UUID, the school, an hlc.
    let (count, with_school): (i64, i64) = sqlx::query_as(
        "SELECT count(*), count(*) FILTER (WHERE school_id = $1 AND hlc <> '') FROM permissions WHERE code = 'updates.manage'",
    )
    .bind(school.id)
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert_eq!((count, with_school), (2, 2));

    // The backup made before an update, and nothing invented.
    for (trigger, expected) in [
        ("pre_update", Ok(())),
        ("manual", Ok(())),
        ("scheduled", Ok(())),
        ("whenever", Err("23514")),
    ] {
        let made = backup_run(&db.pool, school.id, trigger).await;
        assert_eq!(made, expected.map_err(str::to_string), "{trigger}");
    }
    // The update's audit entries, beside the actions there were.
    let mut c = db.pool.acquire().await.unwrap();
    for action in [
        madrasa_db::audit::Action::ProgramUpdate,
        madrasa_db::audit::Action::Backup,
        madrasa_db::audit::Action::Report,
    ] {
        madrasa_db::audit::record(
            &mut c,
            &hlc(),
            actor,
            action,
            "program",
            None,
            None,
            Some(serde_json::json!({ "result": "done" })),
        )
        .await
        .unwrap();
    }
    drop(c);
    db.cleanup().await;
}

#[tokio::test]
async fn a_new_school_has_it_from_the_start_and_the_migration_adds_nothing_twice() {
    let Some(db) = TestDb::new().await else {
        return;
    };
    let mut c = db.pool.acquire().await.unwrap();
    let school = schools::create(
        &mut c,
        &hlc(),
        Actor::SYSTEM,
        schools::NewSchool {
            name: "New School".into(),
            code: "new01".into(),
            city: "Lahore".into(),
            is_demo: false,
            academic_year_start_month: 4,
            currency: "PKR".into(),
            country: "PK".into(),
            time_zone: "Asia/Karachi".into(),
        },
    )
    .await
    .unwrap();
    roles::create_defaults(
        &mut c,
        &hlc(),
        Actor::system_for(school.id),
        school.id,
        Edition::Lite,
    )
    .await
    .unwrap();
    drop(c);
    assert_eq!(holders(&db.pool).await, ["admin", "principal"]);
    // The migration's grant, run again over a school that has it: nothing changes.
    let sql = MIGRATOR
        .iter()
        .find(|m| m.version == THIS)
        .expect("migration 0034")
        .sql
        .as_str()
        .to_string();
    let grant = &sql[sql.find("INSERT INTO permissions").unwrap()..];
    sqlx::query(sqlx::AssertSqlSafe(grant.to_string()))
        .execute(&db.pool)
        .await
        .unwrap();
    assert_eq!(holders(&db.pool).await, ["admin", "principal"]);
    db.cleanup().await;
}
