//! A pool's connections are replaced one at a time, not all in the same second
//! (`madrasa_db::retire_one_at_a_time`). In a file of its own: `pool.rs` holds a test that
//! depends on timing to the microsecond and must run alone.

use madrasa_db::testing::TestDb;
use sqlx::postgres::PgPoolOptions;
use std::time::Duration;

/// Connections that are all the same age are not all replaced in the same moment (which a
/// server's are: it opens them in its first seconds). One goes, the others wait their turn.
#[tokio::test]
async fn connections_of_one_age_are_replaced_one_at_a_time() {
    let Some(db) = TestDb::new().await else {
        return;
    };
    let lifetime = Duration::from_millis(300);
    let gap = Duration::from_millis(1500);
    let pool =
        madrasa_db::retire_one_at_a_time(PgPoolOptions::new().max_connections(4), lifetime, gap)
            .connect(&db.url)
            .await
            .unwrap();
    async fn pids(pool: &sqlx::PgPool) -> std::collections::BTreeSet<i32> {
        // All four at once, so each of the pool's connections answers.
        let mut held = Vec::new();
        for _ in 0..4 {
            held.push(pool.acquire().await.unwrap());
        }
        let mut pids = std::collections::BTreeSet::new();
        for c in &mut held {
            let pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
                .fetch_one(&mut **c)
                .await
                .unwrap();
            pids.insert(pid);
        }
        pids
    }
    let born = pids(&pool).await;
    assert_eq!(born.len(), 4);
    // Young: nothing is replaced.
    assert_eq!(pids(&pool).await, born);
    // All four of age at once: exactly one is replaced as they come back.
    tokio::time::sleep(lifetime + Duration::from_millis(100)).await;
    let _ = pids(&pool).await;
    let after = pids(&pool).await;
    assert_eq!(
        after.intersection(&born).count(),
        3,
        "one of four connections of the same age should have been replaced: {born:?} -> {after:?}"
    );
    // Still inside the gap: no second one goes, however often they are used.
    let _ = pids(&pool).await;
    assert_eq!(pids(&pool).await, after);
    // After the gap the next one goes, and again only one. (With a lifetime this short the
    // newcomer is of age too by now, so it is one of the four, not one of the first four.)
    tokio::time::sleep(gap).await;
    let _ = pids(&pool).await;
    let later = pids(&pool).await;
    assert_eq!(
        later.intersection(&after).count(),
        3,
        "after the gap one more connection should have been replaced: {after:?} -> {later:?}"
    );
    pool.close().await;
    db.cleanup().await;
}
