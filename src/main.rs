mod ai;
mod chatrun;
mod version;
mod coach;
mod config;
mod db;
mod feel;
mod garmin;
mod insights;
mod lapcheck;
mod plan;
mod predict;
mod push;
mod readiness;
mod running;
mod secrets;
mod seed;
mod state;
mod vault;
mod web;

use std::{sync::Arc, time::Duration};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info,tower_http=info".into()))
        .init();

    // The command-line AI tools keep their own sign-in under $HOME (a persistent volume in Docker).
    if let Some(h) = std::env::var_os("HOME").filter(|h| std::env::var_os("DB_PATH").is_some() && !h.is_empty()) {
        let _ = std::fs::create_dir_all(&h);
        #[cfg(unix)]
        { use std::os::unix::fs::PermissionsExt; let _ = std::fs::set_permissions(&h, std::fs::Permissions::from_mode(0o700)); }
    }
    let cfg = config::Config::from_env()?;
    let db = db::Db::connect(&cfg).await?;

    // Master key for the encrypted secret store (own file, outside the DB volume).
    let vault = vault::Vault::load_or_create(&cfg.secrets_dir)?;

    // CLI helpers: `sync [days]`, `seed [days]`, `export` (JSON files for ad-hoc analysis in chat).
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("sync") => {
            let days = args.get(2).and_then(|d| d.parse().ok()).unwrap_or(30);
            let full = state::resolve(cfg.clone(), &db, &vault).await?;
            let n = garmin::sync::sync_days(&garmin::Garmin::new(&full), &db, days).await?;
            println!("synced {n} days");
            return Ok(());
        }
        Some("backup") => {
            let dest = args.get(2).ok_or_else(|| anyhow::anyhow!("usage: garmin-coach backup <file>"))?;
            db.backup(dest).await?;
            println!("backup written to {dest} (encrypted secrets inside; keep master_key separate)");
            return Ok(());
        }
        Some("seed") => {
            seed::run(&db, args.get(2).and_then(|d| d.parse().ok()).unwrap_or(90)).await?;
            println!("seeded demo data");
            return Ok(());
        }
        Some("export") => {
            std::fs::create_dir_all("exports")?;
            std::fs::write("exports/daily.json", serde_json::to_string_pretty(&db.recent_daily(3650).await?)?)?;
            std::fs::write("exports/activities.json", serde_json::to_string_pretty(&db.recent_activities(5000).await?)?)?;
            let since = (chrono::Local::now().date_naive() - chrono::Duration::days(3650)).to_string();
            let runs = db.runs_since(&since).await?;
            let mut with_laps = vec![];
            for mut r in runs {
                let id = r["garmin_id"].as_i64().unwrap_or(0);
                r["laps"] = serde_json::Value::Array(db.splits(id).await?);
                with_laps.push(r);
            }
            std::fs::write("exports/runs.json", serde_json::to_string_pretty(&with_laps)?)?;
            std::fs::write("exports/memory.json", serde_json::to_string_pretty(&db.recall("", 500).await?)?)?;
            println!("wrote exports/{{daily,activities,runs,memory}}.json");
            return Ok(());
        }
        _ => {}
    }

    let bind = cfg.bind.clone();
    let st = Arc::new(state::AppState::load(db, vault).await?);
    {
        // Log only WHICH secrets exist, never their values.
        let c = st.cfg();
        tracing::info!(
            "secrets: garmin={} anthropic={} openai={} dashboard_login={} onboarded={}",
            c.garmin_key.is_some(), c.anthropic_key.is_some(), c.openai_key.is_some(), c.app_pass.is_some(), st.marker("onboarded")
        );
    }

    if let Err(e) = insights::seed_exercises(&st).await { tracing::warn!("exercise seed failed: {e:#}"); }
    // Background sync every 3 hours (picks up a key added later through the setup wizard).
    let bg = st.clone();
    tokio::spawn(async move {
        loop {
            let g = bg.garmin();
            if g.configured() && bg.marker("onboarded") {
                match garmin::sync::sync_days(&g, &bg.db, 3).await {
                    Ok(n) => {
                        tracing::info!("background sync: {n} days");
                        if let Err(e) = insights::after_sync(&bg).await { tracing::warn!("insights failed: {e:#}"); }
                    }
                    Err(e) => tracing::warn!("background sync failed: {e:#}"),
                }
            }
            tokio::time::sleep(Duration::from_secs(3 * 3600)).await;
        }
    });

    let listener = tokio::net::TcpListener::bind(&bind).await?;
    tracing::info!("listening on {bind}");
    axum::serve(listener, web::router(st)).await?;
    Ok(())
}
