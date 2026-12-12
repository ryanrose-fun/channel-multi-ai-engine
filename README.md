# Channel

Channel is a multi-model API gateway project. It aims to give
applications one API surface for model discovery, provider routing, compatible
inference endpoints, tools, usage records and workspace controls.

## What is in this repository

- A JavaScript gateway and Cloudflare Workers configuration using D1 and R2
  bindings.
- A growing set of API and workflow scenario scripts in the repository root.
- Static API and developer documentation in `cloudflare-public/docs/`.
- An experimental Rust Worker in `rust-gateway/`. It is a partial preview,
  not a feature-complete replacement for the JavaScript gateway.

The feature list is aspirational in places. Read the docs and tests for the
current contract; a route or page existing does not mean the feature is
production-ready.

## Local development

For a local preview with Node.js 24 and SQLite, run `node app/server.mjs`
from the project root and open http://127.0.0.1:8789. The preview stores
its database in `.channel-local/`. Leave provider credentials unset for offline use.

The JavaScript Worker uses Cloudflare Workers APIs and D1. Install Node.js and
the Wrangler CLI, set up a local D1 database, then run Wrangler against
`wrangler.gateway.json`. Replace the example database and bucket names/IDs with
your own local resources before starting. Never commit account IDs, API tokens,
`.dev.vars`, `.env` files or real customer data.

```powershell
npm install
npx wrangler dev --config wrangler.gateway.json
```

The root `test-*.mjs` and `workflow-*.mjs` files are scenario scripts. Inspect
each script's setup before running it; some expect a local service and fixture
environment. The Rust preview has separate setup and coverage notes in
[`rust-gateway/README.md`](rust-gateway/README.md).

## Documentation

The published documentation source is in `cloudflare-public/docs/`. The
`build-docs-text.mjs` and `build-docs-index.mjs` scripts rebuild the text and
section indexes from those pages.

## Third-party notices

See the notices for [dashboard fonts](dashboard/fonts/LICENSES.txt),
[checkout](dashboard/revolut-checkout.LICENSE),
[site fonts](cloudflare-public/stages/vendor/google-fonts/LICENSES.txt)
and [provider logos](cloudflare-public/model-logos/LICENSE.txt).

## Licence

Channel is available under the [Apache License 2.0](LICENSE).
Bundled third-party components retain their respective licences.
