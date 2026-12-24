use tokio_postgres::{Client, NoTls};
use tradoor_codec::manifest::Manifest;
use tradoor_core::time::{iso_date, parse_iso};
use tradoor_venues::MarketRef;

use crate::StoreError;

mod embedded {
    refinery::embed_migrations!("../../migrations");
}

/// The first of `ours` that is not in a database though a later one is: merged late, and refinery runs it no more.
fn passed_over(ours: &[i64], applied: &[i64]) -> Option<i64> {
    let newest = applied.iter().max()?;
    ours.iter().copied().filter(|v| v < newest && !applied.contains(v)).min()
}

pub struct Db {
    client: Client,
}

#[derive(Debug, Clone)]
pub struct TrackedMarket {
    pub market: MarketRef,
    /// Epoch ms of the first day kept.
    pub history_from: i64,
}

impl Db {
    pub async fn connect(url: &str) -> Result<Self, StoreError> {
        let (client, connection) = tokio_postgres::connect(url, NoTls).await?;
        tokio::spawn(async move {
            if let Err(e) = connection.await {
                tracing::error!(error = %e, "postgres connection closed");
            }
        });
        Ok(Self { client })
    }

    pub fn client(&self) -> &Client {
        &self.client
    }

    pub async fn migrate(&mut self) -> Result<(), StoreError> {
        // A database a newer Stonky has been at is no reason not to start: its migrations only add, and the way back
        // from an update is then the older image alone (docs/going-back.md).
        let runner = embedded::migrations::runner().set_abort_missing(false);
        // But one of ours numbered under what is in already would be passed over in silence, its columns never there.
        // A new database has no list of them yet.
        let begun: bool = self.client.query_one("SELECT to_regclass('refinery_schema_history') IS NOT NULL", &[]).await?.get(0);
        let applied: Vec<i64> = if begun { runner.get_applied_migrations_async(&mut self.client).await?.iter().map(|m| i64::from(m.version())).collect() } else { Vec::new() };
        if let Some(late) = passed_over(&runner.get_migrations().iter().map(|m| i64::from(m.version())).collect::<Vec<_>>(), &applied) {
            return Err(StoreError::LateMigration(late));
        }
        let report = runner.run_async(&mut self.client).await?;
        for m in report.applied_migrations() {
            tracing::info!(migration = %m, "applied");
        }
        Ok(())
    }

    /// Replace the partition index for one market with what the manifest lists.
    pub async fn sync_partitions(&mut self, market: &MarketRef, manifest: &Manifest) -> Result<(), StoreError> {
        let tx = self.client.transaction().await?;
        let m = market.to_string();
        tx.execute("DELETE FROM partition WHERE market = $1", &[&m]).await?;
        let stmt = tx
            .prepare("INSERT INTO partition (market, base, period, rows, bytes, sha256, first_open, last_open, source) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, 'sync')")
            .await?;
        for (base, list) in &manifest.bases {
            for p in list {
                let (rows, bytes) = (p.rows as i32, p.bytes as i32);
                tx.execute(&stmt, &[&m, base, &p.period, &rows, &bytes, &p.sha256, &p.first_open, &p.last_open]).await?;
            }
        }
        tx.commit().await?;
        Ok(())
    }

    pub async fn tracked_markets(&self) -> Result<Vec<TrackedMarket>, StoreError> {
        let rows = self.client.query("SELECT market, history_from::text FROM tracked_market WHERE enabled ORDER BY market", &[]).await?;
        Ok(rows
            .iter()
            .filter_map(|r| {
                let market = MarketRef::parse(r.get::<_, &str>(0))?;
                Some(TrackedMarket { market, history_from: parse_iso(r.get::<_, &str>(1))? })
            })
            .collect())
    }

    /// Start keeping a market, or extend how far back it is kept.
    pub async fn track(&self, market: &MarketRef, from: i64) -> Result<(), StoreError> {
        self.client
            .execute(
                "INSERT INTO tracked_market (market, history_from) VALUES ($1, $2::text::date)
                 ON CONFLICT (market) DO UPDATE SET history_from = least(tracked_market.history_from, excluded.history_from), enabled = TRUE",
                &[&market.to_string(), &iso_date(from)],
            )
            .await?;
        Ok(())
    }

    pub async fn start_run(&self, job: &str, market: Option<&MarketRef>) -> Result<i64, StoreError> {
        let row = self.client.query_one("INSERT INTO ingest_run (job, market, status) VALUES ($1, $2, 'running') RETURNING id", &[&job, &market.map(ToString::to_string)]).await?;
        Ok(row.get(0))
    }

    pub async fn finish_run(&self, id: i64, ok: bool, stats: serde_json::Value, error: Option<String>) -> Result<(), StoreError> {
        self.client
            .execute(
                "UPDATE ingest_run SET status = $2, finished_at = now(), stats = $3, error = $4 WHERE id = $1",
                &[&id, &if ok { "success" } else { "failed" }, &stats, &error],
            )
            .await?;
        Ok(())
    }

    pub async fn record_gap(&self, market: &MarketRef, base: &str, from_open: i64, to_open: i64, reason: &str) -> Result<(), StoreError> {
        self.client
            .execute(
                "INSERT INTO data_gap (market, base, from_open, to_open, reason) VALUES ($1, $2, $3, $4, $5)
                 ON CONFLICT (market, base, from_open) DO UPDATE SET to_open = excluded.to_open, reason = excluded.reason",
                &[&market.to_string(), &base, &from_open, &to_open, &reason],
            )
            .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::passed_over;

    #[test]
    fn only_a_migration_merged_late_stops_the_start() {
        assert_eq!(passed_over(&[1, 2, 3], &[]), None, "a new database");
        assert_eq!(passed_over(&[1, 2, 3], &[1, 2]), None, "one to run");
        assert_eq!(passed_over(&[1, 2, 3], &[1, 2, 3, 4, 5]), None, "a newer Stonky's: started all the same");
        assert_eq!(passed_over(&[1, 2, 3, 4], &[1, 2, 4]), Some(3), "3 came after 4 was in");
        assert_eq!(passed_over(&[1, 2, 3], &[1, 3, 4]), Some(2));
    }

    #[test]
    fn no_two_migrations_here_have_one_number() {
        let mut all: Vec<_> = super::embedded::migrations::runner().get_migrations().iter().map(|m| m.version()).collect();
        let n = all.len();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), n);
    }

    /// `DATABASE_URL=postgres://… cargo test -p tradoor-store migrate -- --ignored`: a scratch server, where it makes a database.
    #[tokio::test]
    #[ignore = "needs a Postgres at DATABASE_URL"]
    async fn migrate_starts_on_a_new_database_and_a_newer_one_but_not_past_a_late_one() {
        let url = std::env::var("DATABASE_URL").expect("DATABASE_URL");
        let admin = super::Db::connect(&url).await.unwrap();
        admin.client().batch_execute("DROP DATABASE IF EXISTS zz_test_migrate WITH (FORCE)").await.unwrap();
        admin.client().batch_execute("CREATE DATABASE zz_test_migrate").await.unwrap();
        let mut db = super::Db::connect(&format!("{}/zz_test_migrate", url.rsplit_once('/').unwrap().0)).await.unwrap();
        db.migrate().await.unwrap();
        db.migrate().await.unwrap();
        db.client().batch_execute("INSERT INTO refinery_schema_history VALUES (9999, 'newer', '2027-01-01T00:00:00Z', '1')").await.unwrap();
        db.migrate().await.unwrap();
        db.client().batch_execute("DELETE FROM refinery_schema_history WHERE version = 66").await.unwrap();
        assert!(matches!(db.migrate().await, Err(crate::StoreError::LateMigration(66))));
        drop(db);
        admin.client().batch_execute("DROP DATABASE zz_test_migrate WITH (FORCE)").await.unwrap();
    }
}
