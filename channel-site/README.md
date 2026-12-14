# Public catalogue

Run these commands from the repository root. Each importer reads local
OpenRouter JSON responses with a top-level data field and writes a SQL file.
Apply the models import before the metrics import. Both replace stale rows,
so check the source snapshot and review the generated SQL before use.

```sh
cargo run --locked --manifest-path channel-tools/Cargo.toml --bin catalogue -- models.json models.sql
cargo run --locked --manifest-path channel-tools/Cargo.toml --bin catalogue -- models.json metrics.json metrics.sql
cargo test --locked --manifest-path channel-site/Cargo.toml
```

The scheduled Worker refreshes metrics daily. It requires matching IDs for
at least 90% of the local catalogue and at least one usable observation for
each of usage, latency and throughput. The timestamp guard prevents an older
scheduled batch from overwriting newer measurements. Public model details
and policy directories use the upstream URLs in `src/edge.rs` and
`src/detail.rs`. Replace the example app origin and configure your own D1
binding in `wrangler.site.json` before deployment.
