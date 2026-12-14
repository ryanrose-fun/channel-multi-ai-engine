# Channel Rust gateway preview

The root `wrangler.gateway.json` builds this Worker and the Rust dashboard.
The separate `wrangler.toml` in this folder is for local API development.
Configure your own bindings and secrets before deployment. Login and signup
share a ten-attempt window per minute in D1. The root configuration also
checks the Cloudflare AUTH_LIMIT binding before writing to D1.

## Current route coverage

Model lists default to text outputs. Use `output_modalities=all` to include embeddings. Filter by provider, author, modality, endpoint, supported parameters, hosted tools, response format, token limits or prices in USD per million tokens. For example, `/v1/models?strict=true&max_price=1&supported_parameters=tools&sort=pricing-low-to-high` rejects unknown filters and orders matching models by combined prompt and completion price. Counts apply the same filters before pagination.

The optional `gemini-3.5-flash-lite` route requires `GEMINI_FLASH_LITE_35_ENABLED=true` in addition to live provider access and the Gemini secret. Its price is configured separately from Gemini 3.1.

For optional Google or GitHub sign-in, set `CHANNEL_APP_ORIGIN` to the public HTTPS origin without a trailing slash. Register the corresponding callback at `/auth/oauth/google/callback` or `/auth/oauth/github/callback`. Configure the provider's `GOOGLE_CLIENT_ID` and `GOOGLE_CLIENT_SECRET` or `GITHUB_CLIENT_ID` and `GITHUB_CLIENT_SECRET` as Worker secrets. The default origin is the placeholder `https://app.example.com`. Existing members must sign in before linking a new identity.

| Route | Current behaviour | Evidence |
|---|---|---|
| GET /auth/providers and /auth/oauth/{provider}/{start,callback} | Google and GitHub sign-in, PKCE, verified email checks, account linking and session issuance | Local Worker with simulated OAuth providers |
| `POST /auth/signup`, `/auth/login`, `/auth/logout` | Creates accounts and signs in with the existing PBKDF2-SHA256 password-verifier format via Worker Web Crypto; sessions use the existing seven-day `__Host-channel` Secure/HttpOnly/SameSite=Lax cookie. Signup and login use a D1-backed 10-attempt/minute fixed window keyed by a SHA-256 digest of the Cloudflare edge IP. | Rust password-hash test vector, credential validation tests, and SQLite rate-limit migration smoke test. Worker HTTP and frozen auth acceptance still required. |
| `GET /v1/tools` | Lists the deterministic hosted datetime tool | Rust unit test |
| `GET /v1/tools/datetime` | Returns the same tool definition | Rust unit test |
| Hosted datetime on Chat Completions, Messages and Responses | Send `{"type":"openrouter:datetime","parameters":{"timezone":"Asia/Kathmandu"}}` as the only tool without streaming. The default timezone is UTC. Preview reports the maximum number of model calls. | Local Worker tests with simulated providers and D1 |
| `GET /v1/openapi.json` | Returns an OpenAPI 3.1 preview contract for documented Rust preview paths, including membership and invitation routes; omits unimplemented route families; `POST` returns 405 | Rust unit check covers the updated contract; the last local Wrangler check covered the earlier 22-path document; full S1 fixture and breaking-change validation still required |
| GET /v1/models, /v1/providers, /v1/routers, /v1/models/count | Configured direct routes. The /user variants apply key and workspace restrictions for bearer keys and workspace restrictions for account sessions. | Local policy and Worker tests |
| GET /v1/model/{provider}/{model}, /v1/models/{model}/endpoints, /v1/embeddings/models and /v1/endpoints/zdr | Qualified model details, capabilities, prices and supported endpoints | Native and Worker tests |
| POST /v1/chat/completions | Fixture mode or direct chat requests to configured providers | Live requests unverified |
| POST /v1/extractions | Client-key requests with strict object schemas. Invalid provider output returns HTTP 502 with a receipt and retry disabled. | Native schema tests and local Worker billing checks |
| POST /v1/messages and /v1/responses | Text, inline images, system instructions, client function calls, stateless replay and usage. Responses supports streaming and text formatting. Messages accepts x-api-key and requires non-streaming mode. | Native and local Worker HTTP |
| /v1/presets | Management keys can create, inspect, delete, list revisions and restore routing presets. Chat requests accept a preset or an @preset/slug model. | Local Worker HTTP |
| GET /v1/rankings | Authenticated seven-day catalogue snapshot. No tenant usage. | Local Worker HTTP |
| /v1/batches | Scoped submission with idempotency keys, listing, status, cancellation and result availability. No execution worker. | Local Worker HTTP |
| /v1/files | Workspace UTF-8 text upload, listing, download and deletion | Local Worker HTTP |
| /v1/hosting | Workspace GGUF model storage with 8 MiB multipart uploads, listing, completion and deletion. Each workspace can store up to 16 files totalling 32 GiB with a 16 GiB limit per file. | Local D1 and R2 tests including out-of-order upload and byte comparison |
| /v1/containers | Expiring records and text artifacts. No code execution. | Local Worker HTTP |
| /v1/private-endpoints and /v1/broadcasts/destinations | Registration, listing, inspection, enable flag and deletion. No private routing or webhook delivery. | Local Worker HTTP |
| GET and POST /v1/clients | List clients or create a client with a new key | Worker compile check |
| GET /v1/activity and /v1/statement | Grouped usage and monthly statements in JSON or CSV | SQLite statement tests |
| GET /v1/credits | Workspace balances | Worker compile check |
| GET /v1/logs, /v1/transactions and /v1/generation | Cursor-paginated workspace logs, recent top-ups and receipts scoped to the requesting workspace or client | Local Worker tests with repeated provider IDs |
| /v1/account/privacy and /v1/security/ips | Account session privacy settings and workspace IP allowlists | Local Worker tests |
| /v1/guardrails/workspace, /v1/guardrails/providers and /v1/guardrails/keys/{digest} | Manage provider and model restrictions, zero data retention requirements and tool support | Local Worker tests and SQLite routing tests |
| GET and POST /v1/support | Read and record workspace tickets | Worker compile check |
| `GET /v1/key` | Validates bearer-key shape, hashes the key, checks D1 ownership and expiry, applies workspace IP allowlists, updates `last_seen`, and returns the existing key-scope shape | Focused local HTTP checks; full frozen K2 acceptance still required |
| `GET /v1/keys` | Lists client keys and their cap/expiry/disabled metadata for an active workspace management key; rejects disabled management keys with 401 and `Cache-Control: no-store`; validates a single safe offset | Focused local HTTP checks; full frozen K2 acceptance still required |
| `POST /v1/keys` | Creates a client key for an existing workspace client, stores an optional lifetime cap (omitted/null means uncapped), accepts either `days` or canonical future UTC `expires_at`, and returns the secret once | Focused local HTTP checks; full frozen K1/K2 acceptance still required |
| `GET /v1/keys/{id}` | Reads a workspace-owned client key including `limit_micro_gbp` | Focused local HTTP checks; full frozen K1/K2 acceptance still required |
| POST /v1/checkout | Create a GBP merchant order for £20–£1,000 of credit and return the hosted checkout link. | Simulated merchant HTTP |
| GET /v1/checkout?order={id} | Verify the merchant order and apply a completed payment once. | Concurrent confirmation and mismatch tests |
| GET and POST /v1/auto-topup | Set up and confirm a merchant-authorised card, configure a threshold or disable automatic payment. | Local scheduled event tests |
| `/v1/account/workspaces`, `/v1/account/workspaces/{id}` | Session-cookie-only list/detail/create/rename/select/reset; joined members see only assigned workspaces with their role; summaries include key count and settled spend; default workspace is fixed; duplicate names return 409 | Workspace lifecycle previously passed local Wrangler checks; member access currently has Rust unit and SQLite migration checks, not Worker HTTP verification |
| `/v1/account/workspaces/{id}/members`, `/members/{member_agency}`, `/invitations`, `/v1/account/invitations` and `/invitations/{token}/accept` | Account-session-only member list, owner/admin role update and removal, and invitation issue/list/accept. Invitations expire after seven days, bind to the normalized account email, and use a single-use token. Roles are admin/member/billing. This preview returns the token for manual delivery and sends no email. Removing a member clears their workspace selection. | Rust unit and SQLite migration smoke checks; Worker HTTP and frozen W1 acceptance still required |
| `/v1/account/workspaces/{id}/budget` | Session-cookie-only GET/PATCH. A per-workspace cap is stored in GBP millionths for a UTC calendar month; `null` clears it. The reservation trigger checks settled actuals in the current month and all outstanding holds (including prior-month holds), plus the candidate hold, before dispatch. GET reports cap, used, held, remaining and month, or `budget:null`. Members may read; owners/admins/billing may change it. | Rust validation/unit checks and SQLite migration smoke test; local Wrangler HTTP and frozen W1 acceptance still required |
| `/v1/workspace/external-users` | Workspace management-key or authenticated account-session list/create/read/rename/delete backed by migration 0020; validates IDs/names, maps duplicate workspace IDs to 409, and scopes every record operation by agency | Local Wrangler HTTP checks plus Rust unit tests; frozen W1 HTTP acceptance remains required |
| `POST /v1/auth/keys` and `/v1/auth/keys/exchange` | Workspace-management-key S256 PKCE code issue and one-time exchange to a client key; five-minute expiry, exact redirect match, RFC 7636 verifier validation and `Cache-Control: no-store` | Local Wrangler HTTP checks covered wrong verifier, key scope, replay denial and eight-way replay race; frozen Rust A1 acceptance remains required |
| `/scim/v2/Users` | Workspace-management-key SCIM User list/create/read/active PATCH/delete; workspace-scoped, duplicate username 409 | Local Wrangler HTTP checks covered create/read, isolation, duplicate, status change and delete; frozen Rust A2 acceptance remains required |

W1 is partial: Rust has workspace creation/switching, workspace-scoped external-user
CRUD, monthly budget enforcement, and member lifecycle through email-bound,
single-use invitations and role-aware removal. Role gates are owner/admin for
membership and external-user writes, owner/admin/billing for budgets and
checkout, and read-only for ordinary members. The budget and membership SQLite
migration smoke tests are not Worker HTTP evidence. Passing unit or migration
checks alone does not establish full W1 coverage. The local Worker suite
checks workspace isolation, renaming and inherited privacy restrictions.
Full invitation, removal and budget workflows still require end-to-end review.

A1 and A2 are also partial. The Rust PKCE and SCIM routes passed focused local
HTTP checks, but no frozen Rust acceptance is claimed. PKCE does not implement
general OAuth grants, signing keys or workload identity. SCIM records do not
provision members, connect SSO or map groups to roles.

The key creation route uses a cryptographically random secret. Migration 0017's D1 trigger enforces caps before the existing wallet hold trigger moves funds. A fixture-only HTTP inference route exercises these hooks but makes no provider call; it is disabled unless `CHANNEL_FIXTURE_MODE=enabled` and only accepts `channel/test-fixture`. The live provider path is separate from fixture mode. Key creation accepts `client`, `limit_micro_gbp`, and either `days` or canonical future UTC `expires_at` (not both). `PATCH /v1/keys/{id}` accepts relative `days` or an absolute canonical future UTC `expires_at` within 365 days; `expires_at:null` clears expiry, and supplying both expiry fields returns 400. `POST` updates continue to accept `days`; expiry can also be changed with a boolean `disabled`. Disabled keys are rejected during Rust key introspection. Focused local HTTP checks verified absolute save/read-back, clearing, invalid/conflicting values, relative expiry and disable-only behavior. K1/K2 are not yet production/end-to-end package passes.

## Billing

The local Worker has no merchant credentials. The tests intercept all merchant requests.
Use a separate isolated deployment with REVOLUT_MODE=sandbox for sandbox testing.
Keep REVOLUT_SECRET outside the repository. Never combine sandbox funds with
provider credentials. A merchant secret without sandbox mode permits real payments.

The ten-minute schedule checks pending orders, claims eligible top-ups and
releases uncertain inference holds after ten minutes. Inspect any payment marked
for review before retrying. The live merchant integration remains unverified.

A route must pass the
existing frozen acceptance scenario at the HTTP boundary before it is considered
migrated. Passing Rust unit tests alone does not count as a backlog package pass.

## Offline Worker integration tests

Run `worker-build --release` from `rust-gateway`. From the repository root,
run `npm install` for the pinned Miniflare version or set `CHANNEL_MINIFLARE`
to its absolute module directory. Install the wasm32-unknown-unknown target
and wasm-bindgen-cli 0.2.130 as described in the root README. Run
`npm run fixtures:build` to compile the Rust adapter in `channel-fixtures`.
The generated Node bindings in `channel-fixtures/dist` load Miniflare.
The harness creates
a disposable D1 database, applies the migrations and intercepts outbound requests.
It uses synthetic keys and provider responses. No live credentials are needed.
With the same build and Miniflare installation, run the Rust HTTP workflows
from the repository root with
`cargo test --manifest-path rust-gateway/Cargo.toml --test workflows -- --ignored`.
These require the compiled Worker so Cargo skips them during native-only runs.

## Routing

Use an ordered models array, a qualified model ID or channel/auto. The router
applies provider preferences, price ceilings, workspace restrictions and key
policy before dispatch. Use POST /v1/routing/preview, /v1/messages/preview,
 /v1/responses/preview or /v1/embeddings/preview to inspect a request without
calling a provider or reserving funds. Workspace management keys can set
defaults and lock automatic routing rules at /v1/routing/settings.

Set X-Channel-Metadata to enabled to request decision details. Each inference
uses one reservation for the largest eligible hold. Explicitly retryable
rejections can move to the next candidate. Ambiguous errors stop dispatch
and leave the reservation pending for reconciliation.

## Direct chat and embeddings preview

POST `/v1/embeddings` accepts `text-embedding-3-small`, one to 64 text inputs
(up to 32,768 bytes total), one to 1,536 dimensions and float or base64 output.
It reserves 2,000 micro-GBP per request. Regional and zero-retention requests
are rejected because this route uses a global endpoint.

Live requests are off by default. Set CHANNEL_LIVE_PROVIDERS=enabled and supply a Worker secret for the chosen route. The secret names are OPENAI_API_KEY, ANTHROPIC_API_KEY, GEMINI_API_KEY, DEEPSEEK_API_KEY, MISTRAL_API_KEY, MOONSHOT_API_KEY, DASHSCOPE_API_KEY and AWS_BEARER_TOKEN_BEDROCK. Keep secrets outside source control. Verify provider availability and rates in src/provider.rs before use.

Send a client bearer key, a model ID from /v1/models/user and alternating text messages. The direct path accepts up to 256 output tokens. It fetches USD exchange rates and reserves workspace credit. A request with uncertain billing leaves a pending hold for manual review. OpenAI, Anthropic and Google text routes support server-sent events on Chat Completions and Responses. Use `stream: true` and optionally set `stream_options.include_usage` to false on Chat Completions to omit the final usage field. Closing the client connection leaves accounting active. Incomplete provider streams retain their hold. Chat Completions supports client tool definitions and tool result history on OpenAI and Anthropic routes. The gateway validates call IDs before dispatch. Supported routes also accept inline image inputs, sampling options and response formats. Context compression preserves tool exchanges.

## Checks

From the repository root, build the adapter and Worker and run both test
suites. These commands use local D1 and R2 fixtures
and simulated upstream providers.

```powershell
npm install
npm run fixtures:build
cd rust-gateway
cargo test --locked
worker-build --dev
cargo test --locked --test workflows -- --ignored
```

If Miniflare is already installed and npm is unavailable, set
`CHANNEL_MINIFLARE` to its absolute module directory. Replace the two npm
commands above with the following commands from the repository root.

```powershell
cd channel-fixtures
cargo build --locked --target wasm32-unknown-unknown
wasm-bindgen --target nodejs --out-dir dist target/wasm32-unknown-unknown/debug/channel_fixtures.wasm
cd ..
```

The dashboard fallback drill uses a signed-in owner session and a client key
from the same account. With `X-Channel-Fallback-Test: openai-429`, the first
OpenAI call is simulated. The second Google call is billable on a live gateway.

Run these from this directory:

```powershell
cargo fmt --check
cargo test --offline
cargo check --target wasm32-unknown-unknown --offline
```

For a local Worker session, install `worker-build` and Wrangler, then use:

```powershell
wrangler dev --local --config wrangler.toml
```

Wrangler uses the local D1 binding and the repository migrations. Do not use
`wrangler deploy` from this preview configuration. Production requires a
separate reviewed deployment configuration and independent release approval.
