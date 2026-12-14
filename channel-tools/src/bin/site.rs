use std::{env, fs, path::Path, process::Command};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let client = root.join("channel-web");
    let out = root.join("cloudflare-public/wasm");
    let mut cargo = Command::new(env!("CARGO"));
    cargo.current_dir(&client).args([
        "build",
        "--locked",
        "--target",
        "wasm32-unknown-unknown",
        "--release",
    ]);
    if env::var("CHANNEL_WEB_GLOBE").as_deref() == Ok("1") {
        cargo.args(["--features", "globe"]);
    }
    let status = cargo.status()?;
    if !status.success() {
        return Err("WebAssembly build failed".into());
    }
    let bin = env::var_os("WASM_BINDGEN").unwrap_or_else(|| "wasm-bindgen".into());
    let target = env::var_os("CARGO_TARGET_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| client.join("target"));
    let status = Command::new(bin)
        .args(["--target", "web", "--no-typescript", "--out-dir"])
        .arg(&out)
        .arg(target.join("wasm32-unknown-unknown/release/channel_web.wasm"))
        .status()?;
    if !status.success() {
        return Err("wasm-bindgen failed".into());
    }
    fs::write(
        out.join("channel.js"),
        "import init from './channel_web.js';\nawait init();\n",
    )?;
    Ok(())
}
