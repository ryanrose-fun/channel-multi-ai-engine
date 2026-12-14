use super::*;
#[test]
fn metrics() {
    let ids = HashSet::from(["a".into(), "b".into(), "c".into()]);
    let d = json!({"models":[{"slug":"a","endpoint":{"id":2},"permaslug":"x"},{"slug":"b","permaslug":"x","output_modalities":["video"]},{"slug":"c","permaslug":"x","output_modalities":["transcription"]},{"slug":"c"}],"analytics":{"x":{"total_prompt_tokens":4,"total_completion_tokens":1,"video_output_seconds":7200,"stt_transcript_characters":53}},"endpoint_perf":{"2":{"p50_latency":0,"p50_throughput":4}}});
    let rows = snapshot(&ids, &d, "today", true).unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0][1], 5.);
    assert_eq!(rows[1][1], 2.);
    assert_eq!(rows[2][1], 53.);
    let mut more = ids;
    more.insert("d".into());
    assert!(snapshot(&more, &d, "today", true).is_err());
    let db = rusqlite::Connection::open_in_memory().unwrap();
    db.execute_batch(include_str!("../../migrations/0004_openrouter_models.sql"))
        .unwrap();
    db.execute_batch(include_str!(
        "../../migrations/0005_openrouter_model_metrics.sql"
    ))
    .unwrap();
    for id in ["a", "b", "c"] {
        db.execute(
            "INSERT INTO openrouter_models VALUES (?1,?1,NULL,'{}','today')",
            [id],
        )
        .unwrap();
    }
    db.execute(UPSERT, [json!(rows).to_string()]).unwrap();
    db.execute(
        UPSERT,
        [json!([["a", 77, "tokens", 0, 0, "before"]]).to_string()],
    )
    .unwrap();
    assert_eq!(
        db.query_row(include_str!("list.sql"), [], |r| r.get::<_, f64>(1))
            .unwrap(),
        5.
    );
    assert_eq!(db.execute(PRUNE, ["today"]).unwrap(), 0);
}
#[test]
fn stats() {
    let m = json!({"canonical_slug":"a/b:default"});
    let url = |s| {
        detail::stats(s, "a/b:free", &m, "invalid")
            .unwrap()
            .to_string()
    };
    assert!(url("pricing").ends_with("permaslug=a%2Fb&variant=free&shape=chart&range=3m"));
    assert!(url("toolErrors").ends_with("permaslug=a%2Fb&timeRange=1w"));
    assert_eq!(
        detail::project(
            "providers",
            &json!([{"id":1,"provider_name":"test","private":true}])
        ),
        Some(json!([{"id":1,"name":"test"}]))
    );
    assert!(detail::project("throughput", &json!({})).is_none());
}
