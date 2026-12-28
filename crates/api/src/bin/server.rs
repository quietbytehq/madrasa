//! Standalone API server (Standard edition and development).
//!
//! Environment:
//! - `MADRASA_DATABASE_URL` PostgreSQL URL (required unless built with `embedded-postgres`)
//! - `MADRASA_BIND` address to bind, default `127.0.0.1:4777`
//! - `MADRASA_DATA_DIR` data directory for the bundled database
//! - `MADRASA_LAN_BIND` also serve the API over TLS on this address, as the desktop app does
//!   in *school server* mode (the certificate is kept under the data directory, and its
//!   fingerprint is logged and written to `<data dir>/tls/fingerprint.txt`)
//! - `RUST_LOG` tracing filter, default `info`
//! - `MALLOC_ARENA_MAX`, `MALLOC_MMAP_THRESHOLD_` (Linux) when set, the server leaves that
//!   setting of the allocator alone instead of bounding it itself (ADR 0012)
//!
//! `madrasa-server proxy` runs what the desktop app runs in *client* mode instead: a
//! loopback proxy to a school server, with the offline queue (ADR 0009). The automated GUI
//! tests use it (scripts/e2e.sh). Environment:
//! - `MADRASA_SERVER_URL` the school server, for example `https://192.168.1.10:8471`
//! - `MADRASA_SERVER_FINGERPRINT` its certificate fingerprint, or `probe` to trust whatever
//!   the server presents now (tests only: nobody compared it)
//! - `MADRASA_PROXY_BIND` address to bind, default `127.0.0.1:4778`
//! - `MADRASA_DATA_DIR` where the offline queue is kept

use madrasa_api::bootstrap::{Database, DatabaseSource};
use madrasa_api::{server, AppState};
use std::net::SocketAddr;

fn main() -> anyhow::Result<()> {
    // First of all, before any other thread exists: the allocator's memory is bounded
    // (ADR 0012). Only then the runtime and its worker threads.
    let memory = madrasa_runtime::memory::bound();
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?
        .block_on(run(memory))
}

async fn run(memory: madrasa_runtime::memory::Bound) -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();
    tracing::info!("memory: {memory}");
    // One request's long work (an export, a backup) must not hold up every other request
    // and every client PC (ADR 0013). Kept until the server stops.
    let _attended = madrasa_runtime::keep_attended();

    if std::env::args().nth(1).as_deref() == Some("proxy") {
        return proxy().await;
    }
    let bind: SocketAddr = std::env::var("MADRASA_BIND")
        .unwrap_or_else(|_| "127.0.0.1:4777".into())
        .parse()?;
    // The records are opened with a way back (ADR 0015): if this program is newer than
    // they are, a copy is made before they are changed. It is let go below, when
    // everything the service needs is up and before the first request is answered. If the
    // service does not come up, the records go back as they were.
    let mut db = Database::open_held(DatabaseSource::from_env()).await?;
    // Both listeners stop taking requests before the database goes away: a request that
    // arrives while the server is stopping must find the door closed (a client PC then
    // keeps the change and sends it later), not an open door and no database behind it.
    let (stop_tx, _) = tokio::sync::broadcast::channel::<()>(1);
    let coming_up = async {
        let state = AppState::new(db.pool.clone()).await?;
        let lan = if let Ok(lan_bind) = std::env::var("MADRASA_LAN_BIND") {
            let tls_dir = madrasa_api::bootstrap::default_data_dir().join("tls");
            let identity = madrasa_api::lan::load_or_create_identity(&tls_dir)?;
            let mut stop_lan = stop_tx.subscribe();
            let (lan_addr, lan) = madrasa_api::lan::serve_tls(
                lan_bind.parse()?,
                state.clone(),
                &identity,
                async move {
                    let _ = stop_lan.recv().await;
                },
            )
            .await?;
            madrasa_api::private::write_private(
                &tls_dir.join("fingerprint.txt"),
                identity.fingerprint.as_bytes(),
            )?;
            tracing::info!(addr = %lan_addr, fingerprint = %identity.fingerprint, "also listening over TLS");
            Some(lan)
        } else {
            None
        };
        let mut stop_local = stop_tx.subscribe();
        let (addr, fut) = server::bind(bind, state.clone(), async move {
            let _ = stop_local.recv().await;
        })
        .await?;
        anyhow::Ok((state, lan, addr, fut))
    }
    .await;
    let (state, lan, addr, fut) = match coming_up {
        Ok(up) => up,
        Err(e) => {
            db.give_up(&e.to_string()).await;
            return Err(e);
        }
    };
    // Nothing has been answered yet (the listeners are bound, not yet attended), and no
    // timer has run. From here the update, if this start was one, stands.
    db.ready().await?;
    madrasa_api::updates::record_outcome(&state, db.journal_folder()).await;
    let background = state.background.clone();
    madrasa_api::backup::spawn_scheduler(state.clone());
    madrasa_api::late_fees::spawn_scheduler(state.clone());
    madrasa_api::nexus_link::spawn_scheduler(state.clone());
    let lan = lan.map(tokio::spawn);
    tracing::info!(%addr, edition = "see /system/features", "madrasa-server listening");
    tokio::spawn(async move {
        shutdown_signal().await;
        let _ = stop_tx.send(());
    });
    fut.await?;
    if let Some(lan) = lan {
        let _ = lan.await;
    }
    background.close().await;
    db.shutdown().await;
    Ok(())
}

/// `madrasa-server proxy`: the client side of a school network, without a window.
async fn proxy() -> anyhow::Result<()> {
    use madrasa_api::lan;
    let upstream = std::env::var("MADRASA_SERVER_URL")
        .map_err(|_| anyhow::anyhow!("MADRASA_SERVER_URL is not set"))?;
    let fingerprint = match std::env::var("MADRASA_SERVER_FINGERPRINT").as_deref() {
        Ok("probe") => lan::probe(&upstream).await?.fingerprint,
        Ok(f) if !f.trim().is_empty() => f.trim().to_string(),
        _ => anyhow::bail!("MADRASA_SERVER_FINGERPRINT is not set"),
    };
    let bind: SocketAddr = std::env::var("MADRASA_PROXY_BIND")
        .unwrap_or_else(|_| "127.0.0.1:4778".into())
        .parse()?;
    let folder: String = fingerprint
        .chars()
        .filter(char::is_ascii_hexdigit)
        .take(32)
        .collect::<String>()
        .to_lowercase();
    let outbox = madrasa_api::bootstrap::default_data_dir()
        .join("outbox")
        .join(folder);
    let (addr, fut) = lan::serve_proxy(
        bind,
        &upstream,
        &fingerprint,
        Some(&outbox),
        shutdown_signal(),
    )
    .await?;
    tracing::info!(%addr, %upstream, "client proxy listening");
    fut.await?;
    Ok(())
}

/// Resolve on Ctrl+C or, on Unix, SIGTERM, so the bundled database is stopped cleanly.
async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut sig) => {
                sig.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
}
