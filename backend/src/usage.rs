//! CPU and memory history of each server, for the Usage graphs.
//!
//! A background task samples every running server every
//! [`SAMPLE_INTERVAL`] with one `stats --no-stream` call and keeps a day of
//! samples. `GET /v0/servers/{id}/usage?range=1h|24h` returns them, averaged
//! into fixed buckets so a day stays a few hundred points.

use std::{collections::BTreeMap, time::Duration};

use axum::{
    Json,
    extract::{Path, Query, State},
};
use axum_extra::extract::cookie::CookieJar;
use serde::{Deserialize, Serialize};

use crate::{
    AppState,
    auth::{ApiError, current_user, internal},
    servers::server_access,
};

pub const SAMPLE_INTERVAL: Duration = Duration::from_secs(30);
/// Samples older than this are deleted (a day plus a little slack).
const RETENTION_SECS: i64 = 25 * 60 * 60;
/// Prune old samples every this many sampling rounds (~10 minutes).
const PRUNE_EVERY: u32 = 20;

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs() as i64)
}

/// Start the sampler. Errors are logged and the next round tries again.
pub fn spawn_sampler(state: AppState) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(SAMPLE_INTERVAL);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut round: u32 = 0;
        loop {
            ticker.tick().await;
            if let Err(error) = sample(&state).await {
                eprintln!("Could not record server usage: {error}");
            }
            round = round.wrapping_add(1);
            if round.is_multiple_of(PRUNE_EVERY) {
                let cutoff = unix_now() - RETENTION_SECS;
                if let Err(error) = sqlx::query("DELETE FROM server_usage WHERE sampled_at < $1")
                    .bind(cutoff)
                    .execute(&state.db)
                    .await
                {
                    eprintln!("Could not prune server usage: {error}");
                }
            }
        }
    });
}

async fn sample(state: &AppState) -> Result<(), sqlx::Error> {
    let rows: Vec<(i64, String)> =
        sqlx::query_as("SELECT id, container_name FROM servers WHERE status = 'ready'")
            .fetch_all(&state.db)
            .await?;
    if rows.is_empty() {
        return Ok(());
    }
    let states = state.runtime.states().await;
    let running: Vec<String> = rows
        .iter()
        .filter(|(_, container)| states.get(container).is_some_and(|s| s == "running"))
        .map(|(_, container)| container.clone())
        .collect();
    let stats = state.runtime.stats(&running).await;
    if stats.is_empty() {
        return Ok(());
    }
    // Align samples to the interval so every server shares timestamps.
    let step = SAMPLE_INTERVAL.as_secs() as i64;
    let now = unix_now() / step * step;
    // One insert per server, outside a transaction: a server deleted since
    // the list was read must not cost every other server its sample.
    for (id, container) in &rows {
        let Some(usage) = stats.get(container) else {
            continue;
        };
        let inserted = sqlx::query(
            "INSERT INTO server_usage
                 (server_id, sampled_at, cpu_percent, memory_bytes, memory_limit_bytes)
             VALUES ($1, $2, $3, $4, $5)
             ON CONFLICT (server_id, sampled_at) DO NOTHING",
        )
        .bind(id)
        .bind(now)
        .bind(usage.cpu_percent)
        .bind(i64::try_from(usage.memory_bytes).unwrap_or(i64::MAX))
        .bind(i64::try_from(usage.memory_limit_bytes).unwrap_or(i64::MAX))
        .execute(&state.db)
        .await;
        if let Err(error) = inserted {
            eprintln!("Could not record usage of server {id}: {error}");
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
pub enum Range {
    #[default]
    #[serde(rename = "1h")]
    Hour,
    #[serde(rename = "24h")]
    Day,
}

impl Range {
    fn seconds(self) -> i64 {
        match self {
            Self::Hour => 60 * 60,
            Self::Day => 24 * 60 * 60,
        }
    }

    /// Width of one point: every sample for an hour, 5 minutes for a day.
    fn bucket(self) -> i64 {
        match self {
            Self::Hour => SAMPLE_INTERVAL.as_secs() as i64,
            Self::Day => 5 * 60,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct UsageQuery {
    #[serde(default)]
    range: Range,
}

/// One point: averages over its bucket, plus the bucket's CPU peak.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsagePoint {
    /// Start of the bucket, Unix seconds.
    pub t: i64,
    pub cpu_percent: f64,
    pub cpu_peak: f64,
    pub memory_bytes: u64,
    pub memory_limit_bytes: u64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageHistory {
    /// Seconds per point; consecutive points further apart mean a gap
    /// (the server was stopped or the panel was not running).
    interval_seconds: i64,
    from: i64,
    to: i64,
    points: Vec<UsagePoint>,
}

/// Average raw samples `(t, cpu, memory, limit)` into buckets of `width`.
pub fn bucket_samples(samples: &[(i64, f64, i64, i64)], width: i64) -> Vec<UsagePoint> {
    let mut buckets: BTreeMap<i64, (f64, f64, i128, i64, u32)> = BTreeMap::new();
    for &(t, cpu, memory, limit) in samples {
        let start = t.div_euclid(width) * width;
        let entry = buckets.entry(start).or_insert((0.0, 0.0, 0, 0, 0));
        entry.0 += cpu;
        entry.1 = entry.1.max(cpu);
        entry.2 += i128::from(memory);
        entry.3 = entry.3.max(limit);
        entry.4 += 1;
    }
    buckets
        .into_iter()
        .map(|(t, (cpu, peak, memory, limit, count))| UsagePoint {
            t,
            cpu_percent: cpu / f64::from(count),
            cpu_peak: peak,
            memory_bytes: u64::try_from(memory / i128::from(count)).unwrap_or(0),
            memory_limit_bytes: u64::try_from(limit).unwrap_or(0),
        })
        .collect()
}

/// `GET /v0/servers/{id}/usage?range=1h|24h`
pub async fn history(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
    Query(query): Query<UsageQuery>,
) -> Result<Json<UsageHistory>, ApiError> {
    let user = current_user(&state.db, &jar).await?;
    // Anyone who may open the server may see its usage.
    server_access(&state, id, &user).await?;

    let to = unix_now();
    let from = to - query.range.seconds();
    let samples: Vec<(i64, f64, i64, i64)> = sqlx::query_as(
        "SELECT sampled_at, cpu_percent, memory_bytes, memory_limit_bytes
           FROM server_usage
          WHERE server_id = $1 AND sampled_at >= $2
          ORDER BY sampled_at",
    )
    .bind(id)
    .bind(from)
    .fetch_all(&state.db)
    .await
    .map_err(|_| internal("Could not load the usage history."))?;

    Ok(Json(UsageHistory {
        interval_seconds: query.range.bucket(),
        from,
        to,
        points: bucket_samples(&samples, query.range.bucket()),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buckets_average_and_keep_peaks() {
        let samples = [
            (0, 10.0, 100, 1000),
            (30, 30.0, 300, 1000),
            (300, 50.0, 500, 2000),
        ];
        let points = bucket_samples(&samples, 300);
        assert_eq!(points.len(), 2);
        assert_eq!(points[0].t, 0);
        assert!((points[0].cpu_percent - 20.0).abs() < 1e-9);
        assert!((points[0].cpu_peak - 30.0).abs() < 1e-9);
        assert_eq!(points[0].memory_bytes, 200);
        assert_eq!(points[1].t, 300);
        assert_eq!(points[1].memory_limit_bytes, 2000);
        assert!(bucket_samples(&[], 30).is_empty());
    }

    #[test]
    fn ranges_parse_from_the_query() {
        let hour: UsageQuery = serde_json::from_str(r#"{"range":"1h"}"#).unwrap();
        let day: UsageQuery = serde_json::from_str(r#"{"range":"24h"}"#).unwrap();
        let default: UsageQuery = serde_json::from_str("{}").unwrap();
        assert_eq!(hour.range, Range::Hour);
        assert_eq!(day.range, Range::Day);
        assert_eq!(default.range, Range::Hour);
    }
}
