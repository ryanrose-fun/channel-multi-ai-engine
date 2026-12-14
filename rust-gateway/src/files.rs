use crate::exports::{new_id, reply};
use serde_json::{Value, json};
use worker::*;

fn safe(s: &str) -> bool {
    !s.trim().is_empty() && s.encode_utf16().count() <= 255 && !s.contains(['/', '\\', '\0'])
}
fn mime(s: &str) -> bool {
    let part = |p: &str| {
        !p.is_empty()
            && p.bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_.+".contains(&c))
    };
    s.len() <= 127 && s.split_once('/').is_some_and(|(a, b)| part(a) && part(b))
}
fn error(code: u16, msg: &str) -> Result<Response> {
    reply(code, json!({"error":msg}))
}
pub fn matches(path: &str) -> bool {
    matches!(path, "/v1/files" | "/v1/containers")
        || path.starts_with("/v1/files/")
        || path.starts_with("/v1/containers/")
}
pub async fn handle(
    req: &mut Request,
    db: &D1Database,
    agency: &str,
    path: &str,
) -> Result<Response> {
    let a = D1Type::Text(agency);
    let method = req.method();
    if path == "/v1/containers" {
        if method != Method::Post {
            return error(405, "Use POST");
        }
        let b = req.json::<Value>().await.unwrap_or_default();
        let ttl = if b["ttl_seconds"].is_null() {
            300
        } else {
            b["ttl_seconds"].as_u64().unwrap_or_default()
        };
        if b["network"] != "none"
            || !(30..=3600).contains(&ttl)
            || b.as_object()
                .unwrap()
                .keys()
                .any(|k| !matches!(k.as_str(), "network" | "ttl_seconds"))
        {
            return error(
                400,
                "Containers require network:none and ttl_seconds from 30 to 3600",
            );
        }
        let id = new_id("box")?;
        let t = D1Type::Real(ttl as f64);
        db.prepare("INSERT INTO execution_containers(id,agency,network,ttl_seconds,status,expires_at) VALUES(?,?,'none',?,'not_started',unixepoch()+?)").bind_refs([&D1Type::Text(&id),&a,&t,&t])?.run().await?;
        return reply(
            201,
            json!({"id":id,"status":"not_started","network":"none","ttl_seconds":ttl}),
        );
    }
    let parts = path.split('/').collect::<Vec<_>>();
    let (container, id) = match parts.as_slice() {
        ["", "v1", "files"] => (None, None),
        ["", "v1", "files", id] if id.starts_with("file_") && id.len() == 41 => (None, Some(*id)),
        ["", "v1", "containers", cid, "files"] => (Some(*cid), None),
        ["", "v1", "containers", cid, "files", id] if id.starts_with("art_") && id.len() == 40 => {
            (Some(*cid), Some(*id))
        }
        _ => return error(404, "Unknown file or execution resource"),
    };
    let c = D1Type::Text(container.unwrap_or_default());
    if container.is_some()&&db.prepare("SELECT id FROM execution_containers WHERE id=? AND agency=? AND expires_at>unixepoch()").bind_refs([&c,&a])?.first::<Value>(None).await?.is_none(){return error(404,"Unknown or expired container")}
    if let Some(id) = id {
        let i = D1Type::Text(id);
        let query=match (container.is_some(),method.clone()){
 (true,Method::Get)=>db.prepare("SELECT id,name,content,size_bytes,created_at FROM execution_artifacts WHERE id=? AND container_id=? AND agency=?").bind_refs([&i,&c,&a])?,
 (true,Method::Delete)=>db.prepare("DELETE FROM execution_artifacts WHERE id=? AND container_id=? AND agency=? RETURNING id").bind_refs([&i,&c,&a])?,
 (false,Method::Get)=>db.prepare("SELECT id,filename,mime_type,content,size_bytes,created_at FROM workspace_files WHERE id=? AND agency=?").bind_refs([&i,&a])?,
 (false,Method::Delete)=>db.prepare("DELETE FROM workspace_files WHERE id=? AND agency=? RETURNING id").bind_refs([&i,&a])?,
 _=>return error(405,"Use GET or DELETE")
 };
        let Some(row) = query.first::<Value>(None).await? else {
            return error(404, "Unknown file or artifact");
        };
        if method == Method::Get {
            return reply(200, row);
        }
        if container.is_some() {
            return reply(200, json!({"id":id,"deleted":true}));
        }
        return Ok(Response::empty()?.with_status(204));
    }
    if container.is_none() && method == Method::Get {
        let data=db.prepare("SELECT id,filename,mime_type,size_bytes,created_at FROM workspace_files WHERE agency=? ORDER BY created_at,id").bind_refs([&a])?.all().await?.results::<Value>()?;
        return reply(200, json!({"data":data}));
    }
    if method != Method::Post {
        return error(405, "Use POST");
    }
    let b = req.json::<Value>().await.unwrap_or_default();
    let Some(content) = b["content"].as_str() else {
        return error(400, "Supply UTF-8 text content");
    };
    let size = content.len();
    let bytes = D1Type::Real(size as f64);
    let text = D1Type::Text(content);
    if container.is_some() {
        let name = b["name"].as_str().unwrap_or_default();
        if !safe(name) || size > 256000 || b.as_object().unwrap().len() != 2 {
            return error(
                400,
                "Supply a safe artifact name and text content up to 256,000 bytes",
            );
        }
        let id = new_id("art")?;
        db.prepare("INSERT INTO execution_artifacts(id,container_id,agency,name,content,size_bytes) VALUES(?,?,?,?,?,?)").bind_refs([&D1Type::Text(&id),&c,&a,&D1Type::Text(name.trim()),&text,&bytes])?.run().await?;
        return reply(201, json!({"id":id,"name":name.trim(),"size_bytes":size}));
    }
    let name = b["filename"].as_str().unwrap_or_default().trim();
    let kind = b["mime_type"].as_str().unwrap_or_default();
    if !safe(name) || !mime(kind) || b.as_object().unwrap().len() != 3 {
        return error(
            400,
            "Supply a safe filename, MIME type and UTF-8 text content",
        );
    }
    if size > 1000000 {
        return error(413, "File exceeds the 1,000,000 byte limit");
    }
    let id = new_id("file")?;
    db.prepare("INSERT INTO workspace_files(id,agency,filename,mime_type,content,size_bytes) VALUES(?,?,?,?,?,?)").bind_refs([&D1Type::Text(&id),&a,&D1Type::Text(name),&D1Type::Text(kind),&text,&bytes])?.run().await?;
    reply(
        201,
        json!({"id":id,"filename":name,"mime_type":kind,"size_bytes":size}),
    )
}
