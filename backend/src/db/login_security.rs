use rusqlite::{Connection, params};
use serde::Serialize;
use std::net::{IpAddr, Ipv6Addr};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

/// Match the existing login limiter: IPv6 clients share a /64 quota.
pub fn key(ip: IpAddr) -> String {
    match ip.to_canonical() {
        IpAddr::V6(ip) => {
            IpAddr::V6(Ipv6Addr::from(u128::from(ip) & (u128::MAX << 64))).to_string()
        }
        ip => ip.to_string(),
    }
}

#[derive(Default)]
pub struct Location {
    pub country: Option<String>,
    pub region: Option<String>,
    pub city: Option<String>,
}

#[derive(Debug, PartialEq)]
pub enum Decision {
    Allow,
    Limited(u64),
    Banned,
}

/// Atomic admission and counters survive restarts and concurrent login requests.
/// Five-request burst, with one new request available every twelve seconds.
pub fn begin(
    conn: &mut Connection,
    ip: IpAddr,
    peer: IpAddr,
    location: &Location,
    now: i64,
) -> rusqlite::Result<Decision> {
    prune(conn, now)?;
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let key = key(ip);
    tx.execute(
        "INSERT OR IGNORE INTO login_ips(ip,client_ip,first_seen) VALUES (?1,?2,?3)",
        params![key, ip.to_string(), now],
    )?;
    let (tat, ban): (i64, Option<i64>) = tx.query_row(
        "SELECT tat_ms,ban_until FROM login_ips WHERE ip=?1",
        [&key],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let decision = if ban.is_some_and(|until| until == 0 || until > now) {
        Decision::Banned
    } else if tat > now + 48_000 {
        Decision::Limited(((tat - now - 48_000 + 999) / 1000) as u64)
    } else {
        Decision::Allow
    };
    let next_tat = if decision == Decision::Allow {
        tat.max(now) + 12_000
    } else {
        tat
    };
    tx.execute("UPDATE login_ips SET client_ip=?2,peer_ip=?3,country=COALESCE(?4,country),region=COALESCE(?5,region),city=COALESCE(?6,city),last_seen=?7,attempts=attempts+1,tat_ms=?8 WHERE ip=?1",
        params![key,ip.to_string(),peer.to_string(),location.country,location.region,location.city,now,next_tat])?;
    tx.commit()?;
    Ok(decision)
}

pub fn finish(conn: &Connection, ip: IpAddr, outcome: &str, status: u16) -> rusqlite::Result<()> {
    conn.execute("UPDATE login_ips SET successes=successes+?2,failures=failures+?3,limited=limited+?4,banned_attempts=banned_attempts+?5,last_outcome=?6,last_status=?7 WHERE ip=?1",
        params![key(ip),outcome=="success",outcome=="invalid_credentials",outcome=="rate_limited",outcome=="banned",outcome,status])?;
    Ok(())
}

pub fn ban(
    conn: &Connection,
    ip: IpAddr,
    until: i64,
    reason: &str,
    actor: &str,
    now: i64,
) -> rusqlite::Result<()> {
    conn.execute("INSERT INTO login_ips(ip,client_ip,first_seen,ban_until,ban_reason,banned_by,banned_at) VALUES (?1,?2,?3,?4,?5,?6,?3)
        ON CONFLICT(ip) DO UPDATE SET ban_until=excluded.ban_until,ban_reason=excluded.ban_reason,banned_by=excluded.banned_by,banned_at=excluded.banned_at",
        params![key(ip),ip.to_string(),now,until,reason,actor])?;
    Ok(())
}

pub fn unblock(conn: &Connection, ip: IpAddr) -> rusqlite::Result<()> {
    conn.execute("UPDATE login_ips SET ban_until=NULL,ban_reason='',banned_by=NULL,banned_at=NULL,tat_ms=0 WHERE ip=?1", [key(ip)])?;
    Ok(())
}

/// Retain recent activity, capped at 10,000 inactive entries, plus active blocks.
pub fn prune(conn: &Connection, now: i64) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM login_ips WHERE (ban_until IS NULL OR (ban_until>0 AND ban_until<=?1)) AND tat_ms<=?1 AND (COALESCE(last_seen,first_seen)<?2 OR ip NOT IN (SELECT ip FROM login_ips ORDER BY COALESCE(last_seen,first_seen) DESC LIMIT 10000))", params![now,now-30*86_400_000])?;
    Ok(())
}

#[derive(Serialize)]
pub struct Entry {
    ip: String,
    client_ip: String,
    peer_ip: String,
    country: Option<String>,
    region: Option<String>,
    city: Option<String>,
    first_seen: i64,
    last_seen: Option<i64>,
    attempts: i64,
    successes: i64,
    failures: i64,
    limited: i64,
    banned_attempts: i64,
    last_outcome: Option<String>,
    last_status: Option<u16>,
    pub ban_until: Option<i64>,
    pub limited_until: Option<i64>,
    ban_reason: String,
    banned_by: Option<String>,
}
#[derive(Serialize)]
pub struct Overview {
    rows: Vec<Entry>,
    total: i64,
    blocked: i64,
    attempts: i64,
    failures: i64,
}

pub fn overview(
    conn: &Connection,
    search: &str,
    blocked_only: bool,
    offset: u32,
    now: i64,
) -> rusqlite::Result<Overview> {
    let active = "(ban_until=0 OR ban_until>?1 OR tat_ms>?1+48000)";
    let filter = format!("instr(ip,?2)>0 AND (?3=0 OR {active})");
    let total = conn.query_row(
        &format!("SELECT count(*) FROM login_ips WHERE {filter}"),
        params![now, search, blocked_only],
        |r| r.get(0),
    )?;
    let (blocked,attempts,failures) = conn.query_row(&format!("SELECT COALESCE(sum(CASE WHEN {active} THEN 1 ELSE 0 END),0),COALESCE(sum(attempts),0),COALESCE(sum(failures),0) FROM login_ips"), [now], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
    let mut stmt = conn.prepare(&format!("SELECT ip,client_ip,peer_ip,country,region,city,first_seen,last_seen,attempts,successes,failures,limited,banned_attempts,last_outcome,last_status,ban_until,tat_ms,ban_reason,banned_by FROM login_ips WHERE {filter} ORDER BY CASE WHEN {active} THEN 0 ELSE 1 END,COALESCE(last_seen,first_seen) DESC,ip LIMIT 50 OFFSET ?4"))?;
    let rows = stmt
        .query_map(params![now, search, blocked_only, offset], |r| {
            let until: Option<i64> = r.get(15)?;
            let tat: i64 = r.get(16)?;
            Ok(Entry {
                ip: r.get(0)?,
                client_ip: r.get(1)?,
                peer_ip: r.get(2)?,
                country: r.get(3)?,
                region: r.get(4)?,
                city: r.get(5)?,
                first_seen: r.get(6)?,
                last_seen: r.get(7)?,
                attempts: r.get(8)?,
                successes: r.get(9)?,
                failures: r.get(10)?,
                limited: r.get(11)?,
                banned_attempts: r.get(12)?,
                last_outcome: r.get(13)?,
                last_status: r.get(14)?,
                ban_until: until.filter(|t| *t == 0 || *t > now),
                limited_until: (tat > now + 48_000).then_some(tat - 48_000),
                ban_reason: r.get(17)?,
                banned_by: r.get(18)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(Overview {
        rows,
        total,
        blocked,
        attempts,
        failures,
    })
}

/// SQLite work runs off the async request executor.
pub async fn run<T, F>(data_dir: String, operation: F) -> Result<T, crate::error::AppError>
where
    T: Send + 'static,
    F: FnOnce(&mut Connection) -> rusqlite::Result<T> + Send + 'static,
{
    tokio::task::spawn_blocking(move || {
        let mut conn = super::shared_pool::open_shared_db(&data_dir).map_err(|_| ())?;
        operation(&mut conn).map_err(|_| ())
    })
    .await
    .map_err(|_| {
        crate::error::AppError::ServiceUnavailable("Login security storage is unavailable".into())
    })?
    .map_err(|_| {
        crate::error::AppError::ServiceUnavailable("Login security storage is unavailable".into())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::shared_pool::{open_shared_db, open_test_shared_db};
    fn ip() -> IpAddr {
        "198.51.100.9".parse().unwrap()
    }
    fn peer() -> IpAddr {
        "172.28.0.9".parse().unwrap()
    }

    #[test]
    fn quota_recovers_and_unblocking_resets_it_without_erasing_activity() {
        let mut conn = open_test_shared_db();
        let now = 1_000_000;
        for _ in 0..5 {
            assert_eq!(
                begin(&mut conn, ip(), peer(), &Location::default(), now).unwrap(),
                Decision::Allow
            );
            finish(&conn, ip(), "invalid_credentials", 401).unwrap();
        }
        assert_eq!(
            begin(&mut conn, ip(), peer(), &Location::default(), now).unwrap(),
            Decision::Limited(12)
        );
        finish(&conn, ip(), "rate_limited", 429).unwrap();
        assert_eq!(
            begin(&mut conn, ip(), peer(), &Location::default(), now + 11_000).unwrap(),
            Decision::Limited(1)
        );
        assert_eq!(
            begin(&mut conn, ip(), peer(), &Location::default(), now + 12_000).unwrap(),
            Decision::Allow
        );
        let rows = overview(&conn, "", true, 0, now + 12_000).unwrap();
        assert_eq!(rows.blocked, 1);
        assert_eq!(rows.failures, 5);
        unblock(&conn, ip()).unwrap();
        assert_eq!(overview(&conn, "", true, 0, now + 12_000).unwrap().total, 0);
        assert_eq!(
            begin(&mut conn, ip(), peer(), &Location::default(), now + 12_000).unwrap(),
            Decision::Allow
        );
        assert_eq!(
            overview(&conn, "", false, 0, now + 12_000)
                .unwrap()
                .attempts,
            9
        );
    }

    #[test]
    fn manual_bans_persist_expire_and_group_ipv6_by_64() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_str().unwrap();
        let first: IpAddr = "2001:db8:1:2::1".parse().unwrap();
        let second: IpAddr = "2001:db8:1:2::abcd".parse().unwrap();
        let now = 1_000_000;
        let conn = open_shared_db(path).unwrap();
        ban(
            &conn,
            first,
            now + 60_000,
            "Repeated attempts",
            "admin@example.com",
            now,
        )
        .unwrap();
        drop(conn);
        let mut conn = open_shared_db(path).unwrap();
        assert_eq!(
            begin(&mut conn, second, peer(), &Location::default(), now + 1).unwrap(),
            Decision::Banned
        );
        assert_eq!(
            begin(
                &mut conn,
                second,
                peer(),
                &Location::default(),
                now + 60_000
            )
            .unwrap(),
            Decision::Allow
        );
        ban(&conn, ip(), 0, "", "admin@example.com", now).unwrap();
        prune(&conn, now + 31 * 86_400_000).unwrap();
        assert_eq!(
            overview(&conn, "", true, 0, now + 31 * 86_400_000)
                .unwrap()
                .total,
            1
        );
        assert_eq!(
            begin(
                &mut conn,
                ip(),
                peer(),
                &Location::default(),
                now + 31 * 86_400_000
            )
            .unwrap(),
            Decision::Banned
        );
        unblock(&conn, ip()).unwrap();
        assert_eq!(
            begin(
                &mut conn,
                ip(),
                peer(),
                &Location::default(),
                now + 31 * 86_400_000
            )
            .unwrap(),
            Decision::Allow
        );
    }

    #[test]
    fn history_filters_and_retention_keep_active_blocks() {
        let mut conn = open_test_shared_db();
        let now = 1_000_000;
        begin(
            &mut conn,
            ip(),
            peer(),
            &Location {
                country: Some("CH".into()),
                region: None,
                city: Some("Lausanne".into()),
            },
            now,
        )
        .unwrap();
        finish(&conn, ip(), "success", 201).unwrap();
        let view = overview(&conn, "198.51", false, 0, now).unwrap();
        assert_eq!(view.rows[0].country.as_deref(), Some("CH"));
        assert_eq!(view.rows[0].successes, 1);
        assert_eq!(
            overview(&conn, "unmatched", false, 0, now).unwrap().total,
            0
        );
        assert_eq!(overview(&conn, "", false, 50, now).unwrap().rows.len(), 0);
        prune(&conn, now + 31 * 86_400_000).unwrap();
        assert_eq!(
            overview(&conn, "", false, 0, now + 31 * 86_400_000)
                .unwrap()
                .total,
            0
        );
    }

    #[test]
    fn concurrent_requests_share_one_quota() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_str().unwrap().to_string();
        open_shared_db(&path).unwrap();
        let handles: Vec<_> = (0..12)
            .map(|_| {
                let path = path.clone();
                std::thread::spawn(move || {
                    let mut conn = open_shared_db(&path).unwrap();
                    begin(&mut conn, ip(), peer(), &Location::default(), 1_000_000).unwrap()
                })
            })
            .collect();
        let allowed = handles
            .into_iter()
            .filter_map(|h| (h.join().unwrap() == Decision::Allow).then_some(()))
            .count();
        assert_eq!(allowed, 5);
    }
}
