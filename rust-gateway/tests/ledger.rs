#![cfg(not(target_arch = "wasm32"))]
mod common;
use common::database;
use rusqlite::params;
#[test]
fn reservation_limits_and_settlement() {
    let db = database();
    for round in 0..5 {
        let agency = format!("workspace-{round}");
        db.execute("INSERT INTO wallets(agency) VALUES(?)", [&agency])
            .unwrap();
        db.execute("INSERT INTO clients VALUES(?1,'a'),(?1,'b')", [&agency])
            .unwrap();
        let topup = || {
            db.execute("INSERT INTO topups(payment,agency,credit_pence,paid_pence) VALUES(?1,?1,2000,2090)",[&agency])
        };
        topup().unwrap();
        assert!(topup().unwrap_err().to_string().contains("UNIQUE"));
        let mut winners = Vec::new();
        for i in 0..40 {
            let id = format!("{agency}-{i}");
            let client = if i % 2 == 0 { "a" } else { "b" };
            match db.execute("INSERT INTO reservations(request,agency,client,maximum,key_digest) VALUES(?,?,?,5000000,NULL)",params![id,agency,client]){
 Ok(1)=>winners.push(id),
 Err(e) if e.to_string().contains("insufficient credit")=>(),
 result=>panic!("{result:?}")
 }
        }
        assert_eq!(winners.len(), 4);
        let balance = || {
            db.query_row(
                "SELECT available,held FROM wallets WHERE agency=?",
                [&agency],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
            )
            .unwrap()
        };
        assert_eq!(balance(), (0, 20_000_000));
        let settle = |id: &str, amount: i64| {
            db.execute(
                "INSERT INTO settlements(request,actual) VALUES(?,?)",
                params![id, amount],
            )
        };
        assert!(
            settle(&winners[0], 5_000_001)
                .unwrap_err()
                .to_string()
                .contains("exceeds reservation")
        );
        for id in &winners {
            settle(id, 4_000_000).unwrap();
        }
        assert!(
            settle(&winners[0], 4_000_000)
                .unwrap_err()
                .to_string()
                .contains("UNIQUE")
        );
        assert_eq!(balance(), (4_000_000, 0));
        for client in ["a", "b"] {
            let usage: i64 = db
                .query_row(
                    "SELECT usage_micro_gbp FROM client_usage WHERE agency=? AND client=?",
                    params![agency, client],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(usage, 8_000_000);
        }
    }
}

#[test]
fn monthly_statement_is_scoped() {
    let db = database();
    db.execute_batch("INSERT INTO wallets(agency,available) VALUES('one',100);
 INSERT INTO clients VALUES('one','a');
 INSERT INTO reservations(request,agency,client,maximum) VALUES('r','one','a',10);
 INSERT INTO settlements(request,actual,recorded_at) VALUES('r',5,'2026-02-01 00:00:00');
 INSERT INTO openai_usage(request,provider_id,model,input_tokens,cached_tokens,output_tokens,usd_nano,gbp_per_usd,fx_date)
 VALUES('r','fixture','model',1,0,1,5000,1,'2026-02-01');").unwrap();
    let mut settled = db.prepare(include_str!("../src/settled.sql")).unwrap();
    let mut interrupted = db.prepare(include_str!("../src/interrupted.sql")).unwrap();
    for (scope, expected) in [
        (["one", "a", "2026-02"], true),
        (["two", "a", "2026-02"], false),
        (["one", "b", "2026-02"], false),
        (["one", "a", "2026-01"], false),
    ] {
        assert_eq!(settled.exists(scope).unwrap(), expected);
        assert!(!interrupted.exists(scope).unwrap());
    }
}

#[test]
fn route_policy_intersects_workspace_key_and_network() {
    let db = database();
    db.execute_batch(r#"INSERT INTO wallets(agency) VALUES('a'),('b');
 INSERT INTO clients VALUES('a','c');
 INSERT INTO channel_keys(digest,agency,client) VALUES('key','a','c');
 INSERT INTO workspace_provider_rules(agency,providers) VALUES('a','["openai","amazon"]'),('b','[]');
 INSERT INTO workspace_model_rules(agency,models,zdr,tools) VALUES('a','["gpt-5.4-mini"]',0,0);
 INSERT INTO key_provider_rules(digest,agency,allowed_providers) VALUES('key','a','["openai"]');
 INSERT INTO workspace_ip_rules VALUES('a','["127.0.0.1"]');"#).unwrap();
    let permitted = |key: &str, ip: &str, provider: &str, model: &str| {
        db.prepare(include_str!("../src/permit.sql"))
            .unwrap()
            .exists([key, ip, provider, model])
            .unwrap()
    };
    let allowed = || permitted("key", "127.0.0.1", "openai", "gpt-5.4-mini");
    assert!(allowed());
    assert!(!permitted("invalid", "127.0.0.1", "openai", "gpt-5.4-mini"));
    assert!(!permitted("key", "127.0.0.2", "openai", "gpt-5.4-mini"));
    assert!(!permitted("key", "127.0.0.1", "amazon", "gpt-5.4-mini"));
    assert!(!permitted("key", "127.0.0.1", "openai", "other"));
    db.execute_batch("UPDATE workspace_model_rules SET tools=1, models=NULL")
        .unwrap();
    assert!(allowed());
    assert!(!permitted(
        "key",
        "127.0.0.1",
        "openai",
        "text-embedding-3-small"
    ));
    db.execute_batch("UPDATE workspace_model_rules SET tools=0, zdr=1")
        .unwrap();
    assert!(!allowed());
    db.execute_batch("UPDATE workspace_model_rules SET zdr=0;UPDATE channel_keys SET disabled=1")
        .unwrap();
    assert!(!allowed());
    db.execute_batch("UPDATE channel_keys SET disabled=0,expires_at=1")
        .unwrap();
    assert!(!allowed());
}

#[test]
fn spent_identity_trial_cannot_be_reserved_twice() {
    let db = database();
    db.execute_batch(
        "INSERT INTO wallets(agency) VALUES('a');
 INSERT INTO oauth_identities VALUES('google','g','a'),('github','h','a');
 INSERT INTO clients VALUES('a','trial');
 INSERT INTO reservations(request,agency,client,maximum) VALUES('one','a','trial',250000);
 INSERT INTO settlements(request,actual) VALUES('one',250000);",
    )
    .unwrap();
    let err=db.execute("INSERT INTO reservations(request,agency,client,maximum) VALUES('two','a','trial',10000)",[]).unwrap_err();
    assert!(err.to_string().contains("insufficient credit"));
}
