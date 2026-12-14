use rusqlite::{Connection, Params, TransactionBehavior, params};
use serde_json::{Value as V, json};
use sha2::{Digest, Sha256};
use std::{fs, path::Path};
use uuid::Uuid;
type Result<T> = rusqlite::Result<T>;

pub fn open(file: &Path) -> std::result::Result<Connection, Box<dyn std::error::Error>> {
    let mut db = Connection::open(file)?;
    db.execute_batch(
        "PRAGMA foreign_keys=ON; CREATE TABLE IF NOT EXISTS schema_versions(name TEXT PRIMARY KEY)",
    )?;
    let mut paths = fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../migrations"))?
        .map(|entry| entry.map(|f| f.path()))
        .collect::<std::io::Result<Vec<_>>>()?;
    paths.sort();
    for p in paths
        .into_iter()
        .filter(|p| p.extension().is_some_and(|e| e == "sql"))
    {
        let name = p.file_name().unwrap().to_string_lossy();
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if !tx
            .prepare("SELECT 1 FROM schema_versions WHERE name=?")?
            .exists([name.as_ref()])?
        {
            tx.execute_batch(&fs::read_to_string(&p)?)?;
            tx.execute("INSERT INTO schema_versions VALUES(?)", [name.as_ref()])?;
        }
        tx.commit()?;
    }
    Ok(db)
}
pub fn digest(key: &str) -> String {
    format!("{:x}", Sha256::digest(key.as_bytes()))
}
pub fn issue(db: &Connection, agency: &str, client: Option<&str>) -> Result<String> {
    let key = format!("ch_{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    db.execute(
        "INSERT INTO channel_keys(digest,agency,client) VALUES(?,?,?)",
        params![digest(&key), agency, client],
    )?;
    Ok(key)
}
fn records(db: &Connection, sql: &str, args: impl Params) -> Result<Vec<V>> {
    let mut stmt = db.prepare(sql)?;
    let names = stmt
        .column_names()
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    stmt.query_map(args, |r| {
        let mut v = json!({});
        for (i, k) in names.iter().enumerate() {
            v[k] = match r.get_ref(i)? {
                rusqlite::types::ValueRef::Text(_) => V::String(r.get(i)?),
                _ => r.get::<_, V>(i)?,
            }
        }
        Ok(v)
    })?
    .collect()
}
pub fn statement(db: &Connection, agency: &str) -> Result<V> {
    let month: String = db.query_row("SELECT strftime('%Y-%m','now')", [], |r| r.get(0))?;
    let mut clients = records(
        db,
        "SELECT c.client,coalesce(u.usage_micro_gbp,0) AS usage,coalesce(u.settled_requests,0) AS requests FROM clients c LEFT JOIN client_usage u ON u.agency=c.agency AND u.client=c.client AND u.month_utc=? WHERE c.agency=? ORDER BY c.client",
        [&month, agency],
    )?;
    let mut total = 0_i128;
    let fee = |v: i128| ((v * 45 + 5_000_000) / 10_000_000) as i64;
    for c in &mut clients {
        let before = fee(total);
        total += i128::from(c["usage"].as_i64().unwrap_or_default());
        c["feePence"] = json!(fee(total) - before);
    }
    let usage = records(
        db,
        "SELECT r.client,s.actual AS micro_gbp,u.* FROM openai_usage u JOIN reservations r USING(request) JOIN settlements s USING(request) WHERE r.agency=? AND substr(s.recorded_at,1,7)=? ORDER BY s.rowid DESC",
        [agency, &month],
    )?;
    let wallet = records(
        db,
        "SELECT available,held FROM wallets WHERE agency=?",
        [agency],
    )?
    .pop();
    let receipts = records(
        db,
        "SELECT payment,credit_pence,fee_pence,paid_pence,recorded_at FROM topups WHERE agency=? AND substr(recorded_at,1,7)=? ORDER BY rowid DESC",
        [agency, &month],
    )?;
    Ok(
        json!({"month":month,"clients":clients,"providerUsage":usage,"wallet":wallet,"receipts":receipts}),
    )
}
