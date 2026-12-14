# Channel

Channel is a multi-model API gateway project. It aims to give
applications one API surface for model discovery, provider routing, compatible
inference endpoints, tools, usage records and workspace controls.

## What is in this repository

- A Rust gateway in `rust-gateway/` and Cloudflare Workers configuration using D1 and R2
  bindings.
- Rust API and workflow scenarios in `rust-gateway/tests/`.
- Static API and developer documentation in `cloudflare-public/docs/`.
- A Rust public catalogue Worker in `channel-site/`. The site build uses
  `worker-build` and the browser WebAssembly toolchain described below.
- A Rust workspace dashboard and public site client compiled to WebAssembly.
- A Rust test adapter in `channel-fixtures/` that runs the compiled gateway in
  Miniflare with disposable databases and simulated providers.

The browser and Worker builds generate JavaScript bindings for WebAssembly.
Node hosts the local Worker tests. HTML, CSS, graphics shaders and SQL
migrations remain in their native formats. The documentation includes code
samples for developers using other languages.

The feature list is aspirational in places. Read the docs and tests for the
current contract; a route or page existing does not mean the feature is
production-ready.

## Local development

For the Rust and SQLite preview, install the WebAssembly prerequisites below,
then run these commands from the project root.

```sh
cargo run --locked --manifest-path channel-tools/Cargo.toml --bin site -- --dashboard
cargo test --locked --manifest-path app/Cargo.toml
cargo run --locked --manifest-path app/Cargo.toml
```

Open http://127.0.0.1:8789. The preview reuses `.channel-local/preview.sqlite`.
Append `-- --temporary` to run with an in-memory database instead. The demo
uses simulated credits. Leave provider credentials unset for offline use.
Tests use a local provider fixture. The optional `-- --openai-pilot` flag
reads a credential from standard input, fetches a live exchange rate, makes
a billable OpenAI request and writes `openai-pilot-statement.json`.

The Rust Worker uses Cloudflare Workers APIs and D1. Install the Rust WebAssembly prerequisites, worker-build, Node.js and
the Wrangler CLI, set up a local D1 database, then run Wrangler against
`wrangler.gateway.json`. Replace the example database and bucket names/IDs with
your own local resources before starting. Never commit account IDs, API tokens,
`.dev.vars`, `.env` files or real customer data.

```powershell
npm install
npx wrangler dev --config wrangler.gateway.json
```

Run `npm run bench` for five bursts of 40 concurrent reservations against a
local D1 database. The benchmark uses a separate build with the `ledger-bench`
feature. Keep that feature off for production builds.

For offline gateway checks, see the build commands and coverage notes in
[`rust-gateway/README.md`](rust-gateway/README.md).
Run both the native Rust tests and the Worker workflows. The native test run
skips workflows that require the built Worker and Miniflare.

## Public release checks

Set `CHANNEL_SITE_ORIGIN` and `CHANNEL_APP_ORIGIN` to the HTTPS origins of
your site and gateway. Run the following command to check the published guides,
model catalogue, privacy filters and preview authentication.

```sh
cargo run --locked --manifest-path app/Cargo.toml --bin check-public-release
```

Setting `CHANNEL_API_KEY` adds a routing preview and checks every price estimate.
The checker sends the key only to the configured gateway preview and refuses
redirects. It makes no inference requests. The `public_release_contract`
integration test runs all eight checks locally using fixture data.

## Documentation

To test the Python examples with the real OpenAI SDK, install the SDK in
your Python environment and run
`cargo test --locked --manifest-path app/Cargo.toml --test docs_sdk -- --ignored`.
Set `PYTHON` if the interpreter is not on PATH as `python`. The Rust test uses
a loopback server and synthetic credentials for streaming, interrupted responses,
connection loss and embedding batches.

The guides live in `cloudflare-public/docs/`. The Rust index generator and
browser client share the seven quickstart examples in `guide-samples.json`.
Install Rust, the WebAssembly target and the matching wasm-bindgen CLI.
Run these commands from the repository root before serving the site.

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130 --locked
cargo run --locked --manifest-path channel-tools/Cargo.toml --bin docs
cargo run --locked --manifest-path channel-tools/Cargo.toml --bin site
```

The first build command regenerates both text indexes and publishes the
five non-Rust language samples shown in the client SDK guide as downloads.
Append `-- --check` after generating the files to verify them without writing.
The site command also generates those downloads and builds the homepage,
catalogue, pricing and documentation controls from `channel-web` and generates WebAssembly
and its JavaScript loader in `cloudflare-public/wasm/`. Include this directory
when publishing. Serve the site over HTTP with the `application/wasm` MIME
type. Set `WASM_BINDGEN` to the CLI executable if it is outside PATH.

Run `cargo test --locked --manifest-path app/Cargo.toml --test downloads`
to verify the four Rust downloads with local fixtures. The chat, stock and
document examples submit billable requests when pointed at a live gateway.

Build the account dashboard separately with
`cargo run --locked --manifest-path channel-tools/Cargo.toml --bin site -- --dashboard`.
This compiles `channel-dashboard` into `dashboard/wasm/` for the onboarding
demo and workspace. Include the generated directory when serving dashboard assets.
Run `cargo test --locked --manifest-path channel-dashboard/Cargo.toml` for
the dashboard unit tests. The checkout popup loads the merchant SDK on demand.

The current homepage uses the fibre animation. For a page using the
alternative interactive globe, set `CHANNEL_WEB_GLOBE=1` in the build
environment before running the site command. Include a sized canvas with
ID `earth` and a focusable control with ID `orbit` in the globe container.
Load `/wasm/channel.js` as a module. The globe supports pointer drag, arrow
keys and Home to reset. It uses WebGL with a Canvas 2D fallback. Land samples
in `channel-web/src/globe/land.csv` are derived from public domain Natural
Earth data. Run `cargo test --manifest-path channel-web/Cargo.toml --all-features`
to include its mesh, projection and motion tests.

## Third-party notices

See the notices for [dashboard fonts](dashboard/fonts/LICENSES.txt),
[checkout](dashboard/revolut-checkout.LICENSE),
[site fonts](cloudflare-public/stages/vendor/google-fonts/LICENSES.txt)
and [provider logos](cloudflare-public/model-logos/LICENSE.txt).

## Licence

Channel is available under the [Apache License 2.0](LICENSE).
Bundled third-party components retain their respective licences.
