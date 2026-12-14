#![cfg(not(target_arch = "wasm32"))]
mod common;
use common::database;
use rusqlite::{OptionalExtension, params};
use sha2::{Digest, Sha256};
#[test]
fn login_window() {
    let db = database();
    let key = "a".repeat(64);
    let hit = |k: &str| {
        db.query_row(include_str!("../src/auth-counter.sql"), [k], |r| {
            r.get::<_, i64>(0)
        })
    };
    for i in 1..=11 {
        assert_eq!(hit(&key).unwrap(), i)
    }
    assert!(
        hit("raw-ip-address")
            .unwrap_err()
            .to_string()
            .contains("CHECK")
    );
    assert!(db.execute("INSERT INTO auth_rate_limits(rate_key,window_started,attempts) VALUES(?,unixepoch(),0)",["b".repeat(64)]).unwrap_err().to_string().contains("CHECK"));
    db.execute(
        "UPDATE auth_rate_limits SET window_started=unixepoch()-61 WHERE rate_key=?",
        [&key],
    )
    .unwrap();
    assert_eq!(hit(&key).unwrap(), 1);
    assert_eq!(
        db.query_row("SELECT count(*) FROM auth_rate_limits", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        1
    )
}
#[test]
fn cap_uses_actual_and_releases_zero() {
    let db = database();
    db.execute_batch("INSERT INTO wallets(agency,available) VALUES('a',10000); INSERT INTO clients VALUES('a','demo')").unwrap();
    let digest =
        |letter: &str| format!("{:x}", Sha256::digest(format!("ch_{}", letter.repeat(64))));
    for (k, limit) in [("a", Some(100)), ("b", Some(0)), ("c", None)] {
        db.execute(
            "INSERT INTO channel_keys(digest,agency,client,limit_micro_gbp) VALUES(?,'a','demo',?)",
            params![digest(k), limit],
        )
        .unwrap();
    }
    let reserve = |id: &str, key: &str, amount: i64| {
        db.execute("INSERT INTO reservations(request,agency,client,maximum,key_digest) VALUES(?,'a','demo',?,?)",params![id,amount,digest(key)])
    };
    let wallet = || {
        db.query_row(
            "SELECT available,held FROM wallets WHERE agency='a'",
            [],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
        )
        .unwrap()
    };
    let charge = |id: &str, k: &str, max, actual: i64| {
        reserve(id, k, max).unwrap();
        db.execute(
            "INSERT INTO settlements(request,actual) VALUES(?,?)",
            params![id, actual],
        )
        .unwrap();
    };
    let denied = |id: &str, k: &str, amount| {
        assert!(
            reserve(id, k, amount)
                .unwrap_err()
                .to_string()
                .contains("key spend limit exceeded")
        )
    };
    charge("half", "a", 60, 50);
    denied("over", "a", 51);
    assert_eq!(wallet(), (9950, 0));
    charge("failed", "a", 50, 0);
    assert_eq!(wallet(), (9950, 0));
    charge("exact", "a", 50, 50);
    denied("past", "a", 1);
    assert_eq!(wallet(), (9900, 0));
    denied("zero", "b", 1);
    charge("legacy", "c", 100, 75);
    assert_eq!(wallet(), (9825, 0))
}
#[test]
fn key_history_is_scoped_and_persistent() {
    let db = database();
    db.execute_batch("INSERT INTO wallets(agency,available) VALUES ('a',10000),('b',10000);
 INSERT INTO clients VALUES('a','app'),('b','app');
 INSERT INTO channel_keys(digest,agency,client) VALUES ('ka','a','app'),('kb','b','app');
 INSERT INTO reservations(request,agency,client,maximum,key_digest) VALUES ('charge','a','app',500,'ka'),('zero','a','app',100,'ka'),('hold','a','app',200,'ka');
 INSERT INTO settlements(request,actual) VALUES('charge',300),('zero',0);").unwrap();
    let usage = |r: &rusqlite::Row<'_>| -> rusqlite::Result<(String, i64, i64, i64, i64)> {
        Ok((
            r.get("id")?,
            r.get("spent_micro_gbp")?,
            r.get("held_micro_gbp")?,
            r.get("settled_requests")?,
            r.get("pending_requests")?,
        ))
    };
    let get = |key: &str, agency: &str| {
        db.query_row(include_str!("../src/key-detail.sql"), [key, agency], usage)
            .optional()
            .unwrap()
    };
    let expected = Some(("ka".into(), 300, 200, 2, 1));
    assert_eq!(get("ka", "a"), expected);
    assert_eq!(
        db.query_row(include_str!("../src/key-list.sql"), params!["a", 0], usage)
            .optional()
            .unwrap(),
        expected
    );
    assert_eq!(get("ka", "b"), None);
    assert_eq!(get("kb", "b").unwrap().1, 0);
    db.execute_batch("UPDATE channel_keys SET disabled=1 WHERE digest='ka'; UPDATE channel_keys SET disabled=0 WHERE digest='ka'").unwrap();
    assert_eq!(get("ka", "a"), expected)
}
#[test]
fn monthly_limit_counts_previous_open_holds() {
    let db = database();
    db.execute_batch("INSERT INTO wallets(agency,available) VALUES('a',10000),('b',10000),('old',10000);
 INSERT INTO clients VALUES('a','c'),('b','c'),('old','c');
 INSERT INTO workspace_budgets(agency,limit_micro_gbp) VALUES('a',100);
 INSERT INTO reservations(request,agency,client,maximum,recorded_at) VALUES('previous','old','c',999,datetime('now','start of month','-1 second')),('pending','old','c',80,datetime('now','start of month','-1 second'));
 INSERT INTO settlements(request,actual,recorded_at) VALUES('previous',999,datetime('now','start of month','-1 second'));
 INSERT INTO workspace_budgets(agency,limit_micro_gbp) VALUES('old',100);").unwrap();
    let reserve = |id: &str, a: &str, v: i64| {
        db.execute(
            "INSERT INTO reservations(request,agency,client,maximum) VALUES(?,?,'c',?)",
            params![id, a, v],
        )
    };
    let denied = |a: &str, v| {
        assert!(
            reserve("denied", a, v)
                .unwrap_err()
                .to_string()
                .contains("workspace monthly budget exceeded")
        )
    };
    let month: String = db
        .query_row("SELECT strftime('%Y-%m','now')", [], |r| r.get(0))
        .unwrap();
    let snapshot = |a: &str| {
        db.query_row(include_str!("../src/budget-usage.sql"), [a], |r| {
            let limit: i64 = r.get(0)?;
            let used: i64 = r.get(2)?;
            let held: i64 = r.get(3)?;
            assert_eq!(r.get::<_, String>(1)?, month);
            Ok((limit, used, held, (limit - used - held).max(0)))
        })
        .optional()
        .unwrap()
    };
    reserve("first", "a", 60).unwrap();
    denied("a", 41);
    db.execute(
        "INSERT INTO settlements(request,actual) VALUES('first',40)",
        [],
    )
    .unwrap();
    reserve("second", "a", 60).unwrap();
    denied("a", 1);
    db.execute(
        "INSERT INTO settlements(request,actual) VALUES('second',0)",
        [],
    )
    .unwrap();
    reserve("third", "a", 60).unwrap();
    assert_eq!(snapshot("a"), Some((100, 40, 60, 0)));
    reserve("current", "old", 20).unwrap();
    denied("old", 1);
    assert_eq!(snapshot("old"), Some((100, 0, 100, 0)));
    db.execute(
        "UPDATE workspace_budgets SET limit_micro_gbp=0 WHERE agency='a'",
        [],
    )
    .unwrap();
    denied("a", 1);
    reserve("uncapped", "b", 1000).unwrap();
    assert_eq!(snapshot("b"), None);
}

#[test]
fn workspace_membership_and_session_selection() {
    let db = database();
    db.execute_batch("INSERT INTO wallets(agency) VALUES ('owner'), ('member'), ('other'), ('invitee'), ('team');
  INSERT INTO members(email,agency,salt,verifier) VALUES
    ('owner@example.test','owner','s','v'),
    ('member@example.test','member','s','v'),
    ('other@example.test','other','s','v'),
    ('new@example.test','invitee','s','v');
  INSERT INTO account_workspaces(agency,account,name) VALUES ('team','owner','Team');
  INSERT INTO sessions(digest,agency,expires) VALUES ('member-session','member',unixepoch()+600);").unwrap();
    let insert = "INSERT INTO workspace_members(workspace_agency,member_agency,role,added_by)
  VALUES ('team','member','admin','owner')";
    db.execute(insert, []).unwrap();
    assert_eq!(db.query_row("SELECT role FROM workspace_members WHERE workspace_agency='team' AND member_agency='member'",[],|r|r.get::<_,String>(0)).unwrap(),"admin");
    let rejects = |sql: &str, reason: &str| {
        assert!(
            db.execute(sql, [])
                .unwrap_err()
                .to_string()
                .contains(reason)
        )
    };
    rejects(
        "INSERT INTO workspace_members(workspace_agency,member_agency,role,added_by)
  VALUES ('team','other','owner','owner')",
        "CHECK",
    );
    rejects(insert, "UNIQUE");
    db.execute("INSERT INTO workspace_invitations(token_digest,workspace_agency,email,role,invited_by,expires_at)
  VALUES ('token-1','team','new@example.test','member','owner',unixepoch()+3600)",[]).unwrap();
    rejects("INSERT INTO workspace_invitations(token_digest,workspace_agency,email,role,invited_by,expires_at)
  VALUES ('token-2','team','new@example.test','billing','owner',unixepoch()+3600)","UNIQUE");
    rejects("INSERT INTO workspace_invitations(token_digest,workspace_agency,email,role,invited_by,expires_at)
  VALUES ('token-3','team','bad@example.test','owner','owner',unixepoch()+3600)","CHECK");
    let accept = |email: &str| {
        db.execute(
            "INSERT INTO workspace_members(workspace_agency,member_agency,role,added_by)
  SELECT workspace_agency,?,role,invited_by FROM workspace_invitations
  WHERE token_digest=? AND email=? AND accepted_at IS NULL AND expires_at>unixepoch()",
            ["invitee", "token-1", email],
        )
        .unwrap();
        db.execute(
            "UPDATE workspace_invitations SET accepted_at=unixepoch()
  WHERE token_digest=? AND accepted_at IS NULL AND expires_at>unixepoch() AND changes()=1",
            ["token-1"],
        )
        .unwrap()
    };
    assert_eq!(accept("wrong@example.test"), 0);
    assert_eq!(
        db.query_row(
            "SELECT COUNT(*) AS count FROM workspace_members WHERE member_agency='invitee'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
    assert_eq!(accept("new@example.test"), 1);
    assert_eq!(accept("new@example.test"), 0);
    assert_eq!(db.query_row("SELECT role FROM workspace_members WHERE workspace_agency='team' AND member_agency='invitee'",[],|r|r.get::<_,String>(0)).unwrap(),"member");
    db.execute(
        "INSERT INTO workspace_selection(session,agency) VALUES ('member-session','team')",
        [],
    )
    .unwrap();
    let role = |r: &rusqlite::Row<'_>| -> rusqlite::Result<(String, String)> {
        Ok((r.get(0)?, r.get(1)?))
    };
    let selected = db
        .query_row(
            "SELECT s.agency,wm.role FROM workspace_selection s
  JOIN sessions session ON session.digest=s.session
  JOIN workspace_members wm ON wm.workspace_agency=s.agency AND wm.member_agency=session.agency
  WHERE s.session=?",
            ["member-session"],
            role,
        )
        .unwrap();
    assert_eq!(selected, ("team".into(), "admin".into()));
    let visible = db
        .prepare(
            "WITH visible AS (
  SELECT agency,'Default Workspace' name,email,'owner' role FROM members WHERE agency=?
  UNION ALL SELECT agency,name,NULL,'owner' FROM account_workspaces WHERE account=?
  UNION ALL SELECT wm.workspace_agency,COALESCE(w.name,owner.email,'Workspace'),member.email,wm.role
    FROM workspace_members wm JOIN members member ON member.agency=wm.member_agency
    LEFT JOIN account_workspaces w ON w.agency=wm.workspace_agency
    LEFT JOIN members owner ON owner.agency=wm.workspace_agency WHERE wm.member_agency=?
) SELECT agency,role FROM visible WHERE agency=?",
        )
        .unwrap()
        .query_map(["member", "member", "member", "team"], role)
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap();
    assert_eq!(visible, [selected]);
    db.execute(
        "DELETE FROM workspace_members WHERE workspace_agency='team' AND member_agency='member'",
        [],
    )
    .unwrap();
    assert_eq!(
        db.query_row(
            "SELECT COUNT(*) FROM workspace_selection WHERE session='member-session'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
}
