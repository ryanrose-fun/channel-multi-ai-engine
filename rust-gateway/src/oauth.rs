use crate::{
    account_session_cookie,
    exports::{new_id, reply},
    hex, key_digest, session_token_from_cookie, sha256_base64url,
};
use serde_json::{Value, json};
use worker::*;

struct Provider {
    slug: &'static str,
    authorize: &'static str,
    token: &'static str,
    scope: &'static str,
}
const GOOGLE: Provider = Provider {
    slug: "google",
    authorize: "https://accounts.google.com/o/oauth2/v2/auth",
    token: "https://oauth2.googleapis.com/token",
    scope: "openid email",
};
const GITHUB: Provider = Provider {
    slug: "github",
    authorize: "https://github.com/login/oauth/authorize",
    token: "https://github.com/login/oauth/access_token",
    scope: "read:user user:email",
};

fn credentials(env: &Env, p: &Provider) -> Option<(String, String)> {
    let get = |suffix: &str| {
        env.secret(&format!("{}_CLIENT_{suffix}", p.slug.to_ascii_uppercase()))
            .ok()
            .map(|v| v.to_string())
            .filter(|s| !s.trim().is_empty())
    };
    Some((get("ID")?, get("SECRET")?))
}

fn random<const N: usize>() -> Result<String> {
    let mut bytes = [0; N];
    getrandom::getrandom(&mut bytes)
        .map_err(|_| Error::RustError("Randomness unavailable".into()))?;
    Ok(hex(&bytes))
}

fn redirect(location: &str, ticket: &str) -> Result<Response> {
    let mut r = Response::empty()?.with_status(303);
    let h = r.headers_mut();
    h.set("Location", location)?;
    h.set("Cache-Control", "no-store")?;
    h.set("Referrer-Policy", "no-referrer")?;
    let age = if ticket.is_empty() { 0 } else { 600 };
    h.append(
        "Set-Cookie",
        &format!(
            "__Host-channel-oauth={ticket}; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age={age}"
        ),
    )?;
    Ok(r)
}

async fn fetch(url: &str, access: Option<&str>, body: Option<String>) -> Result<Value> {
    let mut init = RequestInit::new();
    let headers = Headers::new();
    headers.set("Accept", "application/json")?;
    headers.set("User-Agent", "Channel-Auth")?;
    if let Some(token) = access {
        headers.set("Authorization", &format!("Bearer {token}"))?;
    }
    if let Some(form) = body {
        headers.set("Content-Type", "application/x-www-form-urlencoded")?;
        init.with_method(Method::Post).with_body(Some(form.into()));
    }
    init.with_headers(headers)
        .with_redirect(RequestRedirect::Manual);
    let mut res = crate::live::fetch(Request::new_with_init(url, &init)?).await?;
    if !(200..300).contains(&res.status_code()) {
        return Err(Error::RustError("Provider unavailable".into()));
    }
    res.json().await
}

async fn identity(p: &Provider, access: &str) -> Result<Option<(String, String)>> {
    let (subject, email) = if p.slug == "google" {
        let u = fetch(
            "https://openidconnect.googleapis.com/v1/userinfo",
            Some(access),
            None,
        )
        .await?;
        (
            u["sub"].as_str().map(str::to_owned),
            u["email"]
                .as_str()
                .filter(|_| u["email_verified"] == true)
                .map(str::to_owned),
        )
    } else {
        let user = fetch("https://api.github.com/user", Some(access), None).await?;
        let emails = fetch("https://api.github.com/user/emails", Some(access), None).await?;
        (
            user["id"]
                .as_u64()
                .filter(|n| *n <= 9_007_199_254_740_991)
                .map(|n| n.to_string()),
            emails
                .as_array()
                .into_iter()
                .flatten()
                .find(|e| e["primary"] == true && e["verified"] == true)
                .and_then(|e| e["email"].as_str())
                .map(str::to_owned),
        )
    };
    Ok(subject.filter(|s| !s.is_empty()).zip(
        email
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty()),
    ))
}

async fn signin(
    db: &D1Database,
    p: &Provider,
    owner: Option<&str>,
    form: String,
    base: &str,
) -> Result<Response> {
    let fail = |reason: &str| redirect(&format!("{base}/workspace?auth_error={reason}"), "");
    let data = fetch(p.token, None, Some(form)).await?;
    let Some(access) = data["access_token"].as_str().filter(|s| !s.is_empty()) else {
        return fail("expired");
    };
    let Some((subject, email)) = identity(p, access).await? else {
        return fail("email");
    };
    let provider = D1Type::Text(p.slug);
    let sub = D1Type::Text(&subject);
    let known = db
        .prepare("SELECT agency FROM oauth_identities WHERE provider=? AND subject=?")
        .bind_refs([&provider, &sub])?
        .first::<String>(Some("agency"))
        .await?;
    let mut writes = Vec::new();
    let agency = if let Some(id) = known {
        if owner.is_some_and(|a| a != id) {
            return fail("conflict");
        }
        id
    } else {
        let address = D1Type::Text(&email);
        let member = db
            .prepare("SELECT agency FROM members WHERE email=?")
            .bind_refs([&address])?
            .first::<String>(Some("agency"))
            .await?;
        let id = if let Some(id) = member {
            // Existing accounts require an authenticated linking session.
            if Some(id.as_str()) != owner {
                return fail("link");
            }
            id
        } else {
            if owner.is_some() {
                return fail("conflict");
            }
            let id = new_id("")?;
            let a = D1Type::Text(&id);
            writes.push(
                db.prepare("INSERT INTO wallets(agency) VALUES(?)")
                    .bind_refs([&a])?,
            );
            writes.push(
                db.prepare("INSERT INTO members(email,agency,salt,verifier) VALUES(?,?,?,?)")
                    .bind_refs([
                        &address,
                        &a,
                        &D1Type::Text(&random::<16>()?),
                        &D1Type::Text(&random::<32>()?),
                    ])?,
            );
            id
        };
        writes.push(
            db.prepare("INSERT INTO oauth_identities(provider,subject,agency) VALUES(?,?,?)")
                .bind_refs([&provider, &sub, &D1Type::Text(&id)])?,
        );
        id
    };
    let session = random::<32>()?;
    writes.push(
        db.prepare("INSERT INTO sessions(digest,agency,expires) VALUES(?,?,unixepoch()+604800)")
            .bind_refs([&D1Type::Text(&key_digest(&session)), &D1Type::Text(&agency)])?,
    );
    db.batch(writes).await?;
    let mut out = redirect(&format!("{base}/workspace"), "")?;
    out.headers_mut()
        .append("Set-Cookie", &account_session_cookie(&session, 604800))?;
    Ok(out)
}

pub async fn handle(req: &Request, env: &Env, url: &Url) -> Result<Response> {
    if req.method() != Method::Get {
        return reply(405, json!({"error":"Use GET"}));
    }
    if url.path() == "/auth/providers" {
        return reply(
            200,
            json!({"google":credentials(env,&GOOGLE).is_some(),"github":credentials(env,&GITHUB).is_some()}),
        );
    }
    let parts: Vec<_> = url.path().split('/').collect();
    let (p, action) = match parts.as_slice() {
        [
            "",
            "auth",
            "oauth",
            slug @ ("google" | "github"),
            action @ ("start" | "callback"),
        ] => (if *slug == "google" { &GOOGLE } else { &GITHUB }, *action),
        _ => return reply(404, json!({"error":"Unknown provider"})),
    };
    let base = env
        .var("CHANNEL_APP_ORIGIN")
        .ok()
        .map(|v| v.to_string())
        .unwrap_or_else(|| "https://app.example.com".into());
    if !Url::parse(&base)
        .is_ok_and(|u| u.scheme() == "https" && u.origin().ascii_serialization() == base)
    {
        return reply(503, json!({"error":"Invalid application origin"}));
    }
    let fail = |reason: &str| redirect(&format!("{base}/workspace?auth_error={reason}"), "");
    let Some((client, secret)) = credentials(env, p) else {
        return fail("unavailable");
    };
    let callback = format!("{base}/auth/oauth/{}/callback", p.slug);
    let cookie = req.headers().get("Cookie")?;
    let db = env.d1("DB")?;
    let owner = if let Some(token) = session_token_from_cookie(cookie.as_deref()) {
        db.prepare("SELECT agency FROM sessions WHERE digest=? AND expires>unixepoch()")
            .bind_refs([&D1Type::Text(&key_digest(token))])?
            .first::<String>(Some("agency"))
            .await?
    } else {
        None
    };
    let principal = owner.as_deref().unwrap_or("guest");
    if action == "start" {
        let state = random::<32>()?;
        let verifier = random::<32>()?;
        let mut dest = Url::parse(p.authorize)?;
        dest.query_pairs_mut().extend_pairs([
            ("response_type", "code"),
            ("scope", p.scope),
            ("client_id", &client),
            ("redirect_uri", &callback),
            ("state", &state),
            ("code_challenge", &sha256_base64url(&verifier)),
            ("code_challenge_method", "S256"),
        ]);
        return redirect(
            dest.as_str(),
            &format!("{}.{state}.{verifier}.{principal}", p.slug),
        );
    }
    let ticket = cookie
        .as_deref()
        .unwrap_or_default()
        .split(';')
        .find_map(|s| s.trim().strip_prefix("__Host-channel-oauth="))
        .unwrap_or_default()
        .split('.')
        .collect::<Vec<_>>();
    let param = |key: &str| {
        url.query_pairs()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.into_owned())
    };
    if ticket.len() != 4
        || ticket[0] != p.slug
        || param("state").as_deref() != Some(ticket[1])
        || ticket[3] != principal
        || !crate::valid_pkce_verifier(ticket[2])
    {
        return fail("expired");
    }
    let Some(code) = param("code").filter(|s| !s.is_empty()) else {
        return fail("cancelled");
    };
    let mut form = Url::parse(p.token)?;
    form.query_pairs_mut().extend_pairs([
        ("grant_type", "authorization_code"),
        ("client_id", &client),
        ("client_secret", &secret),
        ("code", &code),
        ("redirect_uri", &callback),
        ("code_verifier", ticket[2]),
    ]);
    let encoded = form.query().unwrap_or_default().to_owned();
    signin(&db, p, owner.as_deref(), encoded, &base)
        .await
        .or_else(|_| fail("retry"))
}
