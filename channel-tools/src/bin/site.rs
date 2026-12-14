use std::{env, fs, path::Path, process::Command};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let dashboard = env::args().nth(1).as_deref() == Some("--dashboard");
    if !dashboard {
        channel_tools::downloads(&root.join("cloudflare-public/docs"), false)?;
    }
    let client = root.join(if dashboard {
        "channel-dashboard"
    } else {
        "channel-web"
    });
    let out = root.join(if dashboard {
        "dashboard/wasm"
    } else {
        "cloudflare-public/wasm"
    });
    let mut cargo = Command::new(env!("CARGO"));
    cargo.current_dir(&client).args([
        "build",
        "--locked",
        "--target",
        "wasm32-unknown-unknown",
        "--release",
    ]);
    if !dashboard && env::var("CHANNEL_WEB_GLOBE").as_deref() == Ok("1") {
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
        .arg(
            target
                .join("wasm32-unknown-unknown/release")
                .join(if dashboard {
                    "channel_dashboard.wasm"
                } else {
                    "channel_web.wasm"
                }),
        )
        .status()?;
    if !status.success() {
        return Err("wasm-bindgen failed".into());
    }
    fs::write(
        out.join(if dashboard {
            "dashboard.js"
        } else {
            "channel.js"
        }),
        if dashboard {
            "import init from './channel_dashboard.js';\nawait init();\n"
        } else {
            "import init from './channel_web.js';\nawait init();\n"
        },
    )?;
    Ok(())
}
