#![cfg(not(target_arch = "wasm32"))]
use rusqlite::Connection;
use std::{fs, path::Path};

pub fn database() -> Connection {
    let db = Connection::open_in_memory().unwrap();
    let migrations = Path::new(env!("CARGO_MANIFEST_DIR")).join("../migrations");
    let mut paths: Vec<_> = fs::read_dir(migrations)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "sql"))
        .collect();
    paths.sort();
    for p in paths {
        db.execute_batch(&fs::read_to_string(&p).unwrap())
            .unwrap_or_else(|err| panic!("{} {err}", p.display()));
    }
    db
}
