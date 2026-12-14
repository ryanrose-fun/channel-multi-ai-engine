#![recursion_limit = "256"]

#[cfg(target_arch = "wasm32")]
mod batches;
#[cfg(target_arch = "wasm32")]
mod billing;
#[cfg(any(test, target_arch = "wasm32"))]
mod catalogue;
mod chat;
pub mod compat;
pub mod conversation;
#[cfg(target_arch = "wasm32")]
mod datetime;
#[cfg(target_arch = "wasm32")]
mod destinations;
pub mod embeddings;
#[cfg(any(test, target_arch = "wasm32"))]
mod extraction;
#[cfg(target_arch = "wasm32")]
mod files;
#[cfg(target_arch = "wasm32")]
mod history;
#[cfg(target_arch = "wasm32")]
mod hosting;
#[cfg(target_arch = "wasm32")]
mod oauth;
#[cfg(target_arch = "wasm32")]
mod policy;
#[cfg(target_arch = "wasm32")]
mod presets;
pub mod provider;
pub mod routing;
#[cfg(target_arch = "wasm32")]
mod sse;
pub mod stream;

#[cfg(target_arch = "wasm32")]
mod exports;
#[cfg(target_arch = "wasm32")]
mod live;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

#[derive(Debug)]
struct ApiResponse {
    status: u16,
    body: Value,
    allow: Option<&'static str>,
}

fn hosted_tools(method: &str, path: &str) -> Option<ApiResponse> {
    if path != "/v1/tools" && !path.starts_with("/v1/tools/") {
        return None;
    }
    if method != "GET" {
        return Some(ApiResponse {
            status: 405,
            body: json!({"error": "Use GET"}),
            allow: Some("GET"),
        });
    }
    let clock = json!({
        "slug": "datetime",
        "type": "openrouter:datetime",
        "name": "Datetime",
        "description": "Read the current date and time in UTC or an IANA timezone.",
        "parameters": {
            "type": "object",
            "properties": {"timezone": {"type": "string", "default": "UTC"}},
            "additionalProperties": false
        },
        "endpoints": ["/v1/chat/completions", "/v1/responses", "/v1/messages"],
        "streaming": false,
        "standalone_only": true
    });
    let (status, body) = match path {
        "/v1/tools" => (200, json!({"data": [clock]})),
        "/v1/tools/datetime" => (200, json!({"data": clock})),
        _ => (404, json!({"error": "Unknown hosted tool"})),
    };
    Some(ApiResponse {
        status,
        body,
        allow: None,
    })
}

/// Base response before the Worker adds configured and permitted routes.
fn model_discovery_response(method: &str, path: &str) -> Option<ApiResponse> {
    let recognized = matches!(
        path,
        "/v1/models"
            | "/v1/models/user"
            | "/v1/models/count"
            | "/v1/providers"
            | "/v1/providers/user"
            | "/v1/routers"
            | "/v1/routers/user"
            | "/v1/embeddings/models"
            | "/v1/endpoints/zdr"
    ) || path.starts_with("/v1/models/")
        || path.starts_with("/v1/model/");
    if !recognized {
        return None;
    }
    if method != "GET" {
        return Some(ApiResponse {
            status: 405,
            body: json!({"error":"Use GET"}),
            allow: Some("GET"),
        });
    }
    let response = match path {
        "/v1/models" | "/v1/models/user" => ApiResponse {
            status: 200,
            body: json!({"object":"list","data":[]}),
            allow: None,
        },
        "/v1/models/count" => ApiResponse {
            status: 200,
            body: json!({"data":{"count":0}}),
            allow: None,
        },
        "/v1/providers" | "/v1/providers/user" => ApiResponse {
            status: 200,
            body: json!({"data":[]}),
            allow: None,
        },
        "/v1/routers" | "/v1/routers/user" => ApiResponse {
            status: 200,
            body: json!({"data":[{"id":"channel/auto","strategy":"price","supported_cost_tiers":["low"],"available":false,"models":[]}]}),
            allow: None,
        },
        _ => ApiResponse {
            status: 404,
            body: json!({"error":"Unknown model"}),
            allow: None,
        },
    };
    Some(response)
}

fn rust_openapi_document() -> Value {
    let api_json = json!({"content":{"application/json":{"schema":{"type":"object","additionalProperties":true}}}});
    let secured = json!([{"ChannelKey":[]}]);
    let workspace_secured = json!([{"ChannelKey":[]},{"ChannelSession":[]}]);
    let account_session_secured = json!([{"ChannelSession":[]}]);
    let key_path_parameter = json!([{"name":"id","in":"path","required":true,"schema":{"type":"string","pattern":"^[0-9a-f]{64}$"}}]);
    let list_keys_params = json!([{"name":"offset","in":"query","required":false,"schema":{"type":"integer","minimum":0,"maximum":9007199254740991_i64}}]);
    let key_usage_record = json!({"type":"object","required":["id","client","expires_at","last_seen","limit_micro_gbp","disabled","spent_micro_gbp","held_micro_gbp","settled_requests","pending_requests"],"properties":{"id":{"type":"string","pattern":"^[0-9a-f]{64}$"},"client":{"type":"string"},"expires_at":{"type":["integer","null"],"description":"Unix seconds; null means no expiry"},"last_seen":{"type":["integer","null"],"description":"Unix seconds; null means never used"},"limit_micro_gbp":{"$ref":"#/components/schemas/KeyCap"},"disabled":{"type":"integer","enum":[0,1]},"spent_micro_gbp":{"type":"integer","minimum":0,"description":"Lifetime settled charges in GBP millionths"},"held_micro_gbp":{"type":"integer","minimum":0,"description":"Current open reservation maximums in GBP millionths"},"settled_requests":{"type":"integer","minimum":0,"description":"Lifetime settled request count, including zero-cost settlements"},"pending_requests":{"type":"integer","minimum":0,"description":"Currently open reservation count"}}});
    let json_request = |required: &[&str], properties: Value| json!({"required":true,"content":{"application/json":{"schema":{"type":"object","required":required,"properties":properties,"additionalProperties":true}}}});
    let mut document = json!({
        "openapi":"3.1.0",
        "info":{
            "title":"Channel Rust Worker Preview API",
            "version":"0.1.0-preview",
            "description":"Preview-only contract for routes implemented by the Rust Worker. This is not the production API contract or full OpenRouter parity. Direct text chat requires CHANNEL_LIVE_PROVIDERS=enabled and a provider secret. Fixture chat requires CHANNEL_FIXTURE_MODE=enabled. Checkout is unavailable."
        },
        "servers":[{"url":"/","description":"Current origin; local Wrangler preview only"}],
        "security":[{"ChannelKey":[]}],
        "tags":[{"name":"Preview"},{"name":"Discovery"},{"name":"Keys"},{"name":"Fixture inference"},{"name":"SCIM records"},{"name":"Account workspaces"},{"name":"Account authentication"}],
        "components":{
            "securitySchemes":{"ChannelKey":{"type":"http","scheme":"bearer","bearerFormat":"Channel key"},"ChannelSession":{"type":"apiKey","in":"cookie","name":"__Host-channel"}},
            "schemas":{
                "Error":{"type":"object","required":["error"],"properties":{"error":{},"code":{"type":"string"}},"additionalProperties":true},
                "ModelList":{"type":"object","required":["object","data"],"properties":{"object":{"const":"list"},"data":{"type":"array","items":{"type":"object"}}}},
                "KeyCap":{"type":["integer","null"],"minimum":0,"maximum":9007199254740991_i64},
                "KeyUsageRecord":key_usage_record,
                "SCIMUser":{"type":"object","required":["schemas","id","userName","active","meta"],"properties":{"schemas":{"type":"array","items":{"type":"string"}},"id":{"type":"string"},"userName":{"type":"string"},"active":{"type":"boolean"},"meta":{"type":"object"}}}
            }
        },
        "paths":{
          "/v1/clients":{"get":{"summary":"List workspace clients","responses":{"200":{"description":"Client names"}}},"post":{"summary":"Create a client and issue its key","responses":{"201":{"description":"One-time client credential"}}}},
          "/v1/statement":{"get":{"summary":"Monthly client statement in JSON or CSV","responses":{"200":{"description":"Settlements and open holds"}}}},
          "/v1/activity":{"get":{"summary":"Grouped workspace activity in JSON or CSV","responses":{"200":{"description":"Usage and charges"}}}},
          "/v1/credits":{"get":{"summary":"Workspace credit balance","responses":{"200":{"description":"GBP balance and holds in millionths"}}}},
          "/v1/support":{"get":{"summary":"List tickets or read one by ID","responses":{"200":{"description":"Workspace tickets"}}},"post":{"summary":"Record a support request","responses":{"201":{"description":"Ticket ID"}}}},
            "/auth/signup":{"post":{"tags":["Account authentication"],"summary":"Create an account and sign in","security":[],"requestBody":json_request(&["email","password"],json!({"email":{"type":"string","format":"email","maxLength":254},"password":{"type":"string","minLength":12,"maxLength":256}})),"responses":{"200":{"description":"Account created; sets a seven-day HttpOnly session cookie","content":api_json},"400":{"description":"Invalid email or password"},"409":{"description":"Account already exists"},"429":{"description":"Authentication rate limit reached"},"503":{"description":"Secure randomness unavailable"}}}},
            "/auth/login":{"post":{"tags":["Account authentication"],"summary":"Sign in to an account","security":[],"requestBody":json_request(&["email","password"],json!({"email":{"type":"string","format":"email","maxLength":254},"password":{"type":"string","minLength":12,"maxLength":256}})),"responses":{"200":{"description":"Signed in; sets a seven-day HttpOnly session cookie","content":api_json},"400":{"description":"Invalid email or password"},"401":{"description":"Invalid email or password"},"429":{"description":"Authentication rate limit reached"},"503":{"description":"Secure randomness unavailable"}}}},
            "/auth/logout":{"post":{"tags":["Account authentication"],"summary":"End the current account session","security":[],"responses":{"200":{"description":"Session deleted and cookie cleared","content":api_json}}}},
            "/v1/openapi.json":{"get":{"tags":["Discovery"],"summary":"Read the Rust preview API contract","security":[],"responses":{"200":{"description":"OpenAPI 3.1 document","content":{"application/json":{"schema":{"type":"object"}}}},"405":{"description":"Use GET"}}}},
            "/v1/models":{"get":{"tags":["Discovery"],"summary":"List currently callable Rust preview models","description":"Returns an empty list until a real Rust provider adapter is configured. Imported catalogue records are not advertised as callable.","security":[],"responses":{"200":{"description":"OpenAI-style empty model list","content":{"application/json":{"schema":{"$ref":"#/components/schemas/ModelList"}}}},"405":{"description":"Use GET"}}}},
            "/v1/models/user":{"get":{"tags":["Discovery"],"summary":"List workspace-visible callable models","description":"Requires an active Channel key. Returns routes allowed by the workspace and key.","responses":{"200":{"description":"Configured scoped model list","content":{"application/json":{"schema":{"$ref":"#/components/schemas/ModelList"}}}},"401":{"description":"Missing or invalid Channel key"},"405":{"description":"Use GET"}}}},
            "/v1/models/count":{"get":{"tags":["Discovery"],"summary":"Count callable models","security":[],"responses":{"200":{"description":"Configured model count","content":api_json},"405":{"description":"Use GET"}}}},
            "/v1/providers":{"get":{"tags":["Discovery"],"summary":"List configured inference providers","description":"Lists providers configured for direct text chat.","security":[],"responses":{"200":{"description":"Configured provider list","content":api_json},"405":{"description":"Use GET"}}}},
            "/v1/providers/user":{"get":{"tags":["Discovery"],"summary":"List workspace-eligible inference providers","description":"Requires an active Channel key. Applies workspace and key rules.","responses":{"200":{"description":"Configured provider list","content":api_json},"401":{"description":"Missing or invalid Channel key"},"405":{"description":"Use GET"}}}},
            "/v1/routers":{"get":{"tags":["Discovery"],"summary":"List automatic routers","description":"Automatic routing is unavailable in this preview.","security":[],"responses":{"200":{"description":"Automatic router availability","content":api_json},"405":{"description":"Use GET"}}}},
            "/v1/routers/user":{"get":{"tags":["Discovery"],"summary":"List workspace-visible automatic routers","description":"Requires an active Channel key. The preview currently reports no eligible callable models.","security":secured,"responses":{"200":{"description":"Workspace router availability","content":api_json},"401":{"description":"Missing or invalid Channel key"},"405":{"description":"Use GET"}}}},
            "/v1/key":{"get":{"tags":["Keys"],"summary":"Inspect the presented key scope","security":secured,"responses":{"200":{"description":"Key identity and expiry","content":api_json},"401":{"description":"Missing, invalid, disabled or expired key"}}}},
            "/v1/keys":{"get":{"tags":["Keys"],"summary":"List workspace client keys","security":secured,"parameters":list_keys_params,"responses":{"200":{"description":"Workspace client key list","content":{"application/json":{"schema":{"type":"object","required":["data"],"properties":{"data":{"type":"array","items":{"$ref":"#/components/schemas/KeyUsageRecord"}}}}}}},"400":{"description":"Invalid offset"},"401":{"description":"Invalid workspace key"},"403":{"description":"Workspace management key required"}}},"post":{"tags":["Keys"],"summary":"Create a client key","security":secured,"requestBody":json_request(&["client"],json!({"client":{"type":"string","minLength":1},"days":{"type":"integer","minimum":1,"maximum":365},"expires_at":{"type":["string","null"],"format":"date-time"},"limit_micro_gbp":{"$ref":"#/components/schemas/KeyCap"}})),"responses":{"201":{"description":"Key created; bearer secret returned once","content":api_json},"400":{"description":"Invalid body, expiry or spend cap"},"401":{"description":"Invalid workspace key"},"403":{"description":"Workspace management key required"},"404":{"description":"Unknown client"}}}},
            "/v1/keys/{id}":{"parameters":key_path_parameter,"get":{"tags":["Keys"],"summary":"Read a workspace client key","description":"Key metadata includes cap and disabled state plus lifetime spent_micro_gbp, held_micro_gbp, settled_requests and pending_requests. Amounts use GBP millionths. Settled spend sums actual charges; holds sum unsettled reservation maximums. Counts include zero-cost settlements. Counters remain attached to the key across disable/re-enable and are workspace scoped.","security":secured,"responses":{"200":{"description":"Key metadata and usage summary","content":{"application/json":{"schema":{"type":"object","required":["data"],"properties":{"data":{"$ref":"#/components/schemas/KeyUsageRecord"}}}}}},"401":{"description":"Invalid workspace key"},"403":{"description":"Workspace management key required"},"404":{"description":"Unknown key"}}},"post":{"tags":["Keys"],"summary":"Set relative expiry","security":secured,"requestBody":json_request(&[],json!({"days":{"type":"integer","minimum":1,"maximum":365}})),"responses":{"200":{"description":"Key updated","content":api_json},"400":{"description":"Invalid update"},"401":{"description":"Invalid workspace key"},"403":{"description":"Workspace management key required"},"404":{"description":"Unknown or expired key"}}},"patch":{"tags":["Keys"],"summary":"Set relative or absolute expiry, clear expiry, or disable/re-enable a key","description":"For expiry, supply days or expires_at, never both. expires_at must be a canonical future UTC timestamp within 365 days; expires_at:null clears expiry. Omitting both expiry fields leaves expiry unchanged.","security":secured,"requestBody":json_request(&[],json!({"days":{"type":"integer","minimum":1,"maximum":365},"expires_at":{"type":["string","null"],"format":"date-time","pattern":"^\\\\d{4}-\\\\d{2}-\\\\d{2}T\\\\d{2}:\\\\d{2}:\\\\d{2}Z$"},"disabled":{"type":"boolean"}})),"responses":{"200":{"description":"Key updated; includes ok true","content":{"application/json":{"schema":{"type":"object","required":["ok"],"properties":{"ok":{"const":true}}}}}},"400":{"description":"Invalid update or conflicting/invalid expiry"},"401":{"description":"Invalid workspace key"},"403":{"description":"Workspace management key required"},"404":{"description":"Unknown or expired key"}}},"delete":{"tags":["Keys"],"summary":"Revoke a workspace client key","security":secured,"responses":{"200":{"description":"Key revoked","content":api_json},"401":{"description":"Invalid workspace key"},"403":{"description":"Workspace management key required"},"404":{"description":"Unknown key"}}}},
            "/v1/account/workspaces":{"get":{"tags":["Account workspaces"],"summary":"List workspaces for the signed-in account","description":"Requires only the __Host-channel session cookie; Authorization headers are rejected. Includes the default workspace and account workspaces, each with key count and settled spend.","security":account_session_secured,"responses":{"200":{"description":"Workspace list and selected agency","content":api_json},"401":{"description":"Sign in with your account"}}},"post":{"tags":["Account workspaces"],"summary":"Create a workspace or select/reset the active workspace","description":"Requires only the __Host-channel session cookie. Send {name} to atomically create a wallet and account workspace, or {agency} to select an owned workspace; selecting the account agency resets to the default workspace.","security":account_session_secured,"requestBody":{"required":true,"content":{"application/json":{"schema":{"oneOf":[{"type":"object","required":["name"],"properties":{"name":{"type":"string","maxLength":80}}},{"type":"object","required":["agency"],"properties":{"agency":{"type":"string"}}}]}}}},"responses":{"200":{"description":"Workspace selected/reset; body is {ok:true}","content":api_json},"201":{"description":"Workspace created; body is {agency}","content":api_json},"400":{"description":"Invalid workspace name or selection"},"401":{"description":"Sign in with your account"},"404":{"description":"Unknown workspace"},"409":{"description":"Workspace name already exists"}}}},
            "/v1/account/workspaces/{id}":{"parameters":[{"name":"id","in":"path","required":true,"schema":{"type":"string"}}],"get":{"tags":["Account workspaces"],"summary":"Read an owned workspace","security":account_session_secured,"responses":{"200":{"description":"Workspace summary including key count and settled spend","content":api_json},"401":{"description":"Sign in with your account"},"404":{"description":"Unknown workspace"}}},"patch":{"tags":["Account workspaces"],"summary":"Rename an owned workspace","description":"Only {name} is accepted. The default workspace has a fixed name.","security":account_session_secured,"requestBody":json_request(&["name"],json!({"name":{"type":"string","maxLength":80}})),"responses":{"200":{"description":"Workspace renamed; body includes agency and name","content":api_json},"400":{"description":"Invalid name or fixed default workspace"},"401":{"description":"Sign in with your account"},"404":{"description":"Unknown workspace"},"409":{"description":"Workspace name already exists"}}}},
            "/v1/messages":{"post":{"summary":"Non-streaming text messages","security":secured,"responses":{"200":{"description":"Text result with usage and receipt","content":api_json}}}},
            "/v1/responses":{"post":{"summary":"Non-streaming text responses","security":secured,"responses":{"200":{"description":"Text result with usage and receipt","content":api_json}}}},
            "/v1/files":{"get":{"summary":"GET Workspace text files","security":secured,"responses":{"200":{"description":"Success","content":api_json}}},"post":{"summary":"POST Workspace text files","security":secured,"responses":{"201":{"description":"Success","content":api_json}}}},
            "/v1/files/{id}":{"parameters":[{"name":"id","in":"path","required":true,"schema":{"type":"string"}}],"get":{"summary":"GET Workspace text file","security":secured,"responses":{"200":{"description":"Success","content":api_json}}},"delete":{"summary":"DELETE Workspace text file","security":secured,"responses":{"204":{"description":"Success"}}}},
            "/v1/containers":{"post":{"summary":"POST Register an isolated container without starting execution","security":secured,"responses":{"201":{"description":"Success","content":api_json}}}},
            "/v1/containers/{id}/files":{"parameters":[{"name":"id","in":"path","required":true,"schema":{"type":"string"}}],"post":{"summary":"POST Save container artifact","security":secured,"responses":{"201":{"description":"Success","content":api_json}}}},
            "/v1/containers/{id}/files/{artifact}":{"parameters":[{"name":"id","in":"path","required":true,"schema":{"type":"string"}},{"name":"artifact","in":"path","required":true,"schema":{"type":"string"}}],"get":{"summary":"GET Container artifact","security":secured,"responses":{"200":{"description":"Success","content":api_json}}},"delete":{"summary":"DELETE Container artifact","security":secured,"responses":{"200":{"description":"Success","content":api_json}}}},
            "/v1/private-endpoints":{"get":{"summary":"GET Private endpoint configuration only","security":secured,"responses":{"200":{"description":"Success","content":api_json}}},"post":{"summary":"POST Private endpoint configuration only","security":secured,"responses":{"201":{"description":"Success","content":api_json}}}},
            "/v1/private-endpoints/{id}":{"parameters":[{"name":"id","in":"path","required":true,"schema":{"type":"string"}}],"get":{"summary":"GET Private endpoint configuration only","security":secured,"responses":{"200":{"description":"Success","content":api_json}}},"patch":{"summary":"PATCH Private endpoint configuration only","security":secured,"responses":{"200":{"description":"Success","content":api_json}}},"delete":{"summary":"DELETE Private endpoint configuration only","security":secured,"responses":{"200":{"description":"Success","content":api_json}}}},
            "/v1/broadcasts/destinations":{"get":{"summary":"GET Broadcast configuration without delivery","security":secured,"responses":{"200":{"description":"Success","content":api_json}}},"post":{"summary":"POST Broadcast configuration without delivery","security":secured,"responses":{"201":{"description":"Success","content":api_json}}}},
            "/v1/broadcasts/destinations/{id}":{"parameters":[{"name":"id","in":"path","required":true,"schema":{"type":"string"}}],"get":{"summary":"GET Broadcast configuration without delivery","security":secured,"responses":{"200":{"description":"Success","content":api_json}}},"patch":{"summary":"PATCH Broadcast configuration without delivery","security":secured,"responses":{"200":{"description":"Success","content":api_json}}},"delete":{"summary":"DELETE Broadcast configuration without delivery","security":secured,"responses":{"200":{"description":"Success","content":api_json}}}},
            "/v1/batches":{"get":{"summary":"List scoped batches","security":secured,"responses":{"200":{"description":"Success","content":api_json}}},"post":{"summary":"Queue a batch with Idempotency-Key","security":secured,"responses":{"201":{"description":"Success","content":api_json}}}},
            "/v1/batches/{id}":{"parameters":[{"name":"id","in":"path","required":true,"schema":{"type":"string"}}],"get":{"summary":"Read a batch","security":secured,"responses":{"200":{"description":"Success","content":api_json}}}},
            "/v1/batches/{id}/cancel":{"parameters":[{"name":"id","in":"path","required":true,"schema":{"type":"string"}}],"post":{"summary":"Cancel a queued batch","security":secured,"responses":{"200":{"description":"Success","content":api_json}}}},
            "/v1/batches/{id}/results":{"parameters":[{"name":"id","in":"path","required":true,"schema":{"type":"string"}}],"get":{"summary":"Read result availability","security":secured,"responses":{"200":{"description":"Success","content":api_json}}}},
            "/v1/rankings":{"get":{"summary":"Weekly public catalogue rankings","security":secured,"responses":{"200":{"description":"Success","content":api_json}}}},
            "/v1/presets":{"get":{"summary":"Read workspace presets","security":secured,"responses":{"200":{"description":"Success","content":api_json}}},"post":{"summary":"Save a direct model preset","security":secured,"responses":{"200":{"description":"Success","content":api_json}}},"delete":{"summary":"Delete preset by slug","security":secured,"responses":{"200":{"description":"Success","content":api_json}}}},
            "/v1/presets/{slug}/revisions":{"parameters":[{"name":"slug","in":"path","required":true,"schema":{"type":"string"}}],"get":{"summary":"List saved revisions","security":secured,"responses":{"200":{"description":"Success","content":api_json}}}},
            "/v1/presets/{slug}/restore":{"parameters":[{"name":"slug","in":"path","required":true,"schema":{"type":"string"}}],"post":{"summary":"Restore a preset revision","security":secured,"responses":{"200":{"description":"Success","content":api_json}}}},
            "/v1/routing/settings":{"get":{"summary":"Read routing defaults","security":secured,"responses":{"200":{"description":"Settings and connected models"}}},"post":{"summary":"Save workspace defaults and automatic router rules","security":secured,"responses":{"200":{"description":"Saved settings"}}}},
            "/v1/routing/preview":{"post":{"summary":"Preview routing without reservation or dispatch","security":secured,"responses":{"200":{"description":"Plan and maximum hold","content":api_json}}}},
            "/v1/messages/preview":{"post":{"summary":"Preview messages without reservation or dispatch","security":secured,"responses":{"200":{"description":"Plan and maximum hold","content":api_json}}}},
            "/v1/responses/preview":{"post":{"summary":"Preview responses without reservation or dispatch","security":secured,"responses":{"200":{"description":"Plan and maximum hold","content":api_json}}}},
            "/v1/embeddings/preview":{"post":{"summary":"Preview embeddings without reservation or dispatch","security":secured,"responses":{"200":{"description":"Plan and maximum hold","content":api_json}}}},
            "/v1/embeddings":{"post":{"summary":"Embed one to 64 text inputs","security":secured,"responses":{"200":{"description":"Embedding vectors and receipt","content":api_json}}}},
            "/v1/chat/completions":{"post":{"tags":["Fixture inference"],"summary":"Run direct text chat or the synthetic fixture","description":"Direct calls require CHANNEL_LIVE_PROVIDERS=enabled and a configured model from /v1/models/user. When CHANNEL_FIXTURE_MODE=enabled, accepts non-streaming channel/test-fixture chat and recognizes channel/free. The free pool is currently empty and returns no_free_route before reservation. Fixture completions make no provider call, settles a synthetic 1 micro-GBP charge, and returns a synthetic receipt. Do not use as production inference.","security":secured,"requestBody":json_request(&["model","messages"],json!({"model":{"type":"string"},"max_tokens":{"type":"integer","minimum":1,"maximum":256},"max_completion_tokens":{"type":"integer","minimum":1,"maximum":256},"messages":{"type":"array","items":{"type":"object"}},"stream":{"type":"boolean","description":"Direct OpenAI, Google and Anthropic routes only"},"stream_options":{"type":"object","additionalProperties":false,"properties":{"include_usage":{"type":"boolean"}}}})),"responses":{"200":{"description":"Completion and receipt","content":{"application/json":{"schema":{"type":"object"}},"text/event-stream":{"schema":{"type":"string"}}}},"400":{"description":"Invalid fixture request"},"401":{"description":"Invalid client key"},"402":{"description":"Insufficient credit or key spend cap exceeded"},"403":{"description":"Client key required"},"502":{"description":"Provider failure. Inspect billing_status before retrying."},"503":{"description":"No free route is available, fixture is disabled, or a real provider adapter is unavailable"}}}},
            "/v1/auto-topup":{"get":{"summary":"Read automatic top-up settings","security":workspace_secured,"responses":{"200":{"description":"Settings and card suffix"}}},"post":{"summary":"Set up, confirm, enable or disable automatic top-ups","security":workspace_secured,"responses":{"200":{"description":"Settings updated or setup token"},"409":{"description":"Payment or authorisation pending"}}}},
            "/v1/checkout":{"get":{"tags":["Preview"],"summary":"Read a checkout order status","description":"Verify the merchant reference, amount, currency and provider order before crediting the wallet once.","security":workspace_secured,"parameters":[{"name":"order","in":"query","required":true,"schema":{"type":"string"}}],"responses":{"200":{"description":"Verified merchant state"},"502":{"description":"Merchant verification failed"},"404":{"description":"Unknown workspace order"},"503":{"description":"Revolut adapter unavailable"}}},"post":{"tags":["Preview"],"summary":"Create a top-up checkout","description":"Create a hosted payment order. Credit is applied only after merchant confirmation.","security":workspace_secured,"requestBody":json_request(&["credit_pence"],json!({"credit_pence":{"type":"integer","minimum":2000,"maximum":100000}})),"responses":{"200":{"description":"Hosted checkout URL and order ID"},"502":{"description":"Payment service unavailable"},"400":{"description":"Invalid amount"},"401":{"description":"Invalid key"},"403":{"description":"Workspace management key required"},"503":{"description":"Revolut adapter unavailable; no order created"}}}},
            "/v1/tools":{"get":{"tags":["Discovery"],"summary":"List hosted fixture tools","security":[],"responses":{"200":{"description":"Hosted datetime tool","content":api_json},"405":{"description":"Use GET"}}}},
            "/v1/tools/datetime":{"get":{"tags":["Discovery"],"summary":"Read hosted datetime tool schema","security":[],"responses":{"200":{"description":"Hosted datetime tool schema","content":api_json},"405":{"description":"Use GET"}}}},
            "/v1/workspace/external-users":{"get":{"tags":["Preview"],"summary":"List workspace external-user records","security":workspace_secured,"responses":{"200":{"description":"External-user records","content":api_json},"401":{"description":"Invalid key or session"},"403":{"description":"Workspace access required"}}},"post":{"tags":["Preview"],"summary":"Create a workspace external-user record","security":workspace_secured,"requestBody":json_request(&["external_id","name"],json!({"external_id":{"type":"string","maxLength":200},"name":{"type":"string","maxLength":80}})),"responses":{"201":{"description":"Record created","content":api_json},"400":{"description":"Invalid record"},"401":{"description":"Invalid key or session"},"403":{"description":"Workspace access required"},"409":{"description":"Duplicate external ID in workspace"}}}},
            "/v1/workspace/external-users/{id}":{"parameters":[{"name":"id","in":"path","required":true,"schema":{"type":"string","format":"uuid"}}],"get":{"tags":["Preview"],"summary":"Read a workspace external-user record","security":workspace_secured,"responses":{"200":{"description":"External-user record","content":api_json},"401":{"description":"Invalid key or session"},"403":{"description":"Workspace access required"},"404":{"description":"Unknown external user"}}},"patch":{"tags":["Preview"],"summary":"Rename a workspace external-user record","security":workspace_secured,"requestBody":json_request(&["name"],json!({"name":{"type":"string","maxLength":80}})),"responses":{"200":{"description":"Renamed record","content":api_json},"400":{"description":"Invalid update"},"401":{"description":"Invalid key or session"},"403":{"description":"Workspace access required"},"404":{"description":"Unknown external user"}}},"delete":{"tags":["Preview"],"summary":"Delete a workspace external-user record","security":workspace_secured,"responses":{"200":{"description":"Record deleted","content":api_json},"401":{"description":"Invalid key or session"},"403":{"description":"Workspace access required"},"404":{"description":"Unknown external user"}}}},
            "/v1/auth/keys":{"post":{"tags":["Preview"],"summary":"Issue a five-minute S256 PKCE authorization code","description":"Rust preview supports workspace management-key issue/exchange only; general OAuth, signing keys and workload identity are not implemented.","security":secured,"requestBody":json_request(&["challenge","challenge_method","redirect_uri"],json!({"challenge":{"type":"string","minLength":43,"maxLength":43},"challenge_method":{"const":"S256"},"redirect_uri":{"type":"string","format":"uri","pattern":"^https:"}})),"responses":{"201":{"description":"One-time authorization code","content":api_json},"400":{"description":"Invalid challenge or redirect"},"401":{"description":"Invalid key"},"403":{"description":"Workspace management key required"}}}},
            "/v1/auth/keys/exchange":{"post":{"tags":["Preview"],"summary":"Exchange a valid PKCE code once for a client key","security":secured,"requestBody":json_request(&["code","code_verifier","redirect_uri"],json!({"code":{"type":"string"},"code_verifier":{"type":"string","minLength":43,"maxLength":128},"redirect_uri":{"type":"string","format":"uri","pattern":"^https:"}})),"responses":{"200":{"description":"Client key issued","content":api_json},"400":{"description":"Wrong, expired, mismatched or replayed code"},"401":{"description":"Invalid key"},"403":{"description":"Workspace management key required"}}}},
            "/scim/v2/Users":{"get":{"tags":["SCIM records"],"summary":"List workspace SCIM user records","description":"Records only; does not provision account members, SSO or group roles.","security":secured,"responses":{"200":{"description":"SCIM ListResponse","content":api_json},"401":{"description":"Invalid management key"}}},"post":{"tags":["SCIM records"],"summary":"Create a workspace SCIM user record","security":secured,"requestBody":json_request(&["schemas","userName"],json!({"schemas":{"type":"array","contains":{"const":"urn:ietf:params:scim:schemas:core:2.0:User"}},"userName":{"type":"string","minLength":1,"maxLength":256},"active":{"type":"boolean"}})),"responses":{"201":{"description":"SCIM user record","content":{"application/json":{"schema":{"$ref":"#/components/schemas/SCIMUser"}}}},"400":{"description":"Invalid SCIM user"},"401":{"description":"Invalid management key"},"409":{"description":"Duplicate username in workspace"}}}},
            "/scim/v2/Users/{id}":{"parameters":[{"name":"id","in":"path","required":true,"schema":{"type":"string","format":"uuid"}}],"get":{"tags":["SCIM records"],"summary":"Read a workspace SCIM record","security":secured,"responses":{"200":{"description":"SCIM user record","content":{"application/json":{"schema":{"$ref":"#/components/schemas/SCIMUser"}}}},"401":{"description":"Invalid management key"},"404":{"description":"Unknown SCIM user"}}},"patch":{"tags":["SCIM records"],"summary":"Replace the SCIM active flag","security":secured,"requestBody":json_request(&["Operations"],json!({"Operations":{"type":"array","minItems":1,"maxItems":1,"items":{"type":"object"}}})),"responses":{"200":{"description":"Updated SCIM record","content":{"application/json":{"schema":{"$ref":"#/components/schemas/SCIMUser"}}}},"400":{"description":"Unsupported SCIM operation"},"401":{"description":"Invalid management key"},"404":{"description":"Unknown SCIM user"}}},"delete":{"tags":["SCIM records"],"summary":"Delete a workspace SCIM record","security":secured,"responses":{"204":{"description":"Record deleted"},"401":{"description":"Invalid management key"},"404":{"description":"Unknown SCIM user"}}}}
        },
        "x-channel-preview":{
            "notProduction":true,
            "frozenAcceptanceClaimed":false,
            "implementedRouteFamilies":["account signup/login/logout with session cookies","configured model discovery","key scope and key management","synthetic fixture chat","direct text chat","client creation and listing","activity and statement exports","credits and support","datetime tool metadata","merchant checkout and automatic top-ups","batch records","workspace files","container artifacts","destination management","text Responses and Messages","presets and revisions","catalogue rankings","account workspace lifecycle and monthly budgets","external-user records","workspace-key PKCE","SCIM user records"],
            "notImplemented":["streaming inference","OpenRouter imported catalogue serving","streaming Responses","multimodal Messages","SCIM membership provisioning","SSO","group-to-role mapping"]
        }
    });
    document["paths"]["/v1/account/workspaces/{id}/budget"] = json!({
        "parameters":[{"name":"id","in":"path","required":true,"schema":{"type":"string"}}],
        "get":{
            "tags":["Account workspaces"],
            "summary":"Read a workspace monthly budget and usage",
            "description":"Account-session only; Authorization headers are rejected. The UTC calendar-month usage window counts settled actual charges from this month plus every outstanding reservation maximum, including holds opened in earlier months.",
            "security":account_session_secured,
            "responses":{
                "200":{"description":"Configured budget and usage, or budget null when no cap is set","content":api_json},
                "401":{"description":"Sign in with your account"},
                "404":{"description":"Unknown workspace"}
            }
        },
        "patch":{
            "tags":["Account workspaces"],
            "summary":"Set or clear a workspace monthly budget",
            "description":"Set limit_micro_gbp to a non-negative safe integer; null clears the cap. The limit is in GBP millionths. A reservation is rejected before dispatch when current-month settled usage, all open holds (including prior-month holds), and the new maximum exceed the cap.",
            "security":account_session_secured,
            "requestBody":json_request(&["limit_micro_gbp"],json!({"limit_micro_gbp":{"type":["integer","null"],"minimum":0,"maximum":9007199254740991_i64}})),
            "responses":{
                "200":{"description":"Budget updated or cleared","content":api_json},
                "400":{"description":"Invalid budget limit"},
                "401":{"description":"Sign in with your account"},
                "404":{"description":"Unknown workspace"}
            }
        }
    });
    document["paths"]["/v1/account/workspaces/{id}/members"] = json!({
        "parameters":[{"name":"id","in":"path","required":true,"schema":{"type":"string"}}],
        "get":{
            "tags":["Workspace membership"],
            "summary":"List an owned or joined workspace's members",
            "security":account_session_secured,
            "responses":{"200":{"description":"Workspace owner and assigned members","content":api_json},"401":{"description":"Sign in with your account"},"404":{"description":"Unknown workspace"}}
        }
    });
    document["paths"]["/v1/account/workspaces/{id}/members/{member_agency}"] = json!({
        "parameters":[{"name":"id","in":"path","required":true,"schema":{"type":"string"}},{"name":"member_agency","in":"path","required":true,"schema":{"type":"string"}}],
        "patch":{
            "tags":["Workspace membership"],
            "summary":"Change a workspace member's role",
            "security":account_session_secured,
            "requestBody":json_request(&["role"],json!({"role":{"type":"string","enum":["admin","member","billing"]}})),
            "responses":{"200":{"description":"Member role updated","content":api_json},"400":{"description":"Invalid role"},"401":{"description":"Sign in with your account"},"403":{"description":"Workspace owner or admin required"},"404":{"description":"Unknown workspace member"}}
        },
        "delete":{
            "tags":["Workspace membership"],
            "summary":"Remove a workspace member",
            "security":account_session_secured,
            "responses":{"200":{"description":"Member removed","content":api_json},"401":{"description":"Sign in with your account"},"403":{"description":"Workspace owner or admin required"},"404":{"description":"Unknown workspace member"}}
        }
    });
    document["paths"]["/v1/account/workspaces/{id}/invitations"] = json!({
        "parameters":[{"name":"id","in":"path","required":true,"schema":{"type":"string"}}],
        "post":{
            "tags":["Workspace membership"],
            "summary":"Create a seven-day workspace invitation",
            "description":"Workspace owners or admins invite a Channel account by email. The response includes a one-time token for delivery by the inviter; this preview does not send email.",
            "security":account_session_secured,
            "requestBody":json_request(&["email","role"],json!({"email":{"type":"string","format":"email","maxLength":254},"role":{"type":"string","enum":["admin","member","billing"]}})),
            "responses":{"201":{"description":"Invitation and one-time token","content":api_json},"400":{"description":"Invalid email or role"},"401":{"description":"Sign in with your account"},"403":{"description":"Workspace owner or admin required"},"409":{"description":"Existing member or pending invitation"}}
        }
    });
    document["paths"]["/v1/account/invitations"] = json!({
        "get":{
            "tags":["Workspace membership"],
            "summary":"List pending invitations for the signed-in email",
            "security":account_session_secured,
            "responses":{"200":{"description":"Pending workspace invitations","content":api_json},"401":{"description":"Sign in with your account"}}
        }
    });
    document["paths"]["/v1/account/invitations/{token}/accept"] = json!({
        "parameters":[{"name":"token","in":"path","required":true,"schema":{"type":"string","pattern":"^inv_[0-9a-f]{64}$"}}],
        "post":{
            "tags":["Workspace membership"],
            "summary":"Accept an invitation for the matching signed-in email",
            "security":account_session_secured,
            "responses":{"200":{"description":"Membership created","content":api_json},"401":{"description":"Sign in with your account"},"403":{"description":"Invitation belongs to another account"},"404":{"description":"Unknown invitation"},"409":{"description":"Invitation already accepted or existing membership"},"410":{"description":"Invitation expired"}}
        }
    });
    document["x-channel-preview"]["implementedRouteFamilies"]
        .as_array_mut()
        .expect("preview route families are an array")
        .push(json!("workspace members, invitations and assigned roles"));
    document
}

fn openapi_route(method: &str, path: &str) -> Option<ApiResponse> {
    if path != "/v1/openapi.json" {
        return None;
    }
    if method != "GET" {
        return Some(ApiResponse {
            status: 405,
            body: json!({"error":"Use GET"}),
            allow: Some("GET"),
        });
    }
    Some(ApiResponse {
        status: 200,
        body: rust_openapi_document(),
        allow: None,
    })
}

fn cors_origin_allowed(request_origin: &str, request_url: &str) -> bool {
    request_origin == request_url.trim_end_matches('/')
}

fn check_api_key(method: &str, path: &str, authorization: Option<&str>) -> Option<ApiResponse> {
    if path != "/v1/key" {
        return None;
    }
    if method != "GET" {
        return Some(ApiResponse {
            status: 405,
            body: json!({"error": "Use GET"}),
            allow: Some("GET"),
        });
    }
    let Some(token) = authorization.and_then(|header| header.strip_prefix("Bearer ")) else {
        return Some(ApiResponse {
            status: 401,
            body: json!({"error": "A valid Channel key is required"}),
            allow: None,
        });
    };
    let Some(hex) = token.strip_prefix("ch_") else {
        return Some(ApiResponse {
            status: 401,
            body: json!({"error": "A valid Channel key is required"}),
            allow: None,
        });
    };
    if hex.len() != 64 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Some(ApiResponse {
            status: 401,
            body: json!({"error": "A valid Channel key is required"}),
            allow: None,
        });
    }
    // Valid syntax is a sentinel for the async D1 lookup in key_introspection.
    Some(ApiResponse {
        status: 204,
        body: json!({}),
        allow: None,
    })
}

#[cfg(target_arch = "wasm32")]
#[derive(serde::Deserialize)]
struct KeyOwner {
    agency: String,
    client: Option<String>,
    expires_at: Option<i64>,
    disabled: i64,
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push(DIGITS[(byte >> 4) as usize] as char);
        output.push(DIGITS[(byte & 15) as usize] as char);
    }
    output
}

fn key_digest(token: &str) -> String {
    hex(&Sha256::digest(token.as_bytes()))
}

#[cfg(test)]
fn hmac_sha256(key: &[u8], message: &[u8]) -> [u8; 32] {
    let mut block = [0_u8; 64];
    if key.len() > block.len() {
        block[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let mut inner_pad = block;
    let mut outer_pad = block;
    for byte in &mut inner_pad {
        *byte ^= 0x36;
    }
    for byte in &mut outer_pad {
        *byte ^= 0x5c;
    }
    let mut inner = Sha256::new();
    inner.update(inner_pad);
    inner.update(message);
    let inner_digest = inner.finalize();
    let mut outer = Sha256::new();
    outer.update(outer_pad);
    outer.update(inner_digest);
    outer.finalize().into()
}

#[cfg(test)]
fn account_password_verifier(password: &str, salt: &str) -> String {
    // Match Web Crypto PBKDF2-SHA256 used by the existing JavaScript account routes.
    let mut initial = Vec::with_capacity(salt.len() + 4);
    initial.extend_from_slice(salt.as_bytes());
    initial.extend_from_slice(&1_u32.to_be_bytes());
    let mut u = hmac_sha256(password.as_bytes(), &initial);
    let mut output = u;
    for _ in 1..100_000 {
        u = hmac_sha256(password.as_bytes(), &u);
        for (target, value) in output.iter_mut().zip(u) {
            *target ^= value;
        }
    }
    hex(&output)
}

fn constant_time_ascii_eq(left: &str, right: &str) -> bool {
    if left.len() != right.len() {
        return false;
    }
    left.bytes()
        .zip(right.bytes())
        .fold(0_u8, |diff, (a, b)| diff | (a ^ b))
        == 0
}

fn validate_account_credentials(body: &Value) -> Result<(String, String), ApiResponse> {
    let email = body
        .get("email")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_lowercase();
    let password = body
        .get("password")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let email_units = email.encode_utf16().count();
    let password_units = password.encode_utf16().count();
    let mut parts = email.split('@');
    let local = parts.next().unwrap_or_default();
    let domain = parts.next().unwrap_or_default();
    let valid_email = !local.is_empty()
        && !domain.is_empty()
        && parts.next().is_none()
        && domain
            .split_once('.')
            .is_some_and(|(before, after)| !before.is_empty() && !after.is_empty())
        && !email.chars().any(char::is_whitespace);
    if !valid_email || email_units > 254 || !(12..=256).contains(&password_units) {
        return Err(ApiResponse {
            status: 400,
            body: json!({"error":"Enter an email and a password of 12–256 characters"}),
            allow: None,
        });
    }
    Ok((email, password.to_owned()))
}

fn account_session_cookie(token: &str, age_seconds: i64) -> String {
    format!("__Host-channel={token}; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age={age_seconds}")
}

#[cfg(target_arch = "wasm32")]
#[derive(serde::Deserialize)]
struct AccountCredentialRow {
    agency: String,
    salt: String,
    verifier: String,
}

#[cfg(target_arch = "wasm32")]
async fn account_password_verifier_webcrypto(
    password: &str,
    salt: &str,
) -> Result<String, worker::wasm_bindgen::JsValue> {
    use worker::{
        js_sys::{Array, Object, Reflect, Uint8Array},
        wasm_bindgen::{JsCast, JsValue},
        wasm_bindgen_futures::JsFuture,
        web_sys::{CryptoKey, WorkerGlobalScope},
    };

    let scope = worker::js_sys::global().dyn_into::<WorkerGlobalScope>()?;
    let subtle = scope.crypto()?.subtle();
    let import_algorithm = Object::new();
    Reflect::set(
        &import_algorithm,
        &JsValue::from_str("name"),
        &JsValue::from_str("PBKDF2"),
    )?;
    let key_data: Object = Uint8Array::from(password.as_bytes()).unchecked_into();
    let usages = Array::new();
    usages.push(&JsValue::from_str("deriveBits"));
    let usages: JsValue = usages.into();
    let imported = JsFuture::from(subtle.import_key_with_object(
        "raw",
        &key_data,
        &import_algorithm,
        false,
        &usages,
    )?)
    .await?;
    let key = imported.dyn_into::<CryptoKey>()?;

    let derive_algorithm = Object::new();
    Reflect::set(
        &derive_algorithm,
        &JsValue::from_str("name"),
        &JsValue::from_str("PBKDF2"),
    )?;
    Reflect::set(
        &derive_algorithm,
        &JsValue::from_str("salt"),
        &Uint8Array::from(salt.as_bytes()),
    )?;
    Reflect::set(
        &derive_algorithm,
        &JsValue::from_str("iterations"),
        &JsValue::from_f64(100_000.0),
    )?;
    Reflect::set(
        &derive_algorithm,
        &JsValue::from_str("hash"),
        &JsValue::from_str("SHA-256"),
    )?;
    let bits =
        JsFuture::from(subtle.derive_bits_with_object(&derive_algorithm, &key, 256)?).await?;
    Ok(hex(&Uint8Array::new(&bits).to_vec()))
}

// Keep ledger mutations in their own tables. The 0001 ledger triggers continue
// to hold/release wallet funds; migration 0017's BEFORE INSERT trigger applies
// the additional per-key cumulative cap when key_digest is present.
const RESERVE_REQUEST_SQL: &str =
    "INSERT INTO reservations(request,agency,client,maximum,key_digest) VALUES(?,?,?,?,?)";
const SETTLE_REQUEST_SQL: &str = "INSERT INTO settlements(request,actual) VALUES(?,?)";

#[cfg(target_arch = "wasm32")]
async fn reserve_request(
    db: &worker::D1Database,
    request: &str,
    agency: &str,
    client: &str,
    maximum_micro_gbp: i64,
    key_digest: Option<&str>,
) -> Result<(), worker::Error> {
    use worker::D1Type;
    const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;
    if request.is_empty()
        || agency.is_empty()
        || client.is_empty()
        || !(1..=MAX_SAFE_INTEGER).contains(&maximum_micro_gbp)
    {
        return Err(worker::Error::RustError(
            "invalid reservation fields or maximum".to_owned(),
        ));
    }
    let key_binding = key_digest.map_or(D1Type::Null, D1Type::Text);
    db.prepare(RESERVE_REQUEST_SQL)
        .bind_refs([
            &D1Type::Text(request),
            &D1Type::Text(agency),
            &D1Type::Text(client),
            &D1Type::Real(maximum_micro_gbp as f64),
            &key_binding,
        ])?
        .run()
        .await?;
    Ok(())
}

#[cfg(target_arch = "wasm32")]
async fn settle_request(
    db: &worker::D1Database,
    request: &str,
    actual_micro_gbp: i64,
) -> Result<(), worker::Error> {
    use worker::D1Type;
    const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;
    if request.is_empty() || !(0..=MAX_SAFE_INTEGER).contains(&actual_micro_gbp) {
        return Err(worker::Error::RustError(
            "invalid settlement fields or actual amount".to_owned(),
        ));
    }
    db.prepare(SETTLE_REQUEST_SQL)
        .bind_refs([
            &D1Type::Text(request),
            &D1Type::Real(actual_micro_gbp as f64),
        ])?
        .run()
        .await?;
    Ok(())
}

fn reservation_error(error: &str) -> Option<ApiResponse> {
    if error.contains("key spend limit exceeded") {
        Some(ApiResponse {
            status: 402,
            body: json!({"error":"This request exceeds the key spend limit.","code":"key_spend_limit_exceeded"}),
            allow: None,
        })
    } else if error.contains("insufficient credit") {
        Some(ApiResponse {
            status: 402,
            body: json!({"error":"Insufficient available credit for this request. A workspace owner can top up in Credits.","code":"insufficient_credit","top_up_url":"https://app.example.com/workspace#credits"}),
            allow: None,
        })
    } else {
        None
    }
}

fn fixture_chat_request(body: &Value) -> Result<(), ApiResponse> {
    let Some(object) = body.as_object() else {
        return Err(ApiResponse {
            status: 400,
            body: json!({"error":"Expected a JSON object"}),
            allow: None,
        });
    };
    if !matches!(
        object.get("model").and_then(Value::as_str),
        Some("channel/test-fixture" | "channel/free")
    ) {
        return Err(ApiResponse {
            status: 503,
            body: json!({"error":"No provider adapter is configured for this model"}),
            allow: None,
        });
    }
    if object
        .get("fixture_failure")
        .is_some_and(|value| !value.is_boolean())
    {
        return Err(ApiResponse {
            status: 400,
            body: json!({"error":"fixture_failure must be a boolean"}),
            allow: None,
        });
    }
    if object.get("stream").is_some_and(|stream| stream != false) {
        return Err(ApiResponse {
            status: 400,
            body: json!({"error":"The fixture provider supports non-streaming requests only"}),
            allow: None,
        });
    }
    let valid_messages = object
        .get("messages")
        .and_then(Value::as_array)
        .is_some_and(|messages| {
            !messages.is_empty()
                && messages.iter().all(|message| {
                    matches!(
                        message.get("role").and_then(Value::as_str),
                        Some("system" | "developer" | "user" | "assistant")
                    ) && message.get("content").and_then(Value::as_str).is_some()
                })
        });
    if !valid_messages {
        return Err(ApiResponse {
            status: 400,
            body: json!({"error":"Fixture chat requires text messages with supported roles"}),
            allow: None,
        });
    }
    Ok(())
}

fn fixture_failure_requested(body: &Value) -> bool {
    body.get("model").and_then(Value::as_str) == Some("channel/test-fixture")
        && body.get("fixture_failure") == Some(&Value::Bool(true))
}

fn free_route_unavailable(body: &Value) -> Option<ApiResponse> {
    (body.get("model").and_then(Value::as_str) == Some("channel/free")).then(|| ApiResponse {
        status: 503,
        body: json!({"error":"No free route is available","code":"no_free_route"}),
        allow: None,
    })
}

fn checkout_fee_pence(credit_pence: i64) -> i64 {
    (credit_pence * 45 + 500) / 1_000
}

fn validate_credit_pence(body: &Value) -> Result<i64, ApiResponse> {
    let credit_pence = body.get("credit_pence").and_then(Value::as_i64);
    match credit_pence.filter(|value| (2_000..=100_000).contains(value)) {
        Some(value) => Ok(value),
        None => Err(ApiResponse {
            status: 400,
            body: json!({"error":"Choose £20 to £1,000 in credits"}),
            allow: None,
        }),
    }
}

fn unsafe_sandbox(mode: Option<&str>, provider_credentials_present: bool) -> bool {
    mode == Some("sandbox") && provider_credentials_present
}

fn checkout_preflight(
    merchant_secret_present: bool,
    mode: Option<&str>,
    provider_credentials_present: bool,
) -> Option<ApiResponse> {
    if !merchant_secret_present {
        Some(ApiResponse {
            status: 503,
            body: json!({"error":"Card checkout is awaiting merchant activation."}),
            allow: None,
        })
    } else if unsafe_sandbox(mode, provider_credentials_present) {
        Some(ApiResponse {
            status: 503,
            body: json!({"error":"Sandbox checkout requires an isolated test deployment"}),
            allow: None,
        })
    } else {
        None
    }
}

fn session_token_from_cookie(cookie: Option<&str>) -> Option<&str> {
    cookie?
        .split(';')
        .map(str::trim)
        .find_map(|part| part.strip_prefix("__Host-channel="))
        .filter(|token| {
            token.len() == 64
                && token
                    .bytes()
                    .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
        })
}

fn validate_workspace_name(value: &str) -> Result<String, ApiResponse> {
    let name = value.trim();
    if name.is_empty() || name.encode_utf16().count() > 80 || name == "Default Workspace" {
        return Err(ApiResponse {
            status: 400,
            body: json!({"error":"Choose a distinct workspace name up to 80 characters"}),
            allow: None,
        });
    }
    Ok(name.to_owned())
}

fn workspace_create_name(body: &Value) -> Result<Option<String>, ApiResponse> {
    match body.get("name").and_then(Value::as_str) {
        Some(name) => validate_workspace_name(name).map(Some),
        None => Ok(None),
    }
}

fn workspace_rename_name(body: &Value) -> Result<String, ApiResponse> {
    let Some(object) = body.as_object() else {
        return Err(ApiResponse {
            status: 400,
            body: json!({"error":"Supply a workspace name"}),
            allow: None,
        });
    };
    if object.len() != 1 {
        return Err(ApiResponse {
            status: 400,
            body: json!({"error":"Supply a workspace name"}),
            allow: None,
        });
    }
    let Some(name) = body.get("name").and_then(Value::as_str) else {
        return Err(ApiResponse {
            status: 400,
            body: json!({"error":"Supply a workspace name"}),
            allow: None,
        });
    };
    validate_workspace_name(name)
}

fn workspace_selection_agency(body: &Value) -> Result<&str, ApiResponse> {
    body.get("agency")
        .and_then(Value::as_str)
        .ok_or_else(|| ApiResponse {
            status: 400,
            body: json!({"error":"Select a workspace"}),
            allow: None,
        })
}

fn validate_workspace_budget_limit(body: &Value) -> Result<Option<i64>, ApiResponse> {
    let invalid = || ApiResponse {
        status: 400,
        body: json!({"error":"Supply limit_micro_gbp as a non-negative safe integer or null"}),
        allow: None,
    };
    let Some(object) = body.as_object() else {
        return Err(invalid());
    };
    if object.len() != 1 || !object.contains_key("limit_micro_gbp") {
        return Err(invalid());
    }
    match body.get("limit_micro_gbp") {
        Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_u64()
            .filter(|limit| *limit <= 9_007_199_254_740_991)
            .map(|limit| Some(limit as i64))
            .ok_or_else(invalid),
        None => Err(invalid()),
    }
}

fn validate_workspace_invite(body: &Value) -> Result<(String, &'static str), ApiResponse> {
    let invalid = || ApiResponse {
        status: 400,
        body: json!({"error":"Supply a valid email and role: admin, member, or billing"}),
        allow: None,
    };
    let Some(object) = body.as_object() else {
        return Err(invalid());
    };
    if object.len() != 2 || !object.contains_key("email") || !object.contains_key("role") {
        return Err(invalid());
    }
    let email = body
        .get("email")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_lowercase();
    let Some((local, domain)) = email.split_once('@') else {
        return Err(invalid());
    };
    if email.len() > 254
        || local.is_empty()
        || domain.len() < 3
        || !domain.contains('.')
        || email.chars().any(char::is_whitespace)
        || domain.starts_with('.')
        || domain.ends_with('.')
        || domain.contains('@')
    {
        return Err(invalid());
    }
    let role = match body.get("role").and_then(Value::as_str) {
        Some("admin") => "admin",
        Some("member") => "member",
        Some("billing") => "billing",
        _ => return Err(invalid()),
    };
    Ok((email, role))
}

fn validate_workspace_role(body: &Value) -> Result<&'static str, ApiResponse> {
    let error = || ApiResponse {
        status: 400,
        body: json!({"error":"Supply exactly one role: admin, member, or billing"}),
        allow: None,
    };
    let object = body.as_object().ok_or_else(error)?;
    if object.len() != 1 {
        return Err(error());
    }
    match object.get("role").and_then(Value::as_str) {
        Some("admin") => Ok("admin"),
        Some("member") => Ok("member"),
        Some("billing") => Ok("billing"),
        _ => Err(error()),
    }
}

fn workspace_role_can_administer(role: Option<&str>) -> bool {
    matches!(role, Some("owner" | "admin"))
}

fn workspace_role_can_manage_budget(role: &str) -> bool {
    matches!(role, "owner" | "admin" | "billing")
}

fn workspace_role_can_checkout(role: &str) -> bool {
    workspace_role_can_manage_budget(role)
}

fn external_user_length(value: &str) -> usize {
    value.encode_utf16().count()
}

fn validate_external_user_create(body: &Value) -> Result<(String, String), ApiResponse> {
    let external_id = body
        .get("external_id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim();
    let name = body
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim();
    if external_id.is_empty()
        || external_user_length(external_id) > 200
        || name.is_empty()
        || external_user_length(name) > 80
    {
        return Err(ApiResponse {
            status: 400,
            body: json!({"error":"Supply an external_id (1 to 200 characters) and name (1 to 80 characters)"}),
            allow: None,
        });
    }
    Ok((external_id.to_owned(), name.to_owned()))
}

fn validate_external_user_rename(body: &Value) -> Result<String, ApiResponse> {
    let Some(object) = body.as_object() else {
        return Err(ApiResponse {
            status: 400,
            body: json!({"error":"Supply a name up to 80 characters"}),
            allow: None,
        });
    };
    let name = object
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim();
    if name.is_empty()
        || external_user_length(name) > 80
        || object.keys().any(|field| field != "name")
    {
        return Err(ApiResponse {
            status: 400,
            body: json!({"error":"Supply a name up to 80 characters"}),
            allow: None,
        });
    }
    Ok(name.to_owned())
}

fn external_user_duplicate(error: &str) -> bool {
    error.contains("UNIQUE constraint")
}

fn base64url(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut result = String::with_capacity((bytes.len() * 4).div_ceil(3));
    for chunk in bytes.chunks(3) {
        let a = chunk[0] as usize;
        let b = chunk.get(1).copied().unwrap_or_default() as usize;
        let c = chunk.get(2).copied().unwrap_or_default() as usize;
        result.push(ALPHABET[a >> 2] as char);
        result.push(ALPHABET[((a & 3) << 4) | (b >> 4)] as char);
        if chunk.len() > 1 {
            result.push(ALPHABET[((b & 15) << 2) | (c >> 6)] as char);
        }
        if chunk.len() > 2 {
            result.push(ALPHABET[c & 63] as char);
        }
    }
    result
}

fn sha256_base64url(value: &str) -> String {
    base64url(&Sha256::digest(value.as_bytes()))
}

fn valid_pkce_verifier(value: &str) -> bool {
    (43..=128).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~'))
}

fn valid_https_redirect_shape(value: &str) -> bool {
    if value.is_empty() || value.len() > 2048 || value.contains('#') {
        return false;
    }
    let Some((scheme, rest)) = value.split_once("://") else {
        return false;
    };
    let authority = rest.split(['/', '?']).next().unwrap_or_default();
    scheme.eq_ignore_ascii_case("https")
        && !authority.is_empty()
        && !authority.contains('@')
        && !authority.chars().any(char::is_whitespace)
}

fn validate_pkce_issue(body: &Value) -> Result<(String, String), ApiResponse> {
    let valid = body.as_object().is_some_and(|object| {
        !object.keys().any(|field| {
            !["challenge", "challenge_method", "redirect_uri"].contains(&field.as_str())
        }) && object.get("challenge_method").and_then(Value::as_str) == Some("S256")
            && object
                .get("challenge")
                .and_then(Value::as_str)
                .is_some_and(|value| {
                    value.len() == 43
                        && value.bytes().all(|byte| {
                            byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-'
                        })
                })
            && object
                .get("redirect_uri")
                .and_then(Value::as_str)
                .is_some_and(valid_https_redirect_shape)
    });
    if !valid {
        return Err(ApiResponse {
            status: 400,
            body: json!({"error":"Supply an S256 PKCE challenge and an HTTPS redirect_uri"}),
            allow: None,
        });
    }
    Ok((
        body["challenge"].as_str().unwrap().to_owned(),
        body["redirect_uri"].as_str().unwrap().to_owned(),
    ))
}

fn validate_pkce_exchange(body: &Value) -> Result<(String, String, String), ApiResponse> {
    let valid = body.as_object().is_some_and(|object| {
        !object
            .keys()
            .any(|field| !["code", "code_verifier", "redirect_uri"].contains(&field.as_str()))
            && object
                .get("code")
                .and_then(Value::as_str)
                .is_some_and(|code| {
                    code.len() == 66
                        && code.starts_with("c_")
                        && code[2..]
                            .bytes()
                            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
                })
            && object
                .get("code_verifier")
                .and_then(Value::as_str)
                .is_some_and(valid_pkce_verifier)
            && object
                .get("redirect_uri")
                .and_then(Value::as_str)
                .is_some_and(valid_https_redirect_shape)
    });
    if !valid {
        return Err(ApiResponse {
            status: 400,
            body: json!({"error":"Supply an authorization code, PKCE verifier and redirect_uri"}),
            allow: None,
        });
    }
    Ok((
        body["code"].as_str().unwrap().to_owned(),
        body["code_verifier"].as_str().unwrap().to_owned(),
        body["redirect_uri"].as_str().unwrap().to_owned(),
    ))
}

fn validate_scim_user(body: &Value) -> Result<(String, bool), ApiResponse> {
    let username = body
        .get("userName")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or_default();
    let valid = body.as_object().is_some_and(|object| {
        object
            .get("schemas")
            .and_then(Value::as_array)
            .is_some_and(|schemas| {
                schemas.iter().any(|schema| {
                    schema.as_str() == Some("urn:ietf:params:scim:schemas:core:2.0:User")
                })
            })
            && (body.get("active").is_none()
                || body.get("active").and_then(Value::as_bool).is_some())
    });
    if !valid || username.is_empty() || username.encode_utf16().count() > 256 {
        return Err(ApiResponse {
            status: 400,
            body: json!({"error":"Supply a SCIM User with userName and the core User schema"}),
            allow: None,
        });
    }
    Ok((
        username.to_owned(),
        body.get("active").and_then(Value::as_bool).unwrap_or(true),
    ))
}

fn validate_scim_active_patch(body: &Value) -> Result<bool, ApiResponse> {
    let valid = body
        .get("Operations")
        .and_then(Value::as_array)
        .is_some_and(|ops| {
            ops.len() == 1
                && ops[0]
                    .get("op")
                    .and_then(Value::as_str)
                    .is_some_and(|op| op.eq_ignore_ascii_case("replace"))
                && ops[0]
                    .pointer("/value/active")
                    .and_then(Value::as_bool)
                    .is_some()
        });
    if !valid {
        return Err(ApiResponse {
            status: 400,
            body: json!({"error":"Use one SCIM replace operation for active"}),
            allow: None,
        });
    }
    Ok(body["Operations"][0]["value"]["active"]
        .as_bool()
        .unwrap_or(false))
}

#[cfg(target_arch = "wasm32")]
async fn delegated_keys_route(
    req: &mut worker::Request,
    env: &worker::Env,
    path: &str,
) -> worker::Result<Option<worker::Response>> {
    use worker::*;
    if path != "/v1/auth/keys" && path != "/v1/auth/keys/exchange" {
        return Ok(None);
    }
    let respond = |body: &Value, status: u16| {
        Response::from_json(body).map(|response| response.with_status(status))
    };
    if req.method() != Method::Post {
        let mut response = respond(&json!({"error":"Use POST"}), 405)?;
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    }
    let Some(token) = req
        .headers()
        .get("Authorization")?
        .and_then(|header| header.strip_prefix("Bearer ").map(str::to_owned))
    else {
        let mut response = respond(&json!({"error":"Invalid client key"}), 401)?;
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    };
    let key_hex = token.strip_prefix("ch_").unwrap_or_default();
    if key_hex.len() != 64
        || !key_hex
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
    {
        let mut response = respond(&json!({"error":"Invalid client key"}), 401)?;
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    }
    let digest = key_digest(&token);
    let db = env.d1("DB")?;
    let owner: Option<KeyOwner> = db
        .prepare("SELECT agency,client,expires_at,disabled FROM channel_keys WHERE digest=? AND disabled=0 AND (expires_at IS NULL OR expires_at>unixepoch())")
        .bind_refs([&D1Type::Text(&digest)])?
        .first(None)
        .await?;
    let Some(owner) = owner else {
        let mut response = respond(&json!({"error":"Invalid client key"}), 401)?;
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    };
    if owner.client.is_some() {
        let mut response = respond(&json!({"error":"Workspace access required"}), 403)?;
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    }
    let addresses: Option<String> = db
        .prepare("SELECT addresses FROM workspace_ip_rules WHERE agency=?")
        .bind_refs([&D1Type::Text(&owner.agency)])?
        .first(Some("addresses"))
        .await?;
    if let Some(addresses) = addresses {
        let request_ip = req
            .headers()
            .get("CF-Connecting-IP")?
            .and_then(|ip| ip.parse::<std::net::IpAddr>().ok())
            .map(|ip| ip.to_string());
        let allowed: Vec<String> = serde_json::from_str(&addresses).unwrap_or_default();
        if request_ip.is_none_or(|ip| !allowed.iter().any(|allowed| allowed == &ip)) {
            let mut response = respond(&json!({"error":"Invalid client key"}), 401)?;
            response.headers_mut().set("Cache-Control", "no-store")?;
            return Ok(Some(response));
        }
    }
    let body: Value = req.json().await.unwrap_or(Value::Null);
    if path == "/v1/auth/keys" {
        let (challenge, redirect_uri) = match validate_pkce_issue(&body) {
            Ok(values) => values,
            Err(error) => {
                let mut response = respond(&error.body, error.status)?;
                response.headers_mut().set("Cache-Control", "no-store")?;
                return Ok(Some(response));
            }
        };
        let redirect = match Url::parse(&redirect_uri) {
            Ok(url)
                if url.scheme() == "https"
                    && url.username().is_empty()
                    && url.password().is_none()
                    && url.fragment().is_none() =>
            {
                url
            }
            _ => {
                let mut response = respond(
                    &json!({"error":"Supply an S256 PKCE challenge and an HTTPS redirect_uri"}),
                    400,
                )?;
                response.headers_mut().set("Cache-Control", "no-store")?;
                return Ok(Some(response));
            }
        };
        let _ = redirect;
        let mut random = [0_u8; 32];
        if getrandom::getrandom(&mut random).is_err() {
            let mut response = respond(
                &json!({"error":"Secure authorization-code generation is unavailable"}),
                503,
            )?;
            response.headers_mut().set("Cache-Control", "no-store")?;
            return Ok(Some(response));
        }
        let code = format!("c_{}", hex(&random));
        let code_digest = key_digest(&code);
        db.prepare("INSERT INTO delegated_auth_codes(code_digest,agency,challenge,redirect_uri,expires_at) VALUES(?,?,?,?,unixepoch()+300)")
            .bind_refs([
                &D1Type::Text(&code_digest),
                &D1Type::Text(&owner.agency),
                &D1Type::Text(&challenge),
                &D1Type::Text(&redirect_uri),
            ])?
            .run()
            .await?;
        let mut response = respond(&json!({"code":code,"expires_in":300}), 201)?;
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    }

    let (code, verifier, redirect_uri) = match validate_pkce_exchange(&body) {
        Ok(values) => values,
        Err(error) => {
            let mut response = respond(&error.body, error.status)?;
            response.headers_mut().set("Cache-Control", "no-store")?;
            return Ok(Some(response));
        }
    };
    match Url::parse(&redirect_uri) {
        Ok(url)
            if url.scheme() == "https"
                && url.username().is_empty()
                && url.password().is_none()
                && url.fragment().is_none() => {}
        _ => {
            let mut response = respond(
                &json!({"error":"Supply an authorization code, PKCE verifier and redirect_uri"}),
                400,
            )?;
            response.headers_mut().set("Cache-Control", "no-store")?;
            return Ok(Some(response));
        }
    }
    let code_digest = key_digest(&code);
    let challenge = sha256_base64url(&verifier);
    let stored_challenge: Option<String> = db
        .prepare("SELECT challenge FROM delegated_auth_codes WHERE code_digest=? AND agency=? AND redirect_uri=? AND expires_at>unixepoch()")
        .bind_refs([
            &D1Type::Text(&code_digest),
            &D1Type::Text(&owner.agency),
            &D1Type::Text(&redirect_uri),
        ])?
        .first(Some("challenge"))
        .await?;
    if stored_challenge.as_deref() != Some(&challenge) {
        let mut response = respond(
            &json!({"error":"Invalid, expired or already exchanged authorization code"}),
            400,
        )?;
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    }
    let client = format!("delegated-{}", &code_digest[..24]);
    let mut random = [0_u8; 32];
    if getrandom::getrandom(&mut random).is_err() {
        let mut response = respond(
            &json!({"error":"Secure client-key generation is unavailable"}),
            503,
        )?;
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    }
    let key = format!("ch_{}", hex(&random));
    let key_digest = key_digest(&key);
    let first = db
        .prepare("DELETE FROM delegated_auth_codes WHERE code_digest=? AND agency=? AND redirect_uri=? AND expires_at>unixepoch() AND challenge=?")
        .bind_refs([
            &D1Type::Text(&code_digest),
            &D1Type::Text(&owner.agency),
            &D1Type::Text(&redirect_uri),
            &D1Type::Text(&challenge),
        ])?;
    let second = db
        .prepare("INSERT INTO clients(agency,client) SELECT ?,? WHERE changes()=1")
        .bind_refs([&D1Type::Text(&owner.agency), &D1Type::Text(&client)])?;
    let third = db
        .prepare("INSERT INTO channel_keys(digest,agency,client) SELECT ?,?,? WHERE changes()=1")
        .bind_refs([
            &D1Type::Text(&key_digest),
            &D1Type::Text(&owner.agency),
            &D1Type::Text(&client),
        ])?;
    let results = db.batch(vec![first, second, third]).await?;
    let issued = results
        .get(2)
        .and_then(|result| result.meta().ok().flatten())
        .and_then(|meta| meta.changes)
        .unwrap_or(0);
    if issued == 0 {
        let mut response = respond(
            &json!({"error":"Invalid, expired or already exchanged authorization code"}),
            400,
        )?;
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    }
    let mut response = respond(&json!({"key":key,"client":client,"scope":"client"}), 200)?;
    response.headers_mut().set("Cache-Control", "no-store")?;
    Ok(Some(response))
}

#[cfg(target_arch = "wasm32")]
async fn model_discovery_route(
    req: &worker::Request,
    env: &worker::Env,
    path: &str,
) -> worker::Result<Option<worker::Response>> {
    use worker::*;
    let method = req.method().to_string();
    let Some(mut route) = model_discovery_response(&method, path) else {
        return Ok(None);
    };
    let scoped = matches!(
        path,
        "/v1/models/user" | "/v1/providers/user" | "/v1/routers/user"
    );
    let mut routes = live::configured(env);
    if method == "GET" {
        if scoped && req.headers().get("Authorization")?.is_none() {
            let cookie = req.headers().get("Cookie")?;
            let denied = || {
                exports::reply(
                    401,
                    json!({"error":"Workspace or client credentials required"}),
                )
                .map(Some)
            };
            let Some(token) = session_token_from_cookie(cookie.as_deref()) else {
                return denied();
            };
            let db = env.d1("DB")?;
            let Some(agency) = session_workspace(&db, token).await? else {
                return denied();
            };
            let mut permitted = vec![];
            for r in routes {
                if db
                    .prepare(include_str!("workspace-permit.sql"))
                    .bind_refs([
                        &D1Type::Text(&agency),
                        &D1Type::Text(r.provider),
                        &D1Type::Text(r.model),
                    ])?
                    .first::<i32>(Some("allowed"))
                    .await?
                    .is_some()
                {
                    permitted.push(r)
                }
            }
            routes = permitted;
        } else if scoped {
            let unauthorized = || {
                Response::from_json(&json!({"error":"A valid Channel key is required"}))
                    .map(|response| response.with_status(401))
            };
            let token = req
                .headers()
                .get("Authorization")?
                .and_then(|header| header.strip_prefix("Bearer ").map(str::to_owned));
            let Some(token) = token else {
                return Ok(Some(unauthorized()?));
            };
            let Some(key_hex) = token.strip_prefix("ch_") else {
                return Ok(Some(unauthorized()?));
            };
            if key_hex.len() != 64
                || !key_hex
                    .bytes()
                    .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
            {
                return Ok(Some(unauthorized()?));
            }
            let digest = key_digest(&token);
            let db = env.d1("DB")?;
            let owner: Option<KeyOwner> = db
            .prepare("SELECT agency,client,expires_at,disabled FROM channel_keys WHERE digest=? AND disabled=0 AND (expires_at IS NULL OR expires_at>unixepoch())")
            .bind_refs([&D1Type::Text(&digest)])?
            .first(None)
            .await?;
            let Some(owner) = owner else {
                return Ok(Some(unauthorized()?));
            };
            let allowed: Option<String> = db
                .prepare("SELECT addresses FROM workspace_ip_rules WHERE agency=?")
                .bind_refs([&D1Type::Text(&owner.agency)])?
                .first(Some("addresses"))
                .await?;
            if let Some(allowed) = allowed {
                let request_ip = req
                    .headers()
                    .get("CF-Connecting-IP")?
                    .and_then(|ip| ip.parse::<std::net::IpAddr>().ok())
                    .map(|ip| ip.to_string());
                let ips: Vec<String> = serde_json::from_str(&allowed).unwrap_or_default();
                if request_ip.is_none_or(|ip| !ips.iter().any(|allowed_ip| allowed_ip == &ip)) {
                    return Ok(Some(unauthorized()?));
                }
            }
            let mut permitted = Vec::new();
            for r in routes {
                if live::permitted(req, &db, &digest, r).await? {
                    permitted.push(r)
                }
            }
            routes = permitted;
        }

        let params = req.url()?.query_pairs().into_owned().collect();
        (route.status, route.body) = catalogue::discover(path, &routes, params, live::now());
    }
    let mut response = Response::from_json(&route.body)?.with_status(route.status);
    if let Some(allow) = route.allow {
        response.headers_mut().set("Allow", allow)?;
    }
    response.headers_mut().set("Cache-Control", "no-store")?;
    Ok(Some(response))
}

const EXTERNAL_USER_LIST_SQL: &str = "SELECT id,external_id,name,created_at FROM workspace_external_users WHERE agency=? ORDER BY created_at,id";
const EXTERNAL_USER_CREATE_SQL: &str =
    "INSERT INTO workspace_external_users(id,agency,external_id,name) VALUES(?,?,?,?)";
const EXTERNAL_USER_READ_SQL: &str =
    "SELECT id,external_id,name,created_at FROM workspace_external_users WHERE agency=? AND id=?";
const EXTERNAL_USER_RENAME_SQL: &str =
    "UPDATE workspace_external_users SET name=? WHERE agency=? AND id=?";
const EXTERNAL_USER_DELETE_SQL: &str =
    "DELETE FROM workspace_external_users WHERE agency=? AND id=?";

#[cfg(target_arch = "wasm32")]
async fn workspace_budget_route(
    req: &mut worker::Request,
    env: &worker::Env,
    path: &str,
) -> worker::Result<Option<worker::Response>> {
    use worker::*;
    const PREFIX: &str = "/v1/account/workspaces/";
    let Some(workspace_id) = path
        .strip_prefix(PREFIX)
        .and_then(|value| value.strip_suffix("/budget"))
    else {
        return Ok(None);
    };
    if workspace_id.is_empty() || workspace_id.contains('/') {
        return Ok(None);
    }
    let fail = |body: Value, status| {
        Response::from_json(&body).map(|response| response.with_status(status))
    };
    if req.headers().get("Authorization")?.is_some() {
        let mut response = fail(json!({"error":"Sign in with your account"}), 401)?;
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    }
    let cookie = req.headers().get("Cookie")?;
    let Some(token) = session_token_from_cookie(cookie.as_deref()) else {
        let mut response = fail(json!({"error":"Sign in with your account"}), 401)?;
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    };
    let session = key_digest(token);
    let db = env.d1("DB")?;
    let account: Option<String> = db
        .prepare("SELECT agency FROM sessions WHERE digest=? AND expires>unixepoch()")
        .bind_refs([&D1Type::Text(&session)])?
        .first(Some("agency"))
        .await?;
    let Some(account) = account else {
        let mut response = fail(json!({"error":"Sign in with your account"}), 401)?;
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    };
    let workspace_role: Option<String> = db
        .prepare("WITH requested(workspace,account) AS (SELECT ?,?) SELECT CASE WHEN EXISTS(SELECT 1 FROM members WHERE agency=requested.workspace AND agency=requested.account) OR EXISTS(SELECT 1 FROM account_workspaces WHERE agency=requested.workspace AND account=requested.account) THEN 'owner' ELSE (SELECT role FROM workspace_members WHERE workspace_agency=requested.workspace AND member_agency=requested.account) END AS role FROM requested WHERE EXISTS(SELECT 1 FROM members WHERE agency=requested.workspace AND agency=requested.account) OR EXISTS(SELECT 1 FROM account_workspaces WHERE agency=requested.workspace AND account=requested.account) OR EXISTS(SELECT 1 FROM workspace_members WHERE workspace_agency=requested.workspace AND member_agency=requested.account)")
        .bind_refs([
            &D1Type::Text(workspace_id),
            &D1Type::Text(&account),
        ])?
        .first(Some("role"))
        .await?;
    let Some(workspace_role) = workspace_role else {
        let mut response = fail(json!({"error":"Unknown workspace"}), 404)?;
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    };

    let method = req.method().to_string();
    if !matches!(method.as_str(), "GET" | "PATCH") {
        let mut response = fail(json!({"error":"Use GET or PATCH"}), 405)?;
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    }
    if method == "PATCH" {
        if !workspace_role_can_manage_budget(&workspace_role) {
            let mut response = fail(json!({"error":"Workspace billing role required"}), 403)?;
            response.headers_mut().set("Cache-Control", "no-store")?;
            return Ok(Some(response));
        }
        let body: Value = req.json().await.unwrap_or(Value::Null);
        let limit = match validate_workspace_budget_limit(&body) {
            Ok(limit) => limit,
            Err(error) => {
                let mut response = fail(error.body, error.status)?;
                response.headers_mut().set("Cache-Control", "no-store")?;
                return Ok(Some(response));
            }
        };
        if let Some(limit) = limit {
            db.prepare("INSERT INTO workspace_budgets(agency,limit_micro_gbp,updated_at) VALUES(?,?,CURRENT_TIMESTAMP) ON CONFLICT(agency) DO UPDATE SET limit_micro_gbp=excluded.limit_micro_gbp,updated_at=CURRENT_TIMESTAMP")
                .bind_refs([
                    &D1Type::Text(workspace_id),
                    &D1Type::Real(limit as f64),
                ])?
                .run()
                .await?;
            let mut response = Response::from_json(&json!({
                "budget":{"agency":workspace_id,"limit_micro_gbp":limit}
            }))?;
            response.headers_mut().set("Cache-Control", "no-store")?;
            return Ok(Some(response));
        }
        db.prepare("DELETE FROM workspace_budgets WHERE agency=?")
            .bind_refs([&D1Type::Text(workspace_id)])?
            .run()
            .await?;
        let mut response = Response::from_json(&json!({"budget":null}))?;
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    }

    let row: Option<Value> = db
        .prepare(include_str!("budget-usage.sql"))
        .bind_refs([&D1Type::Text(workspace_id)])?
        .first(None)
        .await?;
    let budget = row.map(|row| {
        let limit = row["limit_micro_gbp"].as_i64().unwrap_or(0);
        let used = row["used_micro_gbp"].as_i64().unwrap_or(0);
        let held = row["held_micro_gbp"].as_i64().unwrap_or(0);
        json!({
            "agency":workspace_id,
            "limit_micro_gbp":limit,
            "used_micro_gbp":used,
            "held_micro_gbp":held,
            "remaining_micro_gbp":limit.saturating_sub(used).saturating_sub(held).max(0),
            "month_utc":row["month_utc"]
        })
    });
    let mut response = Response::from_json(&json!({"budget":budget}))?;
    response.headers_mut().set("Cache-Control", "no-store")?;
    Ok(Some(response))
}

#[cfg(target_arch = "wasm32")]
async fn workspace_members_route(
    req: &mut worker::Request,
    env: &worker::Env,
    path: &str,
) -> worker::Result<Option<worker::Response>> {
    use worker::*;
    const WORKSPACES: &str = "/v1/account/workspaces/";
    const INVITATIONS: &str = "/v1/account/invitations";
    let workspace_action = path.strip_prefix(WORKSPACES).and_then(|tail| {
        let (workspace, action) = tail.split_once('/')?;
        (!workspace.is_empty() && !workspace.contains('/')).then_some((workspace, action))
    });
    let is_invitation_list = path == INVITATIONS;
    let accept_token = path
        .strip_prefix("/v1/account/invitations/")
        .and_then(|tail| tail.strip_suffix("/accept"))
        .filter(|token| !token.is_empty() && !token.contains('/'));
    let recognized = is_invitation_list
        || accept_token.is_some()
        || workspace_action.is_some_and(|(_, action)| {
            action == "members" || action.starts_with("members/") || action == "invitations"
        });
    if !recognized {
        return Ok(None);
    }

    let fail = |body: Value, status| {
        Response::from_json(&body).map(|response| response.with_status(status))
    };
    let finish = |body: Value, status| -> worker::Result<Response> {
        let mut response = fail(body, status)?;
        response.headers_mut().set("Cache-Control", "no-store")?;
        Ok(response)
    };
    if req.headers().get("Authorization")?.is_some() {
        return Ok(Some(finish(
            json!({"error":"Sign in with your account"}),
            401,
        )?));
    }
    let cookie = req.headers().get("Cookie")?;
    let Some(token) = session_token_from_cookie(cookie.as_deref()) else {
        return Ok(Some(finish(
            json!({"error":"Sign in with your account"}),
            401,
        )?));
    };
    let session = key_digest(token);
    let db = env.d1("DB")?;
    let account: Option<Value> = db
        .prepare("SELECT m.agency,m.email FROM sessions s JOIN members m ON m.agency=s.agency WHERE s.digest=? AND s.expires>unixepoch()")
        .bind_refs([&D1Type::Text(&session)])?
        .first(None)
        .await?;
    let Some(account) = account else {
        return Ok(Some(finish(
            json!({"error":"Sign in with your account"}),
            401,
        )?));
    };
    let account_agency = account["agency"].as_str().unwrap_or_default().to_owned();
    let account_email = account["email"].as_str().unwrap_or_default().to_owned();
    let method = req.method().to_string();

    if is_invitation_list {
        if method != "GET" {
            let mut response = finish(json!({"error":"Use GET"}), 405)?;
            response.headers_mut().set("Allow", "GET")?;
            return Ok(Some(response));
        }
        let rows = db
            .prepare("SELECT i.workspace_agency,COALESCE(w.name,owner.email,'Workspace') AS workspace,i.role,i.expires_at FROM workspace_invitations i LEFT JOIN account_workspaces w ON w.agency=i.workspace_agency LEFT JOIN members owner ON owner.agency=w.account WHERE i.email=? AND i.accepted_at IS NULL AND i.expires_at>unixepoch() ORDER BY i.created_at")
            .bind_refs([&D1Type::Text(&account_email)])?
            .all()
            .await?
            .results::<Value>()?;
        return Ok(Some(finish(json!({"data":rows}), 200)?));
    }

    if let Some(raw_token) = accept_token {
        if method != "POST" {
            let mut response = finish(json!({"error":"Use POST"}), 405)?;
            response.headers_mut().set("Allow", "POST")?;
            return Ok(Some(response));
        }
        let invite_digest = key_digest(raw_token);
        let invite: Option<Value> = db
            .prepare("SELECT workspace_agency,email,role,invited_by,expires_at,accepted_at FROM workspace_invitations WHERE token_digest=?")
            .bind_refs([&D1Type::Text(&invite_digest)])?
            .first(None)
            .await?;
        let Some(invite) = invite else {
            return Ok(Some(finish(json!({"error":"Unknown invitation"}), 404)?));
        };
        if invite["email"].as_str() != Some(account_email.as_str()) {
            return Ok(Some(finish(
                json!({"error":"Invitation belongs to another account"}),
                403,
            )?));
        }
        if invite["accepted_at"].as_i64().is_some() {
            return Ok(Some(finish(
                json!({"error":"Invitation already accepted"}),
                409,
            )?));
        }
        if invite["expires_at"].as_i64().unwrap_or_default()
            <= worker::Date::now().as_millis() as i64 / 1000
        {
            return Ok(Some(finish(json!({"error":"Invitation expired"}), 410)?));
        }
        let accept = db.prepare("INSERT INTO workspace_members(workspace_agency,member_agency,role,added_by) SELECT workspace_agency,?,role,invited_by FROM workspace_invitations WHERE token_digest=? AND email=? AND accepted_at IS NULL AND expires_at>unixepoch()");
        let mark = db.prepare("UPDATE workspace_invitations SET accepted_at=unixepoch() WHERE token_digest=? AND accepted_at IS NULL AND expires_at>unixepoch() AND changes()=1");
        let results = match db
            .batch(vec![
                accept.bind_refs([
                    &D1Type::Text(&account_agency),
                    &D1Type::Text(&invite_digest),
                    &D1Type::Text(&account_email),
                ])?,
                mark.bind_refs([&D1Type::Text(&invite_digest)])?,
            ])
            .await
        {
            Ok(results) => results,
            Err(error) if error.to_string().contains("UNIQUE constraint") => {
                return Ok(Some(finish(
                    json!({"error":"Already a workspace member or invitation was accepted concurrently"}),
                    409,
                )?));
            }
            Err(error) => return Err(error),
        };
        let accepted = results
            .get(1)
            .and_then(|result| result.meta().ok().flatten())
            .and_then(|meta| meta.changes)
            .unwrap_or(0);
        if accepted == 0 {
            return Ok(Some(finish(
                json!({"error":"Invitation expired or was already accepted"}),
                410,
            )?));
        }
        return Ok(Some(finish(
            json!({"ok":true,"workspace_agency":invite["workspace_agency"],"role":invite["role"]}),
            200,
        )?));
    }

    let Some((workspace, action)) = workspace_action else {
        return Ok(None);
    };
    let is_owner: Option<i32> = db
        .prepare("SELECT 1 AS found WHERE EXISTS(SELECT 1 FROM members WHERE agency=? AND agency=?) OR EXISTS(SELECT 1 FROM account_workspaces WHERE agency=? AND account=?)")
        .bind_refs([
            &D1Type::Text(workspace),
            &D1Type::Text(&account_agency),
            &D1Type::Text(workspace),
            &D1Type::Text(&account_agency),
        ])?
        .first(Some("found"))
        .await?;
    let member_role: Option<String> = db
        .prepare("SELECT role FROM workspace_members WHERE workspace_agency=? AND member_agency=?")
        .bind_refs([&D1Type::Text(workspace), &D1Type::Text(&account_agency)])?
        .first(Some("role"))
        .await?;

    if action == "members" {
        if method != "GET" {
            let mut response = finish(json!({"error":"Use GET"}), 405)?;
            response.headers_mut().set("Allow", "GET")?;
            return Ok(Some(response));
        }
        if is_owner.is_none() && member_role.is_none() {
            return Ok(Some(finish(json!({"error":"Unknown workspace"}), 404)?));
        }
        let rows = db.prepare("SELECT owner.agency AS member_agency,owner.email,'owner' AS role,NULL AS added_at FROM members owner WHERE owner.agency=? UNION ALL SELECT owner.agency,owner.email,'owner',NULL FROM account_workspaces w JOIN members owner ON owner.agency=w.account WHERE w.agency=? UNION ALL SELECT m.agency,m.email,wm.role,wm.added_at FROM workspace_members wm JOIN members m ON m.agency=wm.member_agency WHERE wm.workspace_agency=? ORDER BY role,email")
            .bind_refs([&D1Type::Text(workspace),&D1Type::Text(workspace),&D1Type::Text(workspace)])?
            .all().await?.results::<Value>()?;
        return Ok(Some(finish(json!({"data":rows}), 200)?));
    }

    if action == "invitations" {
        if method != "POST" {
            let mut response = finish(json!({"error":"Use POST"}), 405)?;
            response.headers_mut().set("Allow", "POST")?;
            return Ok(Some(response));
        }
        if is_owner.is_none() && !workspace_role_can_administer(member_role.as_deref()) {
            return Ok(Some(finish(
                json!({"error":"Workspace owner or admin access required"}),
                if member_role.is_some() { 403 } else { 404 },
            )?));
        }
        let body: Value = req.json().await.unwrap_or(Value::Null);
        let (email, role) = match validate_workspace_invite(&body) {
            Ok(invite) => invite,
            Err(error) => return Ok(Some(finish(error.body, error.status)?)),
        };
        let already: Option<i32> = db.prepare("SELECT 1 AS found FROM members m WHERE m.email=? AND (m.agency=? OR EXISTS(SELECT 1 FROM account_workspaces w WHERE w.agency=? AND w.account=m.agency) OR EXISTS(SELECT 1 FROM workspace_members wm WHERE wm.workspace_agency=? AND wm.member_agency=m.agency))")
            .bind_refs([&D1Type::Text(&email),&D1Type::Text(workspace),&D1Type::Text(workspace),&D1Type::Text(workspace)])?
            .first(Some("found")).await?;
        if already.is_some() {
            return Ok(Some(finish(
                json!({"error":"Account is already a member of this workspace"}),
                409,
            )?));
        }
        db.prepare("DELETE FROM workspace_invitations WHERE workspace_agency=? AND email=? AND accepted_at IS NULL AND expires_at<=unixepoch()")
            .bind_refs([&D1Type::Text(workspace),&D1Type::Text(&email)])?
            .run().await?;
        let mut random = [0_u8; 32];
        if getrandom::getrandom(&mut random).is_err() {
            return Ok(Some(finish(
                json!({"error":"Secure invitation generation is unavailable"}),
                503,
            )?));
        }
        let raw = format!("inv_{}", hex(&random));
        let digest = key_digest(&raw);
        let result = db.prepare("INSERT INTO workspace_invitations(token_digest,workspace_agency,email,role,invited_by,expires_at) VALUES(?,?,?,?,?,unixepoch()+604800)")
            .bind_refs([&D1Type::Text(&digest),&D1Type::Text(workspace),&D1Type::Text(&email),&D1Type::Text(role),&D1Type::Text(&account_agency)])?
            .run().await;
        if let Err(error) = result {
            if error.to_string().contains("UNIQUE constraint") {
                return Ok(Some(finish(
                    json!({"error":"A pending invitation already exists for this email"}),
                    409,
                )?));
            }
            return Err(error);
        }
        return Ok(Some(finish(
            json!({"invitation":{"email":email,"role":role,"expires_in_seconds":604800,"token":raw}}),
            201,
        )?));
    }

    if let Some(member_agency) = action.strip_prefix("members/") {
        if member_agency.is_empty() || member_agency.contains('/') {
            return Ok(Some(finish(
                json!({"error":"Unknown workspace member"}),
                404,
            )?));
        }
        if !matches!(method.as_str(), "PATCH" | "DELETE") {
            let mut response = finish(json!({"error":"Use PATCH or DELETE"}), 405)?;
            response.headers_mut().set("Allow", "PATCH, DELETE")?;
            return Ok(Some(response));
        }
        if is_owner.is_none() && !workspace_role_can_administer(member_role.as_deref()) {
            return Ok(Some(finish(
                json!({"error":"Workspace owner or admin access required"}),
                if member_role.is_some() { 403 } else { 404 },
            )?));
        }
        if method == "PATCH" {
            let body: Value = req.json().await.unwrap_or(Value::Null);
            let role = match validate_workspace_role(&body) {
                Ok(role) => role,
                Err(error) => return Ok(Some(finish(error.body, error.status)?)),
            };
            let updated = db
                .prepare("UPDATE workspace_members SET role=? WHERE workspace_agency=? AND member_agency=?")
                .bind_refs([
                    &D1Type::Text(role),
                    &D1Type::Text(workspace),
                    &D1Type::Text(member_agency),
                ])?
                .run()
                .await?
                .meta()?
                .and_then(|meta| meta.changes)
                .unwrap_or(0);
            if updated == 0 {
                return Ok(Some(finish(
                    json!({"error":"Unknown workspace member"}),
                    404,
                )?));
            }
            return Ok(Some(finish(json!({"ok":true,"role":role}), 200)?));
        }
        let removed = db
            .prepare("DELETE FROM workspace_members WHERE workspace_agency=? AND member_agency=?")
            .bind_refs([&D1Type::Text(workspace), &D1Type::Text(member_agency)])?
            .run()
            .await?
            .meta()?
            .and_then(|meta| meta.changes)
            .unwrap_or(0);
        if removed == 0 {
            return Ok(Some(finish(
                json!({"error":"Unknown workspace member"}),
                404,
            )?));
        }
        return Ok(Some(finish(json!({"ok":true}), 200)?));
    }
    Ok(None)
}

#[cfg(target_arch = "wasm32")]
async fn account_auth_route(
    req: &mut worker::Request,
    env: &worker::Env,
    path: &str,
) -> worker::Result<Option<worker::Response>> {
    use worker::*;
    if !matches!(path, "/auth/signup" | "/auth/login" | "/auth/logout") {
        return Ok(None);
    }
    let finish = |body: Value, status| -> worker::Result<Response> {
        let mut response = Response::from_json(&body)?.with_status(status);
        response.headers_mut().set("Cache-Control", "no-store")?;
        Ok(response)
    };
    if req.method() != Method::Post {
        let mut response = finish(json!({"error":"POST required"}), 405)?;
        response.headers_mut().set("Allow", "POST")?;
        return Ok(Some(response));
    }

    let db = env.d1("DB")?;
    if path == "/auth/logout" {
        if let Some(token) = session_token_from_cookie(req.headers().get("Cookie")?.as_deref()) {
            let digest = key_digest(token);
            db.prepare("DELETE FROM sessions WHERE digest=?")
                .bind_refs([&D1Type::Text(&digest)])?
                .run()
                .await?;
        }
        let mut response = finish(json!({"ok":true}), 200)?;
        response
            .headers_mut()
            .set("Set-Cookie", &account_session_cookie("", 0))?;
        return Ok(Some(response));
    }

    let ip = req
        .headers()
        .get("CF-Connecting-IP")?
        .unwrap_or_else(|| "local".to_owned());
    let rate_key = key_digest(&format!("channel-account-auth:{ip}"));
    let attempts: Option<i32> = db
        .prepare(include_str!("auth-counter.sql"))
        .bind_refs([&D1Type::Text(&rate_key)])?
        .first(Some("attempts"))
        .await?;
    if attempts.unwrap_or(i32::MAX) > 10 {
        return Ok(Some(finish(json!({"error":"Try again in a minute"}), 429)?));
    }
    db.prepare("DELETE FROM auth_rate_limits WHERE window_started<=unixepoch()-600")
        .run()
        .await?;

    let body: Value = req.json().await.unwrap_or(Value::Null);
    let (email, password) = match validate_account_credentials(&body) {
        Ok(credentials) => credentials,
        Err(error) => return Ok(Some(finish(error.body, error.status)?)),
    };
    let agency;
    let mut session_token_bytes = [0_u8; 32];
    if getrandom::getrandom(&mut session_token_bytes).is_err() {
        return Ok(Some(finish(
            json!({"error":"Secure session generation is unavailable"}),
            503,
        )?));
    }
    let session_token = hex(&session_token_bytes);
    let session_digest = key_digest(&session_token);

    if path == "/auth/signup" {
        let mut agency_bytes = [0_u8; 16];
        let mut salt_bytes = [0_u8; 16];
        if getrandom::getrandom(&mut agency_bytes).is_err()
            || getrandom::getrandom(&mut salt_bytes).is_err()
        {
            return Ok(Some(finish(
                json!({"error":"Secure account generation is unavailable"}),
                503,
            )?));
        }
        agency_bytes[6] = (agency_bytes[6] & 0x0f) | 0x40;
        agency_bytes[8] = (agency_bytes[8] & 0x3f) | 0x80;
        let raw = hex(&agency_bytes);
        agency = format!(
            "{}-{}-{}-{}-{}",
            &raw[..8],
            &raw[8..12],
            &raw[12..16],
            &raw[16..20],
            &raw[20..]
        );
        let salt = hex(&salt_bytes);
        let verifier = match account_password_verifier_webcrypto(&password, &salt).await {
            Ok(verifier) => verifier,
            Err(_) => {
                return Ok(Some(finish(
                    json!({"error":"Password verification is unavailable"}),
                    503,
                )?));
            }
        };
        let wallet = db
            .prepare("INSERT INTO wallets(agency) VALUES(?)")
            .bind_refs([&D1Type::Text(&agency)])?;
        let member = db
            .prepare("INSERT INTO members(email,agency,salt,verifier) VALUES(?,?,?,?)")
            .bind_refs([
                &D1Type::Text(&email),
                &D1Type::Text(&agency),
                &D1Type::Text(&salt),
                &D1Type::Text(&verifier),
            ])?;
        let session = db
            .prepare("INSERT INTO sessions(digest,agency,expires) VALUES(?,?,unixepoch()+604800)")
            .bind_refs([&D1Type::Text(&session_digest), &D1Type::Text(&agency)])?;
        if let Err(error) = db.batch(vec![wallet, member, session]).await {
            if error.to_string().contains("UNIQUE constraint") {
                return Ok(Some(finish(
                    json!({"error":"Account already exists. Sign in instead."}),
                    409,
                )?));
            }
            return Err(error);
        }
    } else {
        let user: Option<AccountCredentialRow> = db
            .prepare("SELECT agency,salt,verifier FROM members WHERE email=?")
            .bind_refs([&D1Type::Text(&email)])?
            .first(None)
            .await?;
        let salt = user
            .as_ref()
            .map(|row| row.salt.as_str())
            .unwrap_or("00000000000000000000000000000000");
        let supplied = match account_password_verifier_webcrypto(&password, salt).await {
            Ok(verifier) => verifier,
            Err(_) => {
                return Ok(Some(finish(
                    json!({"error":"Password verification is unavailable"}),
                    503,
                )?));
            }
        };
        let authenticated = user
            .as_ref()
            .is_some_and(|row| constant_time_ascii_eq(&row.verifier, &supplied));
        let Some(user) = user.filter(|_| authenticated) else {
            return Ok(Some(finish(
                json!({"error":"Invalid email or password"}),
                401,
            )?));
        };
        agency = user.agency;
        db.prepare("INSERT INTO sessions(digest,agency,expires) VALUES(?,?,unixepoch()+604800)")
            .bind_refs([&D1Type::Text(&session_digest), &D1Type::Text(&agency)])?
            .run()
            .await?;
    }

    let mut response = finish(json!({"ok":true}), 200)?;
    response.headers_mut().set(
        "Set-Cookie",
        &account_session_cookie(&session_token, 604800),
    )?;
    Ok(Some(response))
}

#[cfg(target_arch = "wasm32")]
async fn account_workspaces_route(
    req: &mut worker::Request,
    env: &worker::Env,
    path: &str,
) -> worker::Result<Option<worker::Response>> {
    use worker::*;
    const PREFIX: &str = "/v1/account/workspaces";
    if path != PREFIX && !path.starts_with("/v1/account/workspaces/") {
        return Ok(None);
    }
    let fail = |body: Value, status| {
        Response::from_json(&body).map(|response| response.with_status(status))
    };
    if req.headers().get("Authorization")?.is_some() {
        let mut response = fail(json!({"error":"Sign in with your account"}), 401)?;
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    }
    let cookie = req.headers().get("Cookie")?;
    let Some(token) = session_token_from_cookie(cookie.as_deref()) else {
        let mut response = fail(json!({"error":"Sign in with your account"}), 401)?;
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    };
    let session = key_digest(token);
    let db = env.d1("DB")?;
    let account: Option<String> = db
        .prepare("SELECT agency FROM sessions WHERE digest=? AND expires>unixepoch()")
        .bind_refs([&D1Type::Text(&session)])?
        .first(Some("agency"))
        .await?;
    let Some(account) = account else {
        let mut response = fail(json!({"error":"Sign in with your account"}), 401)?;
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    };

    let method = req.method().to_string();
    let workspace_id = path.strip_prefix("/v1/account/workspaces/");
    if workspace_id.is_some() && !matches!(method.as_str(), "GET" | "PATCH") {
        let mut response = fail(json!({"error":"Use GET or PATCH"}), 405)?;
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    }
    if workspace_id.is_none() && !matches!(method.as_str(), "GET" | "POST") {
        let mut response = fail(json!({"error":"Use GET or POST"}), 405)?;
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    }

    if method == "GET" {
        let id = workspace_id.unwrap_or_default();
        if workspace_id.is_some() && id.contains('/') {
            let mut response = fail(json!({"error":"Unknown workspace"}), 404)?;
            response.headers_mut().set("Cache-Control", "no-store")?;
            return Ok(Some(response));
        }
        let selector = workspace_id.map_or(D1Type::Null, |value| D1Type::Text(value));
        let rows = db
            .prepare("WITH owned AS (SELECT agency,'Default Workspace' name,email,'owner' role FROM members WHERE agency=? UNION ALL SELECT agency,name,NULL,'owner' FROM account_workspaces WHERE account=? UNION ALL SELECT wm.workspace_agency,COALESCE(w.name,owner.email,'Workspace'),member.email,wm.role FROM workspace_members wm JOIN members member ON member.agency=wm.member_agency LEFT JOIN account_workspaces w ON w.agency=wm.workspace_agency LEFT JOIN members owner ON owner.agency=wm.workspace_agency WHERE wm.member_agency=?) SELECT owned.*, (SELECT COUNT(*) FROM channel_keys k WHERE k.agency=owned.agency AND client IS NOT NULL) keys, (SELECT COALESCE(SUM(actual),0) FROM settlements JOIN reservations USING(request) WHERE reservations.agency=owned.agency) spend FROM owned WHERE (?4 IS NULL OR owned.agency=?4)")
            .bind_refs([
                &D1Type::Text(&account),
                &D1Type::Text(&account),
                &D1Type::Text(&account),
                &selector,
            ])?
            .all()
            .await?
            .results::<Value>()?;
        if workspace_id.is_some() {
            let (body, status) = match rows.into_iter().next() {
                Some(workspace) => (json!({"workspace":workspace}), 200),
                None => (json!({"error":"Unknown workspace"}), 404),
            };
            let mut response = Response::from_json(&body)?.with_status(status);
            response.headers_mut().set("Cache-Control", "no-store")?;
            return Ok(Some(response));
        }
        let selected: Option<String> = db
            .prepare("SELECT s.agency FROM workspace_selection s WHERE s.session=? AND (EXISTS(SELECT 1 FROM account_workspaces w WHERE w.agency=s.agency AND w.account=?) OR EXISTS(SELECT 1 FROM workspace_members wm WHERE wm.workspace_agency=s.agency AND wm.member_agency=?))")
            .bind_refs([
                &D1Type::Text(&session),
                &D1Type::Text(&account),
                &D1Type::Text(&account),
            ])?
            .first(Some("agency"))
            .await?;
        let mut response = Response::from_json(&json!({
            "workspaces":rows,
            "selected":selected.unwrap_or(account)
        }))?;
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    }

    let body: Value = req.json().await.unwrap_or(Value::Null);
    let rename = workspace_id.is_some() && method == "PATCH";
    if rename {
        let name = match workspace_rename_name(&body) {
            Ok(name) => name,
            Err(error) => {
                let mut response = fail(error.body, error.status)?;
                response.headers_mut().set("Cache-Control", "no-store")?;
                return Ok(Some(response));
            }
        };
        let id = workspace_id.unwrap_or_default();
        if id == account {
            let mut response = fail(
                json!({"error":"The default workspace has a fixed name"}),
                400,
            )?;
            response.headers_mut().set("Cache-Control", "no-store")?;
            return Ok(Some(response));
        }
        let result = match db
            .prepare("UPDATE account_workspaces SET name=? WHERE agency=? AND account=?")
            .bind_refs([
                &D1Type::Text(&name),
                &D1Type::Text(id),
                &D1Type::Text(&account),
            ])?
            .run()
            .await
        {
            Ok(result) => result,
            Err(error) if error.to_string().contains("UNIQUE constraint") => {
                let mut response = fail(json!({"error":"Workspace name already exists"}), 409)?;
                response.headers_mut().set("Cache-Control", "no-store")?;
                return Ok(Some(response));
            }
            Err(error) => return Err(error),
        };
        let (body, status) = if result.meta()?.and_then(|meta| meta.changes).unwrap_or(0) > 0 {
            (json!({"agency":id,"name":name}), 200)
        } else {
            (json!({"error":"Unknown workspace"}), 404)
        };
        let mut response = Response::from_json(&body)?.with_status(status);
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    }

    if let Some(name) = match workspace_create_name(&body) {
        Ok(name) => name,
        Err(error) => {
            let mut response = fail(error.body, error.status)?;
            response.headers_mut().set("Cache-Control", "no-store")?;
            return Ok(Some(response));
        }
    } {
        let mut random = [0_u8; 16];
        if getrandom::getrandom(&mut random).is_err() {
            let mut response = fail(
                json!({"error":"Secure workspace ID generation is unavailable"}),
                503,
            )?;
            response.headers_mut().set("Cache-Control", "no-store")?;
            return Ok(Some(response));
        }
        random[6] = (random[6] & 0x0f) | 0x40;
        random[8] = (random[8] & 0x3f) | 0x80;
        let raw = hex(&random);
        let id = format!(
            "{}-{}-{}-{}-{}",
            &raw[..8],
            &raw[8..12],
            &raw[12..16],
            &raw[16..20],
            &raw[20..]
        );
        let wallet = db
            .prepare("INSERT INTO wallets(agency) VALUES(?)")
            .bind_refs([&D1Type::Text(&id)])?;
        let workspace = db
            .prepare("INSERT INTO account_workspaces VALUES(?,?,?)")
            .bind_refs([
                &D1Type::Text(&id),
                &D1Type::Text(&account),
                &D1Type::Text(&name),
            ])?;
        if let Err(error) = db.batch(vec![wallet, workspace]).await {
            if error.to_string().contains("UNIQUE constraint") {
                let mut response = fail(json!({"error":"Workspace name already exists"}), 409)?;
                response.headers_mut().set("Cache-Control", "no-store")?;
                return Ok(Some(response));
            }
            return Err(error);
        }
        let mut response = Response::from_json(&json!({"agency":id}))?.with_status(201);
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    }

    let agency = match workspace_selection_agency(&body) {
        Ok(agency) => agency,
        Err(error) => {
            let mut response = fail(error.body, error.status)?;
            response.headers_mut().set("Cache-Control", "no-store")?;
            return Ok(Some(response));
        }
    };
    if agency == account {
        db.prepare("DELETE FROM workspace_selection WHERE session=?")
            .bind_refs([&D1Type::Text(&session)])?
            .run()
            .await?;
    } else {
        let changed = db
            .prepare("INSERT OR REPLACE INTO workspace_selection SELECT ?,? WHERE EXISTS(SELECT 1 FROM account_workspaces WHERE agency=? AND account=?) OR EXISTS(SELECT 1 FROM workspace_members WHERE workspace_agency=? AND member_agency=?)")
            .bind_refs([
                &D1Type::Text(&session),
                &D1Type::Text(agency),
                &D1Type::Text(&account),
                &D1Type::Text(&account),
                &D1Type::Text(agency),
                &D1Type::Text(&account),
            ])?
            .run()
            .await?
            .meta()?
            .and_then(|meta| meta.changes)
            .unwrap_or(0);
        if changed == 0 {
            let mut response = fail(json!({"error":"Unknown workspace"}), 404)?;
            response.headers_mut().set("Cache-Control", "no-store")?;
            return Ok(Some(response));
        }
    }
    let mut response = Response::from_json(&json!({"ok":true}))?;
    response.headers_mut().set("Cache-Control", "no-store")?;
    Ok(Some(response))
}

#[cfg(target_arch = "wasm32")]
async fn external_users_route(
    req: &mut worker::Request,
    env: &worker::Env,
    path: &str,
) -> worker::Result<Option<worker::Response>> {
    use worker::*;
    const PREFIX: &str = "/v1/workspace/external-users";
    if path != PREFIX && !path.starts_with("/v1/workspace/external-users/") {
        return Ok(None);
    }
    let respond = |body: &Value, status: u16| {
        let result = Response::from_json(body).map(|response| response.with_status(status));
        result
    };
    let unauthorized = || json!({"error":"Invalid client key"});
    let db = env.d1("DB")?;
    let owner_agency: String;
    let mut session_role = "owner".to_owned();
    if let Some(authorization) = req.headers().get("Authorization")? {
        let token = authorization.strip_prefix("Bearer ").unwrap_or_default();
        let key_hex = token.strip_prefix("ch_").unwrap_or_default();
        if key_hex.len() != 64
            || !key_hex
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
        {
            let mut response = respond(&unauthorized(), 401)?;
            response.headers_mut().set("Cache-Control", "no-store")?;
            return Ok(Some(response));
        }
        let digest = key_digest(token);
        let owner: Option<KeyOwner> = db
            .prepare("SELECT agency,client,expires_at,disabled FROM channel_keys WHERE digest=? AND disabled=0 AND (expires_at IS NULL OR expires_at>unixepoch())")
            .bind_refs([&D1Type::Text(&digest)])?
            .first(None)
            .await?;
        let Some(owner) = owner else {
            let mut response = respond(&unauthorized(), 401)?;
            response.headers_mut().set("Cache-Control", "no-store")?;
            return Ok(Some(response));
        };
        if owner.client.is_some() {
            let mut response = respond(&json!({"error":"Workspace access required"}), 403)?;
            response.headers_mut().set("Cache-Control", "no-store")?;
            return Ok(Some(response));
        }
        let addresses: Option<String> = db
            .prepare("SELECT addresses FROM workspace_ip_rules WHERE agency=?")
            .bind_refs([&D1Type::Text(&owner.agency)])?
            .first(Some("addresses"))
            .await?;
        if let Some(addresses) = addresses {
            let request_ip = req
                .headers()
                .get("CF-Connecting-IP")?
                .and_then(|ip| ip.parse::<std::net::IpAddr>().ok())
                .map(|ip| ip.to_string());
            let allowed: Vec<String> = serde_json::from_str(&addresses).unwrap_or_default();
            if request_ip.is_none_or(|ip| !allowed.iter().any(|allowed| allowed == &ip)) {
                let mut response = respond(&unauthorized(), 401)?;
                response.headers_mut().set("Cache-Control", "no-store")?;
                return Ok(Some(response));
            }
        }
        owner_agency = owner.agency;
    } else {
        let cookie = req.headers().get("Cookie")?;
        let Some(token) = session_token_from_cookie(cookie.as_deref()) else {
            let mut response = respond(&unauthorized(), 401)?;
            response.headers_mut().set("Cache-Control", "no-store")?;
            return Ok(Some(response));
        };
        let session_digest = key_digest(token);
        let account: Option<String> = db
            .prepare("SELECT agency FROM sessions WHERE digest=? AND expires>unixepoch()")
            .bind_refs([&D1Type::Text(&session_digest)])?
            .first(Some("agency"))
            .await?;
        let Some(account) = account else {
            let mut response = respond(&unauthorized(), 401)?;
            response.headers_mut().set("Cache-Control", "no-store")?;
            return Ok(Some(response));
        };
        let selected: Option<String> = db
            .prepare("SELECT s.agency FROM workspace_selection s WHERE s.session=? AND (EXISTS(SELECT 1 FROM account_workspaces w WHERE w.agency=s.agency AND w.account=?) OR EXISTS(SELECT 1 FROM workspace_members wm WHERE wm.workspace_agency=s.agency AND wm.member_agency=?))")
            .bind_refs([
                &D1Type::Text(&session_digest),
                &D1Type::Text(&account),
                &D1Type::Text(&account),
            ])?
            .first(Some("agency"))
            .await?;
        if let Some(selected_agency) = selected.as_deref() {
            let owns: Option<i32> = db
                .prepare("SELECT 1 AS found WHERE EXISTS(SELECT 1 FROM members WHERE agency=? AND agency=?) OR EXISTS(SELECT 1 FROM account_workspaces WHERE agency=? AND account=?)")
                .bind_refs([
                    &D1Type::Text(selected_agency),
                    &D1Type::Text(&account),
                    &D1Type::Text(selected_agency),
                    &D1Type::Text(&account),
                ])?
                .first(Some("found"))
                .await?;
            if owns.is_none() {
                session_role = db
                    .prepare("SELECT role FROM workspace_members WHERE workspace_agency=? AND member_agency=?")
                    .bind_refs([
                        &D1Type::Text(selected_agency),
                        &D1Type::Text(&account),
                    ])?
                    .first(Some("role"))
                    .await?
                    .unwrap_or_else(|| "none".to_owned());
            }
        }
        owner_agency = selected.unwrap_or(account);
    }

    let method = req.method();
    if method != Method::Get && !workspace_role_can_administer(Some(&session_role)) {
        let mut response = respond(&json!({"error":"Workspace admin role required"}), 403)?;
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    }
    if path == PREFIX {
        if method == Method::Get {
            let rows = db
                .prepare(EXTERNAL_USER_LIST_SQL)
                .bind_refs([&D1Type::Text(&owner_agency)])?
                .all()
                .await?
                .results::<Value>()?;
            let mut response = respond(&json!({"data":rows}), 200)?;
            response.headers_mut().set("Cache-Control", "no-store")?;
            return Ok(Some(response));
        }
        if method != Method::Post {
            let mut response = respond(&json!({"error":"Use GET or POST"}), 405)?;
            response.headers_mut().set("Cache-Control", "no-store")?;
            return Ok(Some(response));
        }
        let body: Value = req.json().await.unwrap_or(Value::Null);
        let (external_id, name) = match validate_external_user_create(&body) {
            Ok(values) => values,
            Err(error) => {
                let mut response = respond(&error.body, error.status)?;
                response.headers_mut().set("Cache-Control", "no-store")?;
                return Ok(Some(response));
            }
        };
        let mut random = [0_u8; 16];
        if getrandom::getrandom(&mut random).is_err() {
            let mut response = respond(
                &json!({"error":"Secure external-user ID generation is unavailable"}),
                503,
            )?;
            response.headers_mut().set("Cache-Control", "no-store")?;
            return Ok(Some(response));
        }
        random[6] = (random[6] & 0x0f) | 0x40;
        random[8] = (random[8] & 0x3f) | 0x80;
        let random_hex = hex(&random);
        let id = format!(
            "{}-{}-{}-{}-{}",
            &random_hex[0..8],
            &random_hex[8..12],
            &random_hex[12..16],
            &random_hex[16..20],
            &random_hex[20..32]
        );
        let created = db
            .prepare(EXTERNAL_USER_CREATE_SQL)
            .bind_refs([
                &D1Type::Text(&id),
                &D1Type::Text(&owner_agency),
                &D1Type::Text(&external_id),
                &D1Type::Text(&name),
            ])?
            .run()
            .await;
        if let Err(error) = created {
            if external_user_duplicate(&error.to_string()) {
                let mut response = respond(
                    &json!({"error":"External user already exists in this workspace"}),
                    409,
                )?;
                response.headers_mut().set("Cache-Control", "no-store")?;
                return Ok(Some(response));
            }
            return Err(error);
        }
        let mut response = respond(&json!({"id":id,"external_id":external_id,"name":name}), 201)?;
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    }

    let id = path
        .strip_prefix(PREFIX)
        .unwrap_or_default()
        .strip_prefix('/')
        .unwrap_or_default();
    if id.is_empty() || id.contains('/') {
        let mut response = respond(&json!({"error":"Unknown external user"}), 404)?;
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    }
    if method == Method::Get {
        let record: Option<Value> = db
            .prepare(EXTERNAL_USER_READ_SQL)
            .bind_refs([&D1Type::Text(&owner_agency), &D1Type::Text(id)])?
            .first(None)
            .await?;
        let (body, status) = match record {
            Some(record) => (json!({"data":record}), 200),
            None => (json!({"error":"Unknown external user"}), 404),
        };
        let mut response = respond(&body, status)?;
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    }
    if method == Method::Patch {
        let body: Value = req.json().await.unwrap_or(Value::Null);
        let name = match validate_external_user_rename(&body) {
            Ok(name) => name,
            Err(error) => {
                let mut response = respond(&error.body, error.status)?;
                response.headers_mut().set("Cache-Control", "no-store")?;
                return Ok(Some(response));
            }
        };
        let result = db
            .prepare(EXTERNAL_USER_RENAME_SQL)
            .bind_refs([
                &D1Type::Text(&name),
                &D1Type::Text(&owner_agency),
                &D1Type::Text(id),
            ])?
            .run()
            .await?;
        let changed = result.meta()?.and_then(|meta| meta.changes).unwrap_or(0);
        let (body, status) = if changed > 0 {
            (json!({"id":id,"name":name}), 200)
        } else {
            (json!({"error":"Unknown external user"}), 404)
        };
        let mut response = respond(&body, status)?;
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    }
    if method == Method::Delete {
        let result = db
            .prepare(EXTERNAL_USER_DELETE_SQL)
            .bind_refs([&D1Type::Text(&owner_agency), &D1Type::Text(id)])?
            .run()
            .await?;
        let changed = result.meta()?.and_then(|meta| meta.changes).unwrap_or(0);
        let (body, status) = if changed > 0 {
            (json!({"id":id,"deleted":true}), 200)
        } else {
            (json!({"error":"Unknown external user"}), 404)
        };
        let mut response = respond(&body, status)?;
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    }
    let mut response = respond(&json!({"error":"Use GET, PATCH or DELETE"}), 405)?;
    response.headers_mut().set("Cache-Control", "no-store")?;
    Ok(Some(response))
}

#[cfg(target_arch = "wasm32")]
async fn scim_users_route(
    req: &mut worker::Request,
    env: &worker::Env,
    path: &str,
) -> worker::Result<Option<worker::Response>> {
    use worker::*;
    const PREFIX: &str = "/scim/v2/Users";
    if path != PREFIX && !path.starts_with("/scim/v2/Users/") {
        return Ok(None);
    }
    let respond = |body: &Value, status: u16| {
        Response::from_json(body).map(|response| response.with_status(status))
    };
    let db = env.d1("DB")?;
    let Some(authorization) = req.headers().get("Authorization")? else {
        return Ok(Some(respond(
            &json!({"error":"A valid workspace management key is required"}),
            401,
        )?));
    };
    let token = authorization.strip_prefix("Bearer ").unwrap_or_default();
    let digest = key_digest(token);
    let owner: Option<KeyOwner> = db
        .prepare("SELECT agency,client,expires_at,disabled FROM channel_keys WHERE digest=? AND disabled=0 AND (expires_at IS NULL OR expires_at>unixepoch())")
        .bind_refs([&D1Type::Text(&digest)])?
        .first(None)
        .await?;
    let Some(owner) = owner.filter(|owner| owner.client.is_none()) else {
        return Ok(Some(respond(
            &json!({"error":"A valid workspace management key is required"}),
            401,
        )?));
    };
    let agency = owner.agency;
    let method = req.method();
    let id = if path == PREFIX {
        None
    } else {
        match path.strip_prefix("/scim/v2/Users/") {
            Some(value)
                if value.len() == 36
                    && value.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') =>
            {
                Some(value.to_owned())
            }
            _ => {
                return Ok(Some(respond(
                    &json!({"error":"Unknown SCIM resource"}),
                    404,
                )?));
            }
        }
    };
    if id.is_none() && method == Method::Get {
        let rows = db.prepare("SELECT id,user_name,active,created_at,updated_at FROM scim_users WHERE agency=? ORDER BY created_at,id")
            .bind_refs([&D1Type::Text(&agency)])?.all().await?.results::<Value>()?;
        let resources: Vec<Value> = rows.into_iter().map(scim_representation).collect();
        let count = resources.len();
        return Ok(Some(respond(
            &json!({"schemas":["urn:ietf:params:scim:api:messages:2.0:ListResponse"],"totalResults":count,"startIndex":1,"itemsPerPage":count,"Resources":resources}),
            200,
        )?));
    }
    if id.is_none() && method == Method::Post {
        let body: Value = req.json().await.unwrap_or(Value::Null);
        let (username, active) = match validate_scim_user(&body) {
            Ok(value) => value,
            Err(error) => return Ok(Some(respond(&error.body, error.status)?)),
        };
        let mut random = [0_u8; 16];
        if getrandom::getrandom(&mut random).is_err() {
            return Ok(Some(respond(
                &json!({"error":"Secure SCIM user ID generation is unavailable"}),
                503,
            )?));
        }
        random[6] = (random[6] & 0x0f) | 0x40;
        random[8] = (random[8] & 0x3f) | 0x80;
        let raw = hex(&random);
        let id = format!(
            "{}-{}-{}-{}-{}",
            &raw[0..8],
            &raw[8..12],
            &raw[12..16],
            &raw[16..20],
            &raw[20..32]
        );
        let result = db
            .prepare("INSERT INTO scim_users(id,agency,user_name,active) VALUES(?,?,?,?)")
            .bind_refs([
                &D1Type::Text(&id),
                &D1Type::Text(&agency),
                &D1Type::Text(&username),
                &D1Type::Integer(if active { 1 } else { 0 }),
            ])?
            .run()
            .await;
        if let Err(error) = result {
            if error.to_string().contains("UNIQUE constraint") {
                return Ok(Some(respond(
                    &json!({"error":"A user with this userName already exists"}),
                    409,
                )?));
            }
            return Err(error);
        }
        let row: Option<Value> = db.prepare("SELECT id,user_name,active,created_at,updated_at FROM scim_users WHERE id=? AND agency=?")
            .bind_refs([&D1Type::Text(&id), &D1Type::Text(&agency)])?.first(None).await?;
        return Ok(Some(respond(
            &scim_representation(row.unwrap_or(Value::Null)),
            201,
        )?));
    }
    let Some(id) = id else {
        return Ok(Some(respond(&json!({"error":"Use GET or POST"}), 405)?));
    };
    let row: Option<Value> = db.prepare("SELECT id,user_name,active,created_at,updated_at FROM scim_users WHERE id=? AND agency=?")
        .bind_refs([&D1Type::Text(&id), &D1Type::Text(&agency)])?.first(None).await?;
    if row.is_none() {
        return Ok(Some(respond(&json!({"error":"Unknown SCIM user"}), 404)?));
    }
    if method == Method::Get {
        return Ok(Some(respond(
            &scim_representation(row.unwrap_or(Value::Null)),
            200,
        )?));
    }
    if method == Method::Delete {
        db.prepare("DELETE FROM scim_users WHERE id=? AND agency=?")
            .bind_refs([&D1Type::Text(&id), &D1Type::Text(&agency)])?
            .run()
            .await?;
        return Ok(Some(Response::empty()?.with_status(204)));
    }
    if method == Method::Patch {
        let body: Value = req.json().await.unwrap_or(Value::Null);
        let active = match validate_scim_active_patch(&body) {
            Ok(value) => value,
            Err(error) => return Ok(Some(respond(&error.body, error.status)?)),
        };
        db.prepare("UPDATE scim_users SET active=?,updated_at=unixepoch() WHERE id=? AND agency=?")
            .bind_refs([
                &D1Type::Integer(if active { 1 } else { 0 }),
                &D1Type::Text(&id),
                &D1Type::Text(&agency),
            ])?
            .run()
            .await?;
        let row: Option<Value> = db.prepare("SELECT id,user_name,active,created_at,updated_at FROM scim_users WHERE id=? AND agency=?")
            .bind_refs([&D1Type::Text(&id), &D1Type::Text(&agency)])?.first(None).await?;
        return Ok(Some(respond(
            &scim_representation(row.unwrap_or(Value::Null)),
            200,
        )?));
    }
    Ok(Some(respond(
        &json!({"error":"Use GET, PATCH or DELETE"}),
        405,
    )?))
}

fn scim_representation(row: Value) -> Value {
    let id = row.get("id").cloned().unwrap_or(Value::Null);
    json!({"schemas":["urn:ietf:params:scim:schemas:core:2.0:User"],"id":id,
        "userName":row.get("user_name").cloned().unwrap_or(Value::Null),
        "active":row.get("active").and_then(Value::as_i64).unwrap_or(0) != 0,
        "meta":{"resourceType":"User","created":row.get("created_at").cloned().unwrap_or(Value::Null),
            "lastModified":row.get("updated_at").cloned().unwrap_or(Value::Null),
            "location":format!("/scim/v2/Users/{}",id.as_str().unwrap_or_default())}})
}

#[cfg(target_arch = "wasm32")]
async fn checkout_route(
    req: &mut worker::Request,
    env: &worker::Env,
    path: &str,
) -> worker::Result<Option<worker::Response>> {
    use worker::*;
    if !matches!(path, "/v1/checkout" | "/v1/auto-topup") {
        return Ok(None);
    }
    let failure = |body: Value, status| {
        Response::from_json(&body).map(|response| response.with_status(status))
    };
    let owner_agency: Option<String>;
    let owner_client: Option<String>;
    let db = env.d1("DB")?;
    if let Some(authorization) = req.headers().get("Authorization")? {
        let token = authorization.strip_prefix("Bearer ").unwrap_or_default();
        let valid_key = token.strip_prefix("ch_").is_some_and(|hex| {
            hex.len() == 64
                && hex
                    .bytes()
                    .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
        });
        let owner: Option<KeyOwner> = if valid_key {
            let digest = key_digest(token);
            db.prepare("SELECT agency,client,expires_at,disabled FROM channel_keys WHERE digest=? AND disabled=0 AND (expires_at IS NULL OR expires_at>unixepoch())")
                .bind_refs([&D1Type::Text(&digest)])?
                .first(None)
                .await?
        } else {
            None
        };
        let Some(owner) = owner else {
            let mut response = failure(json!({"error":"Invalid client key"}), 401)?;
            response.headers_mut().set("Cache-Control", "no-store")?;
            return Ok(Some(response));
        };
        let addresses: Option<String> = db
            .prepare("SELECT addresses FROM workspace_ip_rules WHERE agency=?")
            .bind_refs([&D1Type::Text(&owner.agency)])?
            .first(Some("addresses"))
            .await?;
        if let Some(addresses) = addresses {
            let request_ip = req
                .headers()
                .get("CF-Connecting-IP")?
                .and_then(|ip| ip.parse::<std::net::IpAddr>().ok())
                .map(|ip| ip.to_string());
            let allowed: Vec<String> = serde_json::from_str(&addresses).unwrap_or_default();
            if request_ip.is_none_or(|ip| !allowed.iter().any(|allowed| allowed == &ip)) {
                let mut response = failure(json!({"error":"Invalid client key"}), 401)?;
                response.headers_mut().set("Cache-Control", "no-store")?;
                return Ok(Some(response));
            }
        }
        owner_agency = Some(owner.agency);
        owner_client = owner.client;
    } else {
        let cookie = req.headers().get("Cookie")?;
        let Some(token) = session_token_from_cookie(cookie.as_deref()) else {
            let mut response = failure(json!({"error":"Invalid client key"}), 401)?;
            response.headers_mut().set("Cache-Control", "no-store")?;
            return Ok(Some(response));
        };
        let session_digest = key_digest(token);
        let account: Option<String> = db
            .prepare("SELECT agency FROM sessions WHERE digest=? AND expires>unixepoch()")
            .bind_refs([&D1Type::Text(&session_digest)])?
            .first(Some("agency"))
            .await?;
        let Some(account) = account else {
            let mut response = failure(json!({"error":"Invalid client key"}), 401)?;
            response.headers_mut().set("Cache-Control", "no-store")?;
            return Ok(Some(response));
        };
        let selected: Option<String> = db
            .prepare("SELECT s.agency FROM workspace_selection s WHERE s.session=? AND (EXISTS(SELECT 1 FROM account_workspaces w WHERE w.agency=s.agency AND w.account=?) OR EXISTS(SELECT 1 FROM workspace_members wm WHERE wm.workspace_agency=s.agency AND wm.member_agency=?))")
            .bind_refs([
                &D1Type::Text(&session_digest),
                &D1Type::Text(&account),
                &D1Type::Text(&account),
            ])?
            .first(Some("agency"))
            .await?;
        if let Some(selected_agency) = selected.as_deref() {
            let role: Option<String> = db
                .prepare("SELECT role FROM workspace_members WHERE workspace_agency=? AND member_agency=?")
                .bind_refs([
                    &D1Type::Text(selected_agency),
                    &D1Type::Text(&account),
                ])?
                .first(Some("role"))
                .await?;
            if role
                .as_deref()
                .is_some_and(|role| !workspace_role_can_checkout(role))
            {
                let mut response =
                    failure(json!({"error":"Workspace billing role required"}), 403)?;
                response.headers_mut().set("Cache-Control", "no-store")?;
                return Ok(Some(response));
            }
        }
        owner_agency = Some(selected.unwrap_or(account));
        owner_client = None;
    }
    let (Some(agency), client) = (owner_agency, owner_client) else {
        let mut response = failure(json!({"error":"Invalid client key"}), 401)?;
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    };
    if client.is_some() {
        let mut response = failure(json!({"error":"Workspace access required"}), 403)?;
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    }
    billing::handle(req, env, &db, &agency, path)
        .await
        .map(Some)
}

#[cfg(target_arch = "wasm32")]
async fn fixture_chat(
    ctx: &worker::Context,
    req: &mut worker::Request,
    env: &worker::Env,
    path: &str,
) -> worker::Result<Option<worker::Response>> {
    use worker::*;
    if !matches!(
        path,
        "/v1/extractions"
            | "/v1/messages/preview"
            | "/v1/responses/preview"
            | "/v1/routing/preview"
            | "/v1/chat/completions"
            | "/v1/embeddings/preview"
            | "/v1/embeddings"
            | "/v1/messages"
            | "/v1/responses"
    ) {
        return Ok(None);
    }
    if req.method() != Method::Post {
        let mut response = Response::from_json(&json!({"error":"Use POST"}))?.with_status(405);
        response.headers_mut().set("Allow", "POST")?;
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    }
    let body: Value = match req.json().await {
        Ok(body) => body,
        Err(_) => {
            let mut response =
                Response::from_json(&json!({"error":"Expected valid JSON"}))?.with_status(400);
            response.headers_mut().set("Cache-Control", "no-store")?;
            return Ok(Some(response));
        }
    };

    if matches!(path, "/v1/messages/preview" | "/v1/responses/preview") {
        return match compat::request(path.trim_end_matches("/preview"), &body) {
            Ok(chat) => inference(ctx, req, env, path, chat).await,
            Err(e) => exports::reply(400, json!({"error":e})).map(Some),
        };
    }
    if matches!(path, "/v1/messages" | "/v1/responses") {
        let limit = body["max_output_tokens"].as_u64();
        let mut response = match compat::request(path, &body) {
            Ok(chat) => inference(ctx, req, env, path, chat).await?.unwrap(),
            Err(e) => Response::from_json(&json!({"error":e}))?.with_status(400),
        };
        if response.headers().get("content-type")?.as_deref() == Some("text/event-stream") {
            return Ok(Some(response));
        }
        let status = response.status_code();
        let raw: Value = response.json().await?;
        let receipts = raw.get("tool_receipts").cloned();
        let mut data = compat::reply(path, status, raw, limit, Date::now().as_millis() / 1000);
        if let Some(receipts) = receipts {
            data["tool_receipts"] = receipts;
        }
        let invalid_call = data["code"] == "invalid_provider_tool_call";
        let status = if invalid_call { 502 } else { status };
        let mut out = Response::from_json(&data)?.with_status(status);
        for name in ["x-channel-request-id", "retry-after", "x-should-retry"] {
            if let Some(v) = response.headers().get(name)? {
                out.headers_mut().set(name, &v)?;
            }
        }
        if invalid_call {
            out.headers_mut().set("x-should-retry", "false")?;
        }
        out.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(out));
    }
    inference(ctx, req, env, path, body).await
}

#[cfg(target_arch = "wasm32")]
async fn inference(
    ctx: &worker::Context,
    req: &worker::Request,
    env: &worker::Env,
    path: &str,
    body: Value,
) -> worker::Result<Option<worker::Response>> {
    dispatch(ctx, req, env, path, body, true).await
}

#[cfg(target_arch = "wasm32")]
async fn dispatch(
    ctx: &worker::Context,
    req: &worker::Request,
    env: &worker::Env,
    path: &str,
    body: Value,
    hosted: bool,
) -> worker::Result<Option<worker::Response>> {
    use worker::*;
    let auth = req.headers().get("Authorization")?;
    let Some(token) = (match auth {
        Some(header) => header.strip_prefix("Bearer ").map(str::to_owned),
        None if path.starts_with("/v1/messages") => req.headers().get("x-api-key")?,
        _ => None,
    }) else {
        let mut response =
            Response::from_json(&json!({"error":"A valid Channel key is required"}))?
                .with_status(401);
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    };
    let Some(key_hex) = token.strip_prefix("ch_") else {
        let mut response =
            Response::from_json(&json!({"error":"A valid Channel key is required"}))?
                .with_status(401);
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    };
    if key_hex.len() != 64 || !key_hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        let mut response =
            Response::from_json(&json!({"error":"A valid Channel key is required"}))?
                .with_status(401);
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    }
    let digest = key_digest(&token);
    let db = env.d1("DB")?;
    let owner: Option<KeyOwner> = db
        .prepare("SELECT agency,client,expires_at,disabled FROM channel_keys WHERE digest=? AND disabled=0 AND (expires_at IS NULL OR expires_at>unixepoch())")
        .bind_refs([&D1Type::Text(&digest)])?
        .first(None)
        .await?;
    let Some(owner) = owner else {
        let mut response =
            Response::from_json(&json!({"error":"A valid Channel key is required"}))?
                .with_status(401);
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    };
    let Some(client) = owner.client.as_deref() else {
        let mut response = Response::from_json(&json!({"error":"Use a client key for inference"}))?
            .with_status(403);
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    };

    if path == "/v1/extractions" {
        return Box::pin(extraction::handle(ctx, req, env, &body))
            .await
            .map(Some);
    }
    let mut body = body;
    if !path.starts_with("/v1/embeddings") {
        if let Some(r) = presets::apply(&db, &owner.agency, &mut body).await? {
            return Ok(Some(r));
        }
    }
    let direct = !matches!(
        body["model"].as_str(),
        Some("channel/free" | "channel/test-fixture")
    );
    if path.starts_with("/v1/embeddings")
        != matches!(
            body["model"].as_str(),
            Some(embeddings::MODEL | "openai/text-embedding-3-small")
        )
    {
        return Ok(Some(
            Response::from_json(&json!({"error":"Invalid model for endpoint"}))?.with_status(400),
        ));
    }
    if !direct && path.ends_with("/preview") {
        return exports::reply(400, json!({"error":"Preview requires a connected model"}))
            .map(Some);
    }
    if !direct && let Err(error) = fixture_chat_request(&body) {
        let mut response = Response::from_json(&error.body)?.with_status(error.status);
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    }
    if direct {
        let zone = if hosted && !path.starts_with("/v1/embeddings") {
            match datetime::prepare(&mut body) {
                Ok(z) => z,
                Err(e) => return exports::reply(400, json!({"error":e})).map(Some),
            }
        } else {
            None
        };
        let first = live::chat(
            ctx,
            path,
            req,
            env,
            &db,
            &owner.agency,
            client,
            &digest,
            &body,
            path.ends_with("/preview"),
        )
        .await?;
        if let Some(zone) = zone {
            return Box::pin(datetime::finish(ctx, req, env, path, zone, body, first))
                .await
                .map(Some);
        }
        return Ok(Some(first));
    }
    if let Some(error) = free_route_unavailable(&body) {
        let mut response = Response::from_json(&error.body)?.with_status(error.status);
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    }
    if env
        .var("CHANNEL_FIXTURE_MODE")
        .ok()
        .map(|value| value.to_string())
        .as_deref()
        != Some("enabled")
    {
        let mut response =
            Response::from_json(&json!({"error":"No Rust provider adapter is configured"}))?
                .with_status(503);
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    }
    let mut random = [0u8; 16];
    if getrandom::getrandom(&mut random).is_err() {
        let mut response =
            Response::from_json(&json!({"error":"Secure request ID generation is unavailable"}))?
                .with_status(503);
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    }
    let request_id = format!("fixture_{}", hex(&random));
    // The fixture has a deterministic 1 micro-GBP maximum and 1 micro-GBP
    // settlement. No provider/network call occurs in this path.
    if let Err(error) =
        reserve_request(&db, &request_id, &owner.agency, client, 1, Some(&digest)).await
    {
        if let Some(error) = reservation_error(&error.to_string()) {
            let mut response = Response::from_json(&error.body)?.with_status(error.status);
            response.headers_mut().set("Cache-Control", "no-store")?;
            return Ok(Some(response));
        }
        return Err(error);
    }
    if fixture_failure_requested(&body) {
        if let Err(error) = settle_request(&db, &request_id, 0).await {
            let mut response = Response::from_json(&json!({
                "error":"Synthetic provider failure could not be reconciled",
                "request":request_id,
                "billing_status":"pending",
                "synthetic":true
            }))?
            .with_status(503);
            response.headers_mut().set("Cache-Control", "no-store")?;
            response.headers_mut().set("x-should-retry", "false")?;
            let _ = error;
            return Ok(Some(response));
        }
        let mut response = Response::from_json(&json!({
            "error":{
                "message":"Synthetic fixture provider failure",
                "type":"fixture_error",
                "code":"fixture_provider_failure"
            },
            "request":request_id,
            "billing_status":"released",
            "receipt":{"request":request_id,"provider":"fixture","micro_gbp":0,"synthetic":true}
        }))?
        .with_status(502);
        response.headers_mut().set("Cache-Control", "no-store")?;
        response.headers_mut().set("x-should-retry", "false")?;
        return Ok(Some(response));
    }
    if let Err(error) = settle_request(&db, &request_id, 1).await {
        let mut response = Response::from_json(&json!({
            "error":"Fixture result was not returned because settlement failed",
            "request":request_id,
            "billing_status":"pending"
        }))?
        .with_status(503);
        response.headers_mut().set("Cache-Control", "no-store")?;
        response.headers_mut().set("x-should-retry", "false")?;
        let _ = error;
        return Ok(Some(response));
    }
    let created = Date::now().as_millis() / 1_000;
    let result = json!({
        "id":request_id,
        "object":"chat.completion",
        "created":created,
        "model":"channel/test-fixture",
        "choices":[{"index":0,"message":{"role":"assistant","content":"fixture response"},"finish_reason":"stop"}],
        "usage":{"prompt_tokens":1,"completion_tokens":1,"total_tokens":2},
        "channel":{"request":request_id,"provider":"fixture","micro_gbp":1,"billing_status":"settled","synthetic":true}
    });
    let mut response = Response::from_json(&result)?;
    response.headers_mut().set("Cache-Control", "no-store")?;
    Ok(Some(response))
}

/// Read the optional lifetime cap from a create-key JSON body.
/// Omitted and explicit null values both mean uncapped. JSON numbers must be
/// exact non-negative JavaScript-safe integers so Rust and the existing API
/// agree on the persisted D1 value.
fn key_spend_cap(body: &Value) -> Result<Option<i64>, ApiResponse> {
    const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;
    let Some(value) = body.get("limit_micro_gbp") else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(None);
    }
    let Some(cap) = value.as_i64() else {
        return Err(ApiResponse {
            status: 400,
            body: json!({"error":"Supply a non-negative safe integer for spend cap"}),
            allow: None,
        });
    };
    if !(0..=MAX_SAFE_INTEGER).contains(&cap) {
        return Err(ApiResponse {
            status: 400,
            body: json!({"error":"Supply a non-negative safe integer for spend cap"}),
            allow: None,
        });
    }
    Ok(Some(cap))
}

#[derive(Clone, Copy, Debug)]
enum ExpiryUpdate {
    Relative(i64),
    Absolute(i64),
    Clear,
}

fn key_expiry(body: &Value, now: i64) -> Result<(Option<i64>, Option<i64>), ApiResponse> {
    let days = match body.get("days") {
        None => None,
        Some(value) => match value.as_u64().filter(|days| (1..=365).contains(days)) {
            Some(days) => Some(days as i64 * 86_400),
            None => {
                return Err(ApiResponse {
                    status: 400,
                    body: json!({"error":"Choose 1 to 365 days"}),
                    allow: None,
                });
            }
        },
    };
    if days.is_some() && body.get("expires_at").is_some() {
        return Err(ApiResponse {
            status: 400,
            body: json!({"error":"Use either days or a future UTC expires_at (YYYY-MM-DDTHH:mm:ssZ) within 365 days"}),
            allow: None,
        });
    }
    let timestamp = match body.get("expires_at") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) => {
            let parsed = chrono::DateTime::parse_from_rfc3339(value).ok();
            match parsed.filter(|date| {
                date.to_rfc3339_opts(chrono::SecondsFormat::Secs, true) == *value
                    && date.timestamp() > now
                    && date.timestamp() <= now + 365 * 86_400
            }) {
                Some(date) if days.is_none() => Some(date.timestamp()),
                _ => {
                    return Err(ApiResponse {
                        status: 400,
                        body: json!({"error":"Use either days or a future UTC expires_at (YYYY-MM-DDTHH:mm:ssZ) within 365 days"}),
                        allow: None,
                    });
                }
            }
        }
        Some(_) => {
            return Err(ApiResponse {
                status: 400,
                body: json!({"error":"Use either days or a future UTC expires_at (YYYY-MM-DDTHH:mm:ssZ) within 365 days"}),
                allow: None,
            });
        }
    };
    Ok((timestamp, days))
}

fn key_expiry_update(
    body: &Value,
    allow_absolute: bool,
    now: i64,
) -> Result<Option<ExpiryUpdate>, ApiResponse> {
    if body.get("days").is_none() && body.get("expires_at").is_none() {
        return Ok(None);
    }
    if !allow_absolute && body.get("expires_at").is_some() {
        return Err(ApiResponse {
            status: 400,
            body: json!({"error":"Key updates accept days and disabled; PATCH also accepts expires_at."}),
            allow: None,
        });
    }
    match key_expiry(body, now)? {
        (Some(timestamp), None) => Ok(Some(ExpiryUpdate::Absolute(timestamp))),
        (None, Some(seconds)) => Ok(Some(ExpiryUpdate::Relative(seconds))),
        (None, None) if body.get("expires_at").is_some() => Ok(Some(ExpiryUpdate::Clear)),
        (None, None) => Ok(None),
        _ => unreachable!("key_expiry guarantees mutually exclusive expiry values"),
    }
}

#[cfg(target_arch = "wasm32")]
async fn key_introspection(
    req: &worker::Request,
    env: &worker::Env,
    path: &str,
) -> worker::Result<Option<worker::Response>> {
    use worker::*;
    if path != "/v1/key" {
        return Ok(None);
    }
    let Some(route_error) = check_api_key(
        &req.method().to_string(),
        path,
        req.headers().get("Authorization")?.as_deref(),
    ) else {
        return Ok(None);
    };
    if route_error.status != 204 {
        let mut response = Response::from_json(&route_error.body)?.with_status(route_error.status);
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    }
    let token = req
        .headers()
        .get("Authorization")?
        .and_then(|header| header.strip_prefix("Bearer ").map(str::to_owned))
        .expect("validated bearer key");
    let digest = key_digest(&token);
    let db = env.d1("DB")?;
    let digest_param = D1Type::Text(&digest);
    let owner: Option<KeyOwner> = db
        .prepare("SELECT agency,client,expires_at,disabled FROM channel_keys WHERE digest=? AND (expires_at IS NULL OR expires_at>unixepoch())")
        .bind_refs([&digest_param])?
        .first(None)
        .await?;
    let Some(owner) = owner else {
        let mut response =
            Response::from_json(&json!({"error":"A valid Channel key is required"}))?
                .with_status(401);
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    };
    if owner.disabled != 0 {
        let mut response =
            Response::from_json(&json!({"error":"A valid Channel key is required"}))?
                .with_status(401);
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    }

    let allowed: Option<String> = db
        .prepare("SELECT addresses FROM workspace_ip_rules WHERE agency=?")
        .bind_refs([&D1Type::Text(&owner.agency)])?
        .first(Some("addresses"))
        .await?;
    if let Some(allowed) = allowed {
        let request_ip = req
            .headers()
            .get("CF-Connecting-IP")?
            .and_then(|ip| ip.parse::<std::net::IpAddr>().ok())
            .map(|ip| ip.to_string());
        let ips: Vec<String> = serde_json::from_str(&allowed).unwrap_or_default();
        if request_ip.is_none_or(|request_ip| !ips.iter().any(|ip| ip == &request_ip)) {
            let mut response =
                Response::from_json(&json!({"error":"A valid Channel key is required"}))?
                    .with_status(401);
            response.headers_mut().set("Cache-Control", "no-store")?;
            return Ok(Some(response));
        }
    }

    db.prepare("UPDATE channel_keys SET last_seen=unixepoch() WHERE digest=? AND (last_seen IS NULL OR last_seen<unixepoch()-3600)")
        .bind_refs([&digest_param])?
        .run()
        .await?;
    let expires_at = owner.expires_at.and_then(|seconds| {
        chrono::DateTime::from_timestamp(seconds, 0)
            .map(|time| time.to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
    });
    let client = owner.client;
    let body = json!({"data":{
        "client":client,
        "scope":if client.is_some() {"client"} else {"workspace"},
        "is_management_key":client.is_none(),
        "expires_at":expires_at
    }});
    let mut response = Response::from_json(&body)?;
    response.headers_mut().set("Cache-Control", "no-store")?;
    Ok(Some(response))
}

#[cfg(target_arch = "wasm32")]
async fn session_workspace(db: &worker::D1Database, token: &str) -> worker::Result<Option<String>> {
    use worker::D1Type;
    let digest = key_digest(token);
    db.prepare(
        "SELECT coalesce(w.agency,s.agency) AS agency FROM sessions s
            LEFT JOIN workspace_selection x ON x.session=s.digest
            LEFT JOIN account_workspaces w ON w.agency=x.agency AND w.account=s.agency
            WHERE s.digest=? AND s.expires>unixepoch()",
    )
    .bind_refs([&D1Type::Text(&digest)])?
    .first::<String>(Some("agency"))
    .await
}

#[cfg(target_arch = "wasm32")]
async fn key_management(
    req: &mut worker::Request,
    env: &worker::Env,
    path: &str,
) -> worker::Result<Option<worker::Response>> {
    use worker::*;
    if path == "/v1/account/privacy" {
        return policy::privacy(req, &env.d1("DB")?).await.map(Some);
    }
    if !matches!(
        path,
        "/v1/clients" | "/v1/statement" | "/v1/activity" | "/v1/credits" | "/v1/support"
    ) && !history::matches(path)
        && !policy::matches(path)
        && !destinations::matches(path)
        && !files::matches(path)
        && !hosting::matches(path)
        && path != "/v1/routing/settings"
        && path != "/v1/rankings"
        && path != "/v1/presets"
        && path != "/v1/batches"
        && !path.starts_with("/v1/batches/")
        && !path.starts_with("/v1/presets/")
        && path != "/v1/keys"
        && !path.starts_with("/v1/keys/")
    {
        return Ok(None);
    }

    let method = req.method().to_string();
    let is_collection = matches!(
        path,
        "/v1/keys"
            | "/v1/clients"
            | "/v1/statement"
            | "/v1/activity"
            | "/v1/credits"
            | "/v1/support"
    );
    if matches!(path, "/v1/credits" | "/v1/activity" | "/v1/statement") && method != "GET" {
        let mut response = Response::from_json(&json!({"error":"Use GET"}))?.with_status(405);
        response.headers_mut().set("Allow", "GET")?;
        return Ok(Some(response));
    }
    if (is_collection && !matches!(method.as_str(), "GET" | "POST"))
        || (!is_collection
            && !hosting::matches(path)
            && !policy::matches(path)
            && !matches!(method.as_str(), "GET" | "POST" | "PATCH" | "DELETE"))
    {
        let mut response = Response::from_json(&json!({"error":"Use GET, POST, PATCH or DELETE"}))?
            .with_status(405);
        response.headers_mut().set(
            "Allow",
            if is_collection {
                "GET, POST"
            } else {
                "GET, POST, PATCH, DELETE"
            },
        )?;
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    }

    let unauthorized = || -> worker::Result<Response> {
        let mut response =
            Response::from_json(&json!({"error":"A valid Channel key is required"}))?;
        response.headers_mut().set("Cache-Control", "no-store")?;
        Ok(response.with_status(401))
    };
    let db = env.d1("DB")?;
    let owner = if req.headers().get("Authorization")?.is_none() {
        let cookie = req.headers().get("Cookie")?;
        let Some(token) = session_token_from_cookie(cookie.as_deref()) else {
            return Ok(Some(unauthorized()?));
        };

        let Some(agency) = session_workspace(&db, token).await? else {
            return Ok(Some(unauthorized()?));
        };
        KeyOwner {
            agency,
            client: None,
            expires_at: None,
            disabled: 0,
        }
    } else {
        let Some(token) = req
            .headers()
            .get("Authorization")?
            .and_then(|header| header.strip_prefix("Bearer ").map(str::to_owned))
        else {
            return Ok(Some(unauthorized()?));
        };
        let Some(key_hex) = token.strip_prefix("ch_") else {
            return Ok(Some(unauthorized()?));
        };
        if key_hex.len() != 64 || !key_hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Ok(Some(unauthorized()?));
        }

        let digest = key_digest(&token);

        let owner: Option<KeyOwner> = db
        .prepare("SELECT agency,client,expires_at,disabled FROM channel_keys WHERE digest=? AND (expires_at IS NULL OR expires_at>unixepoch())")
        .bind_refs([&D1Type::Text(&digest)])?
        .first(None)
        .await?;
        let Some(owner) = owner else {
            return Ok(Some(unauthorized()?));
        };
        if owner.disabled != 0 {
            return Ok(Some(unauthorized()?));
        }
        let allowed: Option<String> = db
            .prepare("SELECT addresses FROM workspace_ip_rules WHERE agency=?")
            .bind_refs([&D1Type::Text(&owner.agency)])?
            .first(Some("addresses"))
            .await?;
        if let Some(allowed) = allowed {
            let request_ip = req
                .headers()
                .get("CF-Connecting-IP")?
                .and_then(|ip| ip.parse::<std::net::IpAddr>().ok())
                .map(|ip| ip.to_string());
            let ips: Vec<String> = serde_json::from_str(&allowed).unwrap_or_default();
            if request_ip.is_none_or(|request_ip| !ips.iter().any(|ip| ip == &request_ip)) {
                return Ok(Some(unauthorized()?));
            }
        }
        db.prepare("UPDATE channel_keys SET last_seen=unixepoch() WHERE digest=? AND (last_seen IS NULL OR last_seen<unixepoch()-3600)").bind_refs([&D1Type::Text(&digest)])?.run().await?;
        owner
    };
    if history::matches(path) {
        return history::handle(req, &db, &owner, path).await.map(Some);
    }
    if path == "/v1/batches" || path.starts_with("/v1/batches/") {
        return batches::handle(req, &db, &owner, path).await.map(Some);
    }
    if path == "/v1/statement" {
        return exports::statement(req, &db, &owner).await.map(Some);
    } else if path == "/v1/rankings" {
        return exports::rankings(req, &db).await.map(Some);
    }
    if owner.client.is_some() {
        let mut response = Response::from_json(&json!({"error":"Use a workspace management key"}))?
            .with_status(403);
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    }

    if policy::matches(path) {
        return policy::handle(req, &db, env, &owner.agency, path)
            .await
            .map(Some);
    }
    if path == "/v1/routing/settings" {
        return live::manage(req, env, &db, &owner.agency).await.map(Some);
    }
    if destinations::matches(path) {
        return destinations::handle(req, &db, &owner.agency, path)
            .await
            .map(Some);
    }
    if hosting::matches(path) {
        return hosting::handle(req, &db, env, &owner.agency, path)
            .await
            .map(Some);
    }
    if files::matches(path) {
        return files::handle(req, &db, &owner.agency, path).await.map(Some);
    }
    if path == "/v1/presets" || path.starts_with("/v1/presets/") {
        return presets::manage(req, &db, &owner.agency, path)
            .await
            .map(Some);
    }
    if path == "/v1/credits" {
        return exports::credits(&db, &owner.agency).await.map(Some);
    }
    if path == "/v1/support" {
        return exports::support(req, &db, &owner.agency).await.map(Some);
    }
    if path == "/v1/activity" {
        return exports::activity(req, &db, &owner.agency).await.map(Some);
    }
    if path == "/v1/clients" {
        return exports::clients(req, &db, &owner.agency).await.map(Some);
    }
    if is_collection && method == "GET" {
        let url = req.url()?;
        let offsets: Vec<String> = url
            .query_pairs()
            .filter(|(name, _)| name == "offset")
            .map(|(_, value)| value.into_owned())
            .collect();
        let offset = offsets.first().map(String::as_str).unwrap_or("0");
        let parsed = offset.parse::<u64>();
        if offsets.len() > 1
            || offset.is_empty()
            || !offset.bytes().all(|byte| byte.is_ascii_digit())
            || parsed.is_err()
            || parsed
                .as_ref()
                .is_ok_and(|value| *value > 9_007_199_254_740_991)
        {
            let mut response =
                Response::from_json(&json!({"error":"Supply one non-negative integer offset"}))?
                    .with_status(400);
            response.headers_mut().set("Cache-Control", "no-store")?;
            return Ok(Some(response));
        }
        let offset_value = parsed.expect("validated offset") as f64;
        let rows = db
            .prepare(include_str!("key-list.sql"))
            .bind_refs([&D1Type::Text(&owner.agency), &D1Type::Real(offset_value)])?
            .all()
            .await?
            .results::<Value>()?;
        let mut response = Response::from_json(&json!({"data":rows}))?;
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    }

    if is_collection && method == "POST" {
        let body: Value = req.json().await.unwrap_or(Value::Null);
        if !body.is_object()
            || body.as_object().is_some_and(|object| {
                object.keys().any(|field| {
                    !["client", "days", "expires_at", "limit_micro_gbp"].contains(&field.as_str())
                })
            })
        {
            let mut response = Response::from_json(
                &json!({"error":"Key creation accepts client, days, expires_at and limit_micro_gbp."}),
            )?
            .with_status(400);
            response.headers_mut().set("Cache-Control", "no-store")?;
            return Ok(Some(response));
        }
        let Some(client) = body
            .get("client")
            .and_then(Value::as_str)
            .filter(|name| !name.trim().is_empty())
        else {
            let mut response =
                Response::from_json(&json!({"error":"Supply an existing client name"}))?
                    .with_status(400);
            response.headers_mut().set("Cache-Control", "no-store")?;
            return Ok(Some(response));
        };
        let cap = match key_spend_cap(&body) {
            Ok(cap) => cap,
            Err(error) => {
                let mut response = Response::from_json(&error.body)?.with_status(error.status);
                response.headers_mut().set("Cache-Control", "no-store")?;
                return Ok(Some(response));
            }
        };
        let now = (Date::now().as_millis() / 1_000) as i64;
        let (expires_at, days_seconds) = match key_expiry(&body, now) {
            Ok(expiry) => expiry,
            Err(error) => {
                let mut response = Response::from_json(&error.body)?.with_status(error.status);
                response.headers_mut().set("Cache-Control", "no-store")?;
                return Ok(Some(response));
            }
        };

        let mut random = [0u8; 32];
        if getrandom::getrandom(&mut random).is_err() {
            return Response::from_json(&json!({"error":"Secure key generation is unavailable"}))
                .map(|response| Some(response.with_status(503)));
        }
        let key = format!("ch_{}", hex(&random));
        let new_digest = key_digest(&key);
        let cap_binding = cap.map_or(D1Type::Null, |value| D1Type::Real(value as f64));
        let result = db
            .prepare("INSERT INTO channel_keys(digest,agency,client,expires_at,limit_micro_gbp) SELECT ?,agency,client,COALESCE(?,unixepoch()+?),? FROM clients WHERE agency=? AND client=?")
            .bind_refs([
                &D1Type::Text(&new_digest),
                &expires_at.map_or(D1Type::Null, |value| D1Type::Real(value as f64)),
                &days_seconds.map_or(D1Type::Null, |value| D1Type::Integer(value as i32)),
                &cap_binding,
                &D1Type::Text(&owner.agency),
                &D1Type::Text(client),
            ])?
            .run()
            .await?;
        let changed = result.meta()?.and_then(|meta| meta.changes).unwrap_or(0);
        if changed == 0 {
            let mut response =
                Response::from_json(&json!({"error":"Unknown client"}))?.with_status(404);
            response.headers_mut().set("Cache-Control", "no-store")?;
            return Ok(Some(response));
        }
        let mut response = Response::from_json(&json!({
            "id":new_digest,
            "client":client,
            "key":key,
            "limit_micro_gbp":cap
        }))?
        .with_status(201);
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    }

    let id = path.trim_start_matches("/v1/keys/");
    if id.len() != 64
        || !id
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
    {
        let mut response =
            Response::from_json(&json!({"error":"Unknown client key"}))?.with_status(404);
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    }

    if method == "GET" {
        let record: Option<Value> = db
            .prepare(include_str!("key-detail.sql"))
            .bind_refs([&D1Type::Text(id), &D1Type::Text(&owner.agency)])?
            .first(None)
            .await?;
        let (body, status) = match record {
            Some(record) => (json!({"data":record}), 200),
            None => (json!({"error":"Unknown client key"}), 404),
        };
        let mut response = Response::from_json(&body)?.with_status(status);
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    }

    if matches!(method.as_str(), "POST" | "PATCH") {
        let body: Value = req.json().await.unwrap_or(Value::Null);
        let Some(object) = body.as_object() else {
            let mut response =
                Response::from_json(&json!({"error":"Key updates accept days and disabled; PATCH also accepts expires_at."}))?
                    .with_status(400);
            response.headers_mut().set("Cache-Control", "no-store")?;
            return Ok(Some(response));
        };
        let allowed_fields: &[&str] = if method == "PATCH" {
            &["days", "expires_at", "disabled"]
        } else {
            &["days", "disabled"]
        };
        if object
            .keys()
            .any(|field| !allowed_fields.contains(&field.as_str()))
            || object.is_empty()
        {
            let mut response =
                Response::from_json(&json!({"error":"Key updates accept days and disabled; PATCH also accepts expires_at."}))?
                    .with_status(400);
            response.headers_mut().set("Cache-Control", "no-store")?;
            return Ok(Some(response));
        }
        let disabled = match body.get("disabled") {
            None => None,
            Some(value) => match value.as_bool() {
                Some(disabled) => Some(disabled),
                None => {
                    let mut response =
                        Response::from_json(&json!({"error":"disabled must be a boolean"}))?
                            .with_status(400);
                    response.headers_mut().set("Cache-Control", "no-store")?;
                    return Ok(Some(response));
                }
            },
        };
        let expiry_update = match key_expiry_update(
            &body,
            method == "PATCH",
            (Date::now().as_millis() / 1_000) as i64,
        ) {
            Ok(update) => update,
            Err(error) => {
                let mut response = Response::from_json(&error.body)?.with_status(error.status);
                response.headers_mut().set("Cache-Control", "no-store")?;
                return Ok(Some(response));
            }
        };
        if let Some(expiry_update) = expiry_update {
            let clear = matches!(expiry_update, ExpiryUpdate::Clear);
            let (sql, expiry): (&str, D1Type) = match expiry_update {
                ExpiryUpdate::Relative(seconds) => (
                    "UPDATE channel_keys SET expires_at=unixepoch()+? WHERE digest=? AND agency=? AND client IS NOT NULL AND (expires_at IS NULL OR expires_at>unixepoch())",
                    D1Type::Integer(seconds as i32),
                ),
                ExpiryUpdate::Absolute(timestamp) => (
                    "UPDATE channel_keys SET expires_at=? WHERE digest=? AND agency=? AND client IS NOT NULL AND (expires_at IS NULL OR expires_at>unixepoch())",
                    D1Type::Real(timestamp as f64),
                ),
                ExpiryUpdate::Clear => (
                    "UPDATE channel_keys SET expires_at=NULL WHERE digest=? AND agency=? AND client IS NOT NULL AND (expires_at IS NULL OR expires_at>unixepoch())",
                    D1Type::Null,
                ),
            };
            let result = if clear {
                db.prepare(sql)
                    .bind_refs([&D1Type::Text(id), &D1Type::Text(&owner.agency)])?
                    .run()
                    .await?
            } else {
                db.prepare(sql)
                    .bind_refs([&expiry, &D1Type::Text(id), &D1Type::Text(&owner.agency)])?
                    .run()
                    .await?
            };
            if result.meta()?.and_then(|meta| meta.changes).unwrap_or(0) == 0 {
                let mut response = Response::from_json(&json!({"error":"Unknown or expired key"}))?
                    .with_status(404);
                response.headers_mut().set("Cache-Control", "no-store")?;
                return Ok(Some(response));
            }
        }
        if let Some(disabled) = disabled {
            let result = db
                .prepare("UPDATE channel_keys SET disabled=? WHERE digest=? AND agency=? AND client IS NOT NULL")
                .bind_refs([
                    &D1Type::Boolean(disabled),
                    &D1Type::Text(id),
                    &D1Type::Text(&owner.agency),
                ])?
                .run()
                .await?;
            if result.meta()?.and_then(|meta| meta.changes).unwrap_or(0) == 0 {
                let exists: Option<i32> = db
                    .prepare("SELECT 1 AS found FROM channel_keys WHERE digest=? AND agency=? AND client IS NOT NULL")
                    .bind_refs([&D1Type::Text(id), &D1Type::Text(&owner.agency)])?
                    .first(Some("found"))
                    .await?;
                if exists.is_none() {
                    let mut response =
                        Response::from_json(&json!({"error":"Unknown or expired key"}))?
                            .with_status(404);
                    response.headers_mut().set("Cache-Control", "no-store")?;
                    return Ok(Some(response));
                }
            }
        }
        let mut response = Response::from_json(&json!({"ok":true}))?;
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    }

    if method == "DELETE" {
        let result = db
            .prepare("DELETE FROM channel_keys WHERE agency=? AND digest=? AND client IS NOT NULL")
            .bind_refs([&D1Type::Text(&owner.agency), &D1Type::Text(id)])?
            .run()
            .await?;
        let changed = result.meta()?.and_then(|meta| meta.changes).unwrap_or(0);
        let (body, status) = if changed > 0 {
            (json!({"id":id,"revoked":true}), 200)
        } else {
            (json!({"error":"Unknown client key"}), 404)
        };
        let mut response = Response::from_json(&body)?.with_status(status);
        response.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(Some(response));
    }

    Ok(None)
}

#[cfg(target_arch = "wasm32")]
mod cloudflare {
    use super::{
        account_auth_route, account_workspaces_route, check_api_key, checkout_route,
        cors_origin_allowed, delegated_keys_route, external_users_route, fixture_chat,
        hosted_tools, key_introspection, key_management, model_discovery_route, openapi_route,
        scim_users_route, workspace_budget_route, workspace_members_route,
    };
    use worker::*;

    #[event(scheduled)]
    async fn scheduled(_event: ScheduledEvent, env: Env, _ctx: ScheduleContext) {
        if super::billing::sweep(&env).await.is_err() {
            console_error!("Channel scheduled reconciliation failed")
        }
    }

    #[event(fetch)]
    async fn fetch(mut req: Request, env: Env, _ctx: Context) -> Result<Response> {
        let url = req.url()?;
        let method = req.method().to_string();
        if matches!(method.as_str(), "POST" | "PUT" | "PATCH" | "DELETE")
            && let Some(origin) = req.headers().get("Origin")?
            && !cors_origin_allowed(&origin, &url.origin().ascii_serialization())
        {
            return Response::from_json(&serde_json::json!({"error": "Invalid origin"}))
                .map(|response| response.with_status(403));
        }
        if url.path() == "/auth/providers" || url.path().starts_with("/auth/oauth/") {
            return super::oauth::handle(&req, &env, &url).await;
        }
        if let Some(response) = account_auth_route(&mut req, &env, url.path()).await? {
            return Ok(response);
        }
        if let Some(response) = key_introspection(&req, &env, url.path()).await? {
            return Ok(response);
        }
        if let Some(route) = openapi_route(&method, url.path()) {
            let mut response = Response::from_json(&route.body)?.with_status(route.status);
            if let Some(allow) = route.allow {
                response.headers_mut().set("Allow", allow)?;
            }
            response.headers_mut().set("Cache-Control", "no-store")?;
            return Ok(response);
        }
        if let Some(response) = key_management(&mut req, &env, url.path()).await? {
            return Ok(response);
        }
        if let Some(response) = model_discovery_route(&req, &env, url.path()).await? {
            return Ok(response);
        }
        if let Some(response) = checkout_route(&mut req, &env, url.path()).await? {
            return Ok(response);
        }
        if let Some(response) = workspace_budget_route(&mut req, &env, url.path()).await? {
            return Ok(response);
        }
        if let Some(response) = workspace_members_route(&mut req, &env, url.path()).await? {
            return Ok(response);
        }
        if let Some(response) = account_workspaces_route(&mut req, &env, url.path()).await? {
            return Ok(response);
        }
        if let Some(response) = external_users_route(&mut req, &env, url.path()).await? {
            return Ok(response);
        }
        if let Some(response) = scim_users_route(&mut req, &env, url.path()).await? {
            return Ok(response);
        }
        if let Some(response) = delegated_keys_route(&mut req, &env, url.path()).await? {
            return Ok(response);
        }
        if let Some(response) = fixture_chat(&_ctx, &mut req, &env, url.path()).await? {
            return Ok(response);
        }
        let route = hosted_tools(&method, url.path()).or_else(|| {
            check_api_key(
                &method,
                url.path(),
                req.headers().get("Authorization").ok().flatten().as_deref(),
            )
        });
        let Some(route) = route else {
            return Response::from_json(&serde_json::json!({"error": "Unknown route"}))
                .map(|response| response.with_status(404));
        };
        let mut response = Response::from_json(&route.body)?.with_status(route.status);
        if let Some(allow) = route.allow {
            response.headers_mut().set("Allow", allow)?;
        }
        Ok(response)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_the_same_tool_as_the_detail_endpoint() {
        let list = hosted_tools("GET", "/v1/tools").unwrap();
        let detail = hosted_tools("GET", "/v1/tools/datetime").unwrap();
        assert_eq!(list.status, 200);
        assert_eq!(detail.status, 200);
        assert_eq!(list.body["data"][0], detail.body["data"]);
        assert_eq!(detail.body["data"]["type"], "openrouter:datetime");
    }

    #[test]
    fn model_discovery_never_lists_unconnected_models_as_callable() {
        let public = model_discovery_response("GET", "/v1/models").unwrap();
        assert_eq!(public.status, 200);
        assert_eq!(public.body["object"], "list");
        assert_eq!(public.body["data"], json!([]));
        assert_eq!(
            model_discovery_response("GET", "/v1/models/user")
                .unwrap()
                .body["data"],
            json!([])
        );
        assert_eq!(
            model_discovery_response("GET", "/v1/models/count")
                .unwrap()
                .body["data"]["count"],
            0
        );
        assert_eq!(
            model_discovery_response("GET", "/v1/providers")
                .unwrap()
                .body["data"],
            json!([])
        );
        let routers = model_discovery_response("GET", "/v1/routers").unwrap();
        assert_eq!(routers.status, 200);
        assert_eq!(routers.body["data"][0]["id"], "channel/auto");
        assert_eq!(routers.body["data"][0]["available"], false);
        assert_eq!(routers.body["data"][0]["models"], json!([]));
        assert_eq!(
            model_discovery_response("GET", "/v1/routers/user")
                .unwrap()
                .body,
            routers.body
        );
        assert_eq!(
            model_discovery_response("POST", "/v1/routers")
                .unwrap()
                .status,
            405
        );
        assert_eq!(
            model_discovery_response("GET", "/v1/models/gpt-5.4-mini")
                .unwrap()
                .status,
            404
        );
        assert_eq!(
            model_discovery_response("POST", "/v1/models")
                .unwrap()
                .status,
            405
        );
        assert!(model_discovery_response("GET", "/v1/tools").is_none());
    }

    #[test]
    fn rust_openapi_is_read_only_preview_and_omits_unimplemented_routes() {
        let response = openapi_route("GET", "/v1/openapi.json").unwrap();
        assert_eq!(response.status, 200);
        assert_eq!(response.body["openapi"], "3.1.0");
        assert_eq!(response.body["info"]["version"], "0.1.0-preview");
        assert_eq!(response.body["x-channel-preview"]["notProduction"], true);
        assert_eq!(
            response.body["x-channel-preview"]["frozenAcceptanceClaimed"],
            false
        );
        assert!(response.body["paths"].get("/v1/chat/completions").is_some());
        assert!(response.body["paths"].get("/v1/routers").is_some());
        assert_eq!(
            response.body["paths"]["/v1/routers/user"]["get"]["security"],
            json!([{"ChannelKey":[]}])
        );
        let key_usage = &response.body["components"]["schemas"]["KeyUsageRecord"]["properties"];
        for field in [
            "spent_micro_gbp",
            "held_micro_gbp",
            "settled_requests",
            "pending_requests",
        ] {
            assert!(key_usage.get(field).is_some());
        }
        assert_eq!(
            response.body["paths"]["/v1/keys"]["get"]["responses"]["200"]["content"]["application/json"]
                ["schema"]["properties"]["data"]["items"]["$ref"],
            "#/components/schemas/KeyUsageRecord"
        );
        for auth_path in ["/auth/signup", "/auth/login", "/auth/logout"] {
            assert!(response.body["paths"].get(auth_path).is_some());
            assert_eq!(
                response.body["paths"][auth_path]["post"]["security"],
                json!([])
            );
        }
        assert!(
            response.body["paths"]
                .get("/v1/account/workspaces")
                .is_some()
        );
        assert!(
            response.body["paths"]
                .get("/v1/account/workspaces/{id}")
                .is_some()
        );
        assert!(
            response.body["paths"]
                .get("/v1/account/workspaces/{id}/budget")
                .is_some()
        );
        for membership_path in [
            "/v1/account/workspaces/{id}/members",
            "/v1/account/workspaces/{id}/members/{member_agency}",
            "/v1/account/workspaces/{id}/invitations",
            "/v1/account/invitations",
            "/v1/account/invitations/{token}/accept",
        ] {
            assert!(response.body["paths"].get(membership_path).is_some());
        }
        assert_eq!(
            response.body["paths"]["/v1/account/workspaces"]["get"]["security"],
            json!([{"ChannelSession":[]}])
        );
        assert_eq!(
            response.body["paths"]["/v1/account/workspaces/{id}/budget"]["get"]["security"],
            json!([{"ChannelSession":[]}])
        );
        assert!(response.body["paths"].get("/v1/checkout").is_some());
        assert!(
            response.body["paths"]
                .get("/v1/workspace/external-users/{id}")
                .is_some()
        );
        assert!(response.body["paths"].get("/scim/v2/Users").is_some());
        assert!(response.body["paths"]["/v1/embeddings"]["post"]["security"].is_array());
        for path in ["/v1/messages", "/v1/responses"] {
            assert!(response.body["paths"][path]["post"]["security"].is_array());
        }
        assert!(response.body["paths"]["/v1/rankings"]["get"]["security"].is_array());
        assert!(response.body["paths"]["/v1/batches"]["post"]["security"].is_array());
        assert!(response.body["paths"].get("/v1/not-implemented").is_none());
        assert_eq!(
            response.body["paths"]["/v1/models"]["get"]["security"],
            json!([])
        );
        assert_eq!(
            response.body["paths"]["/v1/chat/completions"]["post"]["security"],
            json!([{"ChannelKey":[]}])
        );
        assert_eq!(
            response.body["paths"]["/v1/keys/{id}"]["patch"]["requestBody"]["content"]["application/json"]
                ["schema"]["properties"]["expires_at"]["type"],
            json!(["string", "null"])
        );
        assert_eq!(
            response.body["paths"]["/v1/workspace/external-users"]["get"]["security"],
            json!([{"ChannelKey":[]},{"ChannelSession":[]}])
        );
        assert_eq!(
            openapi_route("POST", "/v1/openapi.json").unwrap().status,
            405
        );
        assert!(openapi_route("GET", "/v1/openapi").is_none());
    }

    #[test]
    fn account_password_hash_matches_webcrypto_pbkdf2_sha256() {
        assert_eq!(
            account_password_verifier("password", "salt"),
            "0394a2ede332c9a13eb82e9b24631604c31df978b4e2f0fbd2c549944f9d79a5"
        );
        assert!(constant_time_ascii_eq("same-value", "same-value"));
        assert!(!constant_time_ascii_eq("same-value", "other-value"));
    }

    #[test]
    fn account_credentials_normalize_email_and_match_existing_bounds() {
        assert_eq!(
            validate_account_credentials(
                &json!({"email":"  Person@Example.Test ","password":"long-enough-password"})
            )
            .unwrap(),
            (
                "person@example.test".to_owned(),
                "long-enough-password".to_owned()
            )
        );
        for body in [
            json!({"email":"bad","password":"long-enough-password"}),
            json!({"email":"person@example.test","password":"short"}),
            json!({"email":"person@example.test","password":"x".repeat(257)}),
            json!({"email":"person@example.test","password":null}),
        ] {
            assert_eq!(validate_account_credentials(&body).unwrap_err().status, 400);
        }
        assert_eq!(
            account_session_cookie("abc", 604800),
            "__Host-channel=abc; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=604800"
        );
    }

    #[test]
    fn account_auth_rate_limit_migration_stores_hashed_keys_and_window_counts() {
        let migration = include_str!("../../migrations/0030_account_auth_rate_limits.sql");
        assert!(migration.contains("CREATE TABLE auth_rate_limits"));
        assert!(migration.contains("length(rate_key)=64"));
        assert!(migration.contains("attempts >= 1"));
        assert!(migration.contains("auth_rate_limits_expiry"));
    }

    #[test]
    fn preserves_tool_route_errors() {
        let method = hosted_tools("POST", "/v1/tools").unwrap();
        assert_eq!(method.status, 405);
        assert_eq!(method.allow, Some("GET"));
        assert_eq!(
            hosted_tools("GET", "/v1/tools/missing").unwrap().status,
            404
        );
        assert!(hosted_tools("GET", "/v1/toolsmith").is_none());
    }

    #[test]
    fn rejects_cross_origin_writes() {
        assert!(cors_origin_allowed(
            "https://channel.test",
            "https://channel.test"
        ));
        assert!(!cors_origin_allowed(
            "https://attacker.test",
            "https://channel.test"
        ));
        assert!(!cors_origin_allowed(
            "https://channel.test.evil",
            "https://channel.test"
        ));
    }

    #[test]
    fn validates_key_endpoint_method_and_bearer_shape() {
        assert_eq!(check_api_key("POST", "/v1/key", None).unwrap().status, 405);
        assert_eq!(check_api_key("GET", "/v1/key", None).unwrap().status, 401);
        assert_eq!(
            check_api_key("GET", "/v1/key", Some("Bearer ch_not-a-key"))
                .unwrap()
                .status,
            401
        );
        assert_eq!(
            check_api_key(
                "GET",
                "/v1/key",
                Some(&format!("Bearer ch_{}", "a".repeat(64)))
            )
            .unwrap()
            .status,
            204
        );
    }

    #[test]
    fn hashes_keys_as_lowercase_sha256_hex() {
        assert_eq!(
            key_digest("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(hex(&[0x00, 0x0f, 0xff]), "000fff");
    }

    #[test]
    fn spend_cap_accepts_omitted_null_and_zero() {
        assert_eq!(key_spend_cap(&json!({})).unwrap(), None);
        assert_eq!(
            key_spend_cap(&json!({"limit_micro_gbp":null})).unwrap(),
            None
        );
        assert_eq!(
            key_spend_cap(&json!({"limit_micro_gbp":0})).unwrap(),
            Some(0)
        );
        assert_eq!(
            key_spend_cap(&json!({"limit_micro_gbp":9_007_199_254_740_991_i64})).unwrap(),
            Some(9_007_199_254_740_991_i64)
        );
    }

    #[test]
    fn spend_cap_rejects_negative_fractional_string_and_unsafe_values() {
        for body in [
            json!({"limit_micro_gbp":-1}),
            json!({"limit_micro_gbp":1.5}),
            json!({"limit_micro_gbp":"10"}),
            json!({"limit_micro_gbp":9_007_199_254_740_992_u64}),
        ] {
            assert_eq!(key_spend_cap(&body).unwrap_err().status, 400);
        }
    }

    #[test]
    fn key_expiry_matches_days_and_canonical_utc_rules() {
        let now = 1_800_000_000_i64;
        assert_eq!(key_expiry(&json!({}), now).unwrap(), (None, None));
        assert_eq!(
            key_expiry(&json!({"days":1}), now).unwrap(),
            (None, Some(86_400))
        );
        let stamp = chrono::DateTime::from_timestamp(now + 60, 0)
            .unwrap()
            .to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
        assert_eq!(
            key_expiry(&json!({"expires_at":stamp}), now).unwrap(),
            (Some(now + 60), None)
        );
        assert_eq!(key_expiry(&json!({"days":0}), now).unwrap_err().status, 400);
        assert_eq!(
            key_expiry(&json!({"days":1,"expires_at":"2030-01-01T00:00:00Z"}), now)
                .unwrap_err()
                .status,
            400
        );
        assert_eq!(
            key_expiry(&json!({"days":1,"expires_at":null}), now)
                .unwrap_err()
                .status,
            400
        );
        assert_eq!(
            key_expiry(&json!({"expires_at":"2030-01-01T00:00:00+00:00"}), now)
                .unwrap_err()
                .status,
            400
        );
    }

    #[test]
    fn key_patch_expiry_update_accepts_absolute_and_clear_without_affecting_disable_only() {
        let now = 1_800_000_000_i64;
        let stamp = chrono::DateTime::from_timestamp(now + 60, 0)
            .unwrap()
            .to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
        assert!(matches!(
            key_expiry_update(&json!({"expires_at":stamp}), true, now).unwrap(),
            Some(ExpiryUpdate::Absolute(timestamp)) if timestamp == now + 60
        ));
        assert!(matches!(
            key_expiry_update(&json!({"expires_at":null}), true, now).unwrap(),
            Some(ExpiryUpdate::Clear)
        ));
        assert!(
            key_expiry_update(&json!({"disabled":true}), true, now)
                .unwrap()
                .is_none()
        );
        assert_eq!(
            key_expiry_update(&json!({"expires_at":stamp}), false, now)
                .unwrap_err()
                .status,
            400
        );
        assert_eq!(
            key_expiry_update(&json!({"days":1,"expires_at":null}), true, now)
                .unwrap_err()
                .status,
            400
        );
    }

    #[test]
    fn reservation_uses_ledger_triggers_and_passes_the_authenticated_key_digest() {
        assert_eq!(
            RESERVE_REQUEST_SQL,
            "INSERT INTO reservations(request,agency,client,maximum,key_digest) VALUES(?,?,?,?,?)"
        );
        assert_eq!(
            SETTLE_REQUEST_SQL,
            "INSERT INTO settlements(request,actual) VALUES(?,?)"
        );
        let cap = reservation_error("key spend limit exceeded").unwrap();
        assert_eq!(cap.status, 402);
        assert_eq!(cap.body["code"], "key_spend_limit_exceeded");
        let balance = reservation_error("insufficient credit").unwrap();
        assert_eq!(balance.status, 402);
        assert_eq!(balance.body["code"], "insufficient_credit");
        assert!(reservation_error("database unavailable").is_none());
    }

    #[test]
    fn fixture_route_accepts_only_minimal_non_streaming_chat() {
        assert!(
            fixture_chat_request(&json!({
                "model":"channel/test-fixture",
                "messages":[{"role":"user","content":"hello"}]
            }))
            .is_ok()
        );
        let free = json!({
            "model":"channel/free",
            "messages":[{"role":"user","content":"hello"}]
        });
        assert!(fixture_chat_request(&free).is_ok());
        let no_free_route = free_route_unavailable(&free).unwrap();
        assert_eq!(no_free_route.status, 503);
        assert_eq!(no_free_route.body["code"], "no_free_route");
        assert_eq!(
            fixture_chat_request(&json!({
                "model":"openai/gpt-4o",
                "messages":[{"role":"user","content":"hello"}]
            }))
            .unwrap_err()
            .status,
            503
        );
        assert_eq!(
            fixture_chat_request(&json!({
                "model":"channel/test-fixture",
                "stream":true,
                "messages":[{"role":"user","content":"hello"}]
            }))
            .unwrap_err()
            .status,
            400
        );
        assert_eq!(
            fixture_chat_request(&json!({
                "model":"channel/test-fixture",
                "messages":[{"role":"user","content":[{"type":"text","text":"hello"}]}]
            }))
            .unwrap_err()
            .status,
            400
        );
        let failure = json!({
            "model":"channel/test-fixture",
            "fixture_failure":true,
            "messages":[{"role":"user","content":"hello"}]
        });
        assert!(fixture_chat_request(&failure).is_ok());
        assert!(fixture_failure_requested(&failure));
        assert!(!fixture_failure_requested(&json!({
            "model":"openai/gpt-4o",
            "fixture_failure":true,
            "messages":[{"role":"user","content":"hello"}]
        })));
        assert!(!fixture_failure_requested(&json!({
            "model":"channel/test-fixture",
            "messages":[{"role":"user","content":"hello"}]
        })));
        assert_eq!(
            fixture_chat_request(&json!({
                "model":"channel/test-fixture",
                "fixture_failure":"true",
                "messages":[{"role":"user","content":"hello"}]
            }))
            .unwrap_err()
            .status,
            400
        );
    }

    #[test]
    fn validates_checkout_credit_request_and_limits() {
        assert_eq!(
            validate_credit_pence(&json!({"credit_pence":2_000})).unwrap(),
            2_000
        );
        assert_eq!(
            validate_credit_pence(&json!({"credit_pence":100_000})).unwrap(),
            100_000
        );
        for body in [
            json!({}),
            json!({"credit_pence":1_999}),
            json!({"credit_pence":100_001}),
            json!({"credit_pence":2_000.5}),
            json!({"credit_pence":"2000"}),
            json!({"credit_pence":-2_000}),
        ] {
            let error = validate_credit_pence(&body).unwrap_err();
            assert_eq!(error.status, 400);
            assert_eq!(error.body["error"], "Choose £20 to £1,000 in credits");
        }
    }

    #[test]
    fn rounds_the_channel_checkout_fee_at_4_point_5_percent() {
        assert_eq!(checkout_fee_pence(2_000), 90);
        assert_eq!(checkout_fee_pence(2_012), 91);
        assert_eq!(checkout_fee_pence(100_000), 4_500);
        assert_eq!(2_000 + checkout_fee_pence(2_000), 2_090);
    }

    #[test]
    fn checkout_sandbox_gate_matches_unsafe_configuration_rule() {
        assert!(!unsafe_sandbox(Some("sandbox"), false));
        assert!(unsafe_sandbox(Some("sandbox"), true));
        assert!(!unsafe_sandbox(Some("production"), true));
        let missing = checkout_preflight(false, Some("sandbox"), false).unwrap();
        assert_eq!(missing.status, 503);
        assert_eq!(
            missing.body["error"],
            "Card checkout is awaiting merchant activation."
        );
        let mixed = checkout_preflight(true, Some("sandbox"), true).unwrap();
        assert_eq!(mixed.status, 503);
        assert_eq!(
            mixed.body["error"],
            "Sandbox checkout requires an isolated test deployment"
        );
        assert!(checkout_preflight(true, Some("sandbox"), false).is_none());
    }

    #[test]
    fn checkout_does_not_forge_provider_orders_or_payment_completion() {
        assert!(checkout_preflight(false, None, false).is_some());
        assert_eq!(
            session_token_from_cookie(Some(
                "other=x; __Host-channel=0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
            )),
            Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef")
        );
        assert!(session_token_from_cookie(Some("__Host-channel=NOT-A-TOKEN")).is_none());
    }

    #[test]
    fn account_workspace_names_and_selection_match_js_validation() {
        assert_eq!(
            workspace_create_name(&json!({"name":"  Analysis  "})).unwrap(),
            Some("Analysis".to_owned())
        );
        assert_eq!(
            workspace_create_name(&json!({"agency":"agency-id"})).unwrap(),
            None
        );
        assert_eq!(
            workspace_rename_name(&json!({"name":"Renamed"})).unwrap(),
            "Renamed"
        );
        assert_eq!(
            workspace_rename_name(&json!({"name":"Renamed","extra":true}))
                .unwrap_err()
                .status,
            400
        );
        assert_eq!(
            validate_workspace_name("Default Workspace")
                .unwrap_err()
                .status,
            400
        );
        assert_eq!(validate_workspace_name("   ").unwrap_err().status, 400);
        assert_eq!(
            validate_workspace_name(&"x".repeat(81)).unwrap_err().status,
            400
        );
        assert_eq!(
            validate_workspace_name(&"🙂".repeat(41))
                .unwrap_err()
                .status,
            400
        );
        assert_eq!(
            workspace_selection_agency(&json!({"agency":"agency-id"})).unwrap(),
            "agency-id"
        );
        assert_eq!(
            workspace_selection_agency(&json!({})).unwrap_err().status,
            400
        );
    }

    #[test]
    fn workspace_budget_patch_accepts_safe_micro_gbp_and_null_clear_only() {
        assert_eq!(
            validate_workspace_budget_limit(&json!({"limit_micro_gbp":0})).unwrap(),
            Some(0)
        );
        assert_eq!(
            validate_workspace_budget_limit(&json!({"limit_micro_gbp":9_007_199_254_740_991_u64}))
                .unwrap(),
            Some(9_007_199_254_740_991_i64)
        );
        assert_eq!(
            validate_workspace_budget_limit(&json!({"limit_micro_gbp":null})).unwrap(),
            None
        );
        for body in [
            json!({}),
            json!({"limit_micro_gbp":-1}),
            json!({"limit_micro_gbp":1.5}),
            json!({"limit_micro_gbp":"100"}),
            json!({"limit_micro_gbp":9_007_199_254_740_992_u64}),
            json!({"limit_micro_gbp":100,"extra":true}),
        ] {
            assert_eq!(
                validate_workspace_budget_limit(&body).unwrap_err().status,
                400
            );
        }
    }

    #[test]
    fn workspace_invites_normalize_email_and_accept_only_defined_roles() {
        assert_eq!(
            validate_workspace_invite(&json!({"email":" Member@Example.test ","role":"admin"}))
                .unwrap(),
            ("member@example.test".to_owned(), "admin")
        );
        for body in [
            json!({"email":"member@example.test","role":"owner"}),
            json!({"email":"member@example.test","role":""}),
            json!({"email":"member @example.test","role":"member"}),
            json!({"email":"not-an-email","role":"member"}),
            json!({"email":"x@a","role":"billing"}),
            json!({"email":"x".repeat(250)+"@example.test","role":"member"}),
            json!({"email":"member@example.test","role":"member","extra":true}),
        ] {
            assert_eq!(validate_workspace_invite(&body).unwrap_err().status, 400);
        }
    }

    #[test]
    fn workspace_role_updates_accept_only_one_known_role() {
        for role in ["admin", "member", "billing"] {
            assert_eq!(
                validate_workspace_role(&json!({"role":role})).unwrap(),
                role
            );
        }
        for body in [
            json!({}),
            json!({"role":"owner"}),
            json!({"role":"member","extra":true}),
            json!({"role":null}),
        ] {
            assert_eq!(validate_workspace_role(&body).unwrap_err().status, 400);
        }
    }

    #[test]
    fn workspace_role_permissions_follow_the_owner_admin_member_billing_matrix() {
        for role in ["owner", "admin"] {
            assert!(workspace_role_can_administer(Some(role)));
            assert!(workspace_role_can_manage_budget(role));
            assert!(workspace_role_can_checkout(role));
        }
        assert!(!workspace_role_can_administer(None));
        for role in ["member", "billing"] {
            assert!(!workspace_role_can_administer(Some(role)));
        }
        assert!(!workspace_role_can_manage_budget("member"));
        assert!(!workspace_role_can_checkout("member"));
        assert!(workspace_role_can_manage_budget("billing"));
        assert!(workspace_role_can_checkout("billing"));
        assert!(!workspace_role_can_manage_budget("unknown"));
        assert!(!workspace_role_can_checkout("unknown"));
    }

    #[test]
    fn monthly_workspace_budget_migration_enforces_current_utc_period_reservations() {
        let migration = include_str!("../../migrations/0028_workspace_monthly_budgets.sql");
        assert!(migration.contains("CREATE TABLE workspace_budgets"));
        assert!(migration.contains("BEFORE INSERT ON reservations"));
        assert!(migration.contains("workspace monthly budget exceeded"));
        assert!(migration.contains("strftime('%Y-%m-%d %H:%M:%S', 'now', 'start of month')"));
        assert!(
            migration
                .contains("strftime('%Y-%m-%d %H:%M:%S', 'now', 'start of month', '+1 month')")
        );
        assert!(migration.contains("WHEN s.request IS NULL THEN r.maximum"));
        assert!(migration.contains("r.maximum"));
        assert!(migration.contains("s.actual"));
    }

    #[test]
    fn workspace_membership_migration_keeps_roles_and_selection_tenant_scoped() {
        let migration = include_str!("../../migrations/0029_workspace_members_and_invitations.sql");
        assert!(migration.contains("workspace_members"));
        assert!(migration.contains("workspace_invitations"));
        assert!(migration.contains("role IN ('admin','member','billing')"));
        assert!(migration.contains("workspace_agency <> member_agency"));
        assert!(migration.contains("WHERE accepted_at IS NULL"));
        assert!(migration.contains("CREATE TABLE workspace_selection"));
        assert!(migration.contains("agency TEXT NOT NULL REFERENCES wallets(agency)"));
    }

    #[test]
    fn external_user_creation_trims_and_validates_utf16_lengths() {
        assert_eq!(
            validate_external_user_create(&json!({
                "external_id":"  shared-id  ","name":"  Fixture  "
            }))
            .unwrap(),
            ("shared-id".to_owned(), "Fixture".to_owned())
        );
        for body in [
            json!({"external_id":" ","name":"x"}),
            json!({"external_id":"x","name":" "}),
            json!({"external_id":"x".repeat(201),"name":"ok"}),
            json!({"external_id":"ok","name":"x".repeat(81)}),
            json!({"external_id":"😀".repeat(101),"name":"ok"}),
        ] {
            let error = validate_external_user_create(&body).unwrap_err();
            assert_eq!(error.status, 400);
            assert_eq!(
                error.body["error"],
                "Supply an external_id (1 to 200 characters) and name (1 to 80 characters)"
            );
        }
    }

    #[test]
    fn external_user_rename_rejects_extra_fields_and_invalid_names() {
        assert_eq!(
            validate_external_user_rename(&json!({"name":"  New name  "})).unwrap(),
            "New name"
        );
        for body in [
            json!({}),
            json!({"name":" "}),
            json!({"name":"x".repeat(81)}),
            json!({"name":"Valid","external_id":"not-allowed"}),
            json!("not-an-object"),
        ] {
            let error = validate_external_user_rename(&body).unwrap_err();
            assert_eq!(error.status, 400);
            assert_eq!(error.body["error"], "Supply a name up to 80 characters");
        }
    }

    #[test]
    fn external_user_duplicate_is_workspace_scoped_by_migration_contract() {
        assert!(external_user_duplicate(
            "UNIQUE constraint failed: workspace_external_users.agency, workspace_external_users.external_id"
        ));
        assert!(!external_user_duplicate("D1 database unavailable"));
        let migration = include_str!("../../migrations/0020_workspace_external_users.sql");
        assert!(migration.contains("UNIQUE(agency,external_id)"));
        assert!(migration.contains("REFERENCES wallets(agency)"));
        assert!(EXTERNAL_USER_LIST_SQL.contains("WHERE agency=?"));
        assert!(EXTERNAL_USER_CREATE_SQL.contains("id,agency,external_id,name"));
        assert!(EXTERNAL_USER_READ_SQL.contains("WHERE agency=? AND id=?"));
        assert!(EXTERNAL_USER_RENAME_SQL.contains("WHERE agency=? AND id=?"));
        assert!(EXTERNAL_USER_DELETE_SQL.contains("WHERE agency=? AND id=?"));
    }

    #[test]
    fn delegated_pkce_issue_requires_s256_and_secure_redirect() {
        let valid = json!({
            "challenge":"A".repeat(43),
            "challenge_method":"S256",
            "redirect_uri":"https://example.test/callback"
        });
        assert_eq!(validate_pkce_issue(&valid).unwrap().0.len(), 43);
        for body in [
            json!({"challenge":"A".repeat(42),"challenge_method":"S256","redirect_uri":"https://example.test/callback"}),
            json!({"challenge":"A".repeat(43),"challenge_method":"plain","redirect_uri":"https://example.test/callback"}),
            json!({"challenge":"A".repeat(43),"challenge_method":"S256","redirect_uri":"http://example.test/callback"}),
            json!({"challenge":"A".repeat(43),"challenge_method":"S256","redirect_uri":"https://user@example.test/callback"}),
            json!({"challenge":"A".repeat(43),"challenge_method":"S256","redirect_uri":"https://example.test/callback#fragment"}),
            json!({"challenge":"A".repeat(43),"challenge_method":"S256","redirect_uri":"https://example.test/callback","extra":true}),
        ] {
            assert_eq!(validate_pkce_issue(&body).unwrap_err().status, 400);
        }
    }

    #[test]
    fn delegated_pkce_exchange_validation_and_s256_digest() {
        let verifier = "channel-fixture-verifier-".repeat(3);
        let code = format!("c_{}", "a".repeat(64));
        let redirect = "https://example.test/callback";
        let body = json!({"code":code,"code_verifier":verifier,"redirect_uri":redirect});
        assert!(validate_pkce_exchange(&body).is_ok());
        assert_eq!(
            sha256_base64url("abc"),
            "ungWv48Bz-pBQUDeXa4iI7ADYaOWF3qctBD_YfIAFa0"
        );
        assert_eq!(sha256_base64url("verifier").len(), 43);
        assert_ne!(
            sha256_base64url("correct-verifier"),
            sha256_base64url("wrong-verifier")
        );
        for body in [
            json!({"code":"not-a-code","code_verifier":verifier,"redirect_uri":redirect}),
            json!({"code":code,"code_verifier":"short","redirect_uri":redirect}),
            json!({"code":code,"code_verifier":"contains space".repeat(4),"redirect_uri":redirect}),
            json!({"code":code,"code_verifier":"invalid+character".repeat(4),"redirect_uri":redirect}),
            json!({"code":code,"code_verifier":verifier,"redirect_uri":redirect,"extra":true}),
        ] {
            assert_eq!(validate_pkce_exchange(&body).unwrap_err().status, 400);
        }
    }

    #[test]
    fn scim_user_validation_matches_core_schema_and_bounds() {
        let valid = json!({"schemas":["urn:ietf:params:scim:schemas:core:2.0:User"],"userName":"  alex@example.test  ","active":false});
        assert_eq!(
            validate_scim_user(&valid).unwrap(),
            ("alex@example.test".to_owned(), false)
        );
        assert!(validate_scim_user(&json!({"schemas":[],"userName":"alex"})).is_err());
        assert!(
            validate_scim_user(
                &json!({"schemas":["urn:ietf:params:scim:schemas:core:2.0:User"],"userName":"   "})
            )
            .is_err()
        );
        assert!(validate_scim_user(&json!({"schemas":["urn:ietf:params:scim:schemas:core:2.0:User"],"userName":"x".repeat(257)})).is_err());
        assert!(validate_scim_user(&json!({"schemas":["urn:ietf:params:scim:schemas:core:2.0:User"],"userName":"alex","active":"false"})).is_err());
    }

    #[test]
    fn scim_active_patch_requires_single_replace_boolean() {
        assert!(
            !validate_scim_active_patch(
                &json!({"Operations":[{"op":"replace","value":{"active":false}}]})
            )
            .unwrap()
        );
        assert!(
            validate_scim_active_patch(
                &json!({"Operations":[{"op":"remove","value":{"active":false}}]})
            )
            .is_err()
        );
        assert!(validate_scim_active_patch(&json!({"Operations":[{"op":"replace","value":{"active":true}},{"op":"replace","value":{"active":false}}]})).is_err());
        assert!(
            validate_scim_active_patch(
                &json!({"Operations":[{"op":"replace","value":{"active":1}}]})
            )
            .is_err()
        );
    }

    #[test]
    fn scim_user_representation_has_expected_schema_and_location() {
        let user = scim_representation(
            json!({"id":"123e4567-e89b-42d3-a456-426614174000","user_name":"alex","active":1,"created_at":10,"updated_at":11}),
        );
        assert_eq!(
            user["schemas"][0],
            "urn:ietf:params:scim:schemas:core:2.0:User"
        );
        assert_eq!(user["id"], "123e4567-e89b-42d3-a456-426614174000");
        assert_eq!(user["userName"], "alex");
        assert_eq!(user["active"], true);
        assert_eq!(
            user["meta"]["location"],
            "/scim/v2/Users/123e4567-e89b-42d3-a456-426614174000"
        );
    }
}
