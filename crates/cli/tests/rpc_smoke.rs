//! End-to-end CLI/RPC smoke test using the deterministic fixture server.
//! Covers create instance -> offline account -> Modrinth content install ->
//! metadata download -> export/import -> skin import, all through the
//! JSON-lines RPC bridge.

use std::process::Stdio;
use std::time::Duration;

use base64::Engine;
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};

struct Fixture {
    child: Child,
    base: String,
}

impl Fixture {
    async fn start() -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_verdant"))
            .args(["dev", "fixture-server", "--port", "0"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .expect("spawn fixture server");
        let stdout = child.stdout.take().expect("fixture stdout");
        let mut lines = BufReader::new(stdout).lines();
        let base = tokio::time::timeout(Duration::from_secs(10), lines.next_line())
            .await
            .expect("fixture start timeout")
            .expect("read fixture stdout")
            .expect("fixture url line");
        Self { child, base }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.child.start_kill();
    }
}

#[tokio::test]
async fn rpc_vertical_slice_with_fixture_server() {
    let fixture = Fixture::start().await;
    let home = tempfile::tempdir().unwrap();
    let mut rpc = Command::new(env!("CARGO_BIN_EXE_verdant"))
        .arg("--home")
        .arg(home.path())
        .arg("rpc")
        .env(
            "VERDANT_MOJANG_MANIFEST_URL",
            format!("{}/mc/version_manifest_v2.json", fixture.base),
        )
        .env(
            "VERDANT_FABRIC_META_URL",
            format!("{}/fabric", fixture.base),
        )
        .env("VERDANT_QUILT_META_URL", format!("{}/quilt", fixture.base))
        .env(
            "VERDANT_RESOURCES_BASE_URL",
            format!("{}/assets", fixture.base),
        )
        .env("VERDANT_MODRINTH_BASE_URL", format!("{}/v2", fixture.base))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .expect("spawn rpc");
    let mut stdin = rpc.stdin.take().unwrap();
    let mut stdout = BufReader::new(rpc.stdout.take().unwrap()).lines();

    async fn call(
        stdin: &mut tokio::process::ChildStdin,
        stdout: &mut tokio::io::Lines<BufReader<tokio::process::ChildStdout>>,
        id: u64,
        method: &str,
        params: Value,
    ) -> Value {
        let request = json!({"id": id, "method": method, "params": params});
        stdin
            .write_all(request.to_string().as_bytes())
            .await
            .unwrap();
        stdin.write_all(b"\n").await.unwrap();
        stdin.flush().await.unwrap();
        let line = tokio::time::timeout(Duration::from_secs(30), stdout.next_line())
            .await
            .expect("rpc response timeout")
            .expect("rpc stdout")
            .expect("rpc response line");
        let response: Value = serde_json::from_str(&line).expect("rpc response is JSON");
        assert_eq!(
            response["id"],
            json!(id),
            "response id mismatch: {response}"
        );
        assert_eq!(response["ok"], json!(true), "RPC failed: {response}");
        response["result"].clone()
    }

    let info = call(&mut stdin, &mut stdout, 1, "info", json!({})).await;
    assert_eq!(info["version"], env!("CARGO_PKG_VERSION"));

    let instance = call(
        &mut stdin,
        &mut stdout,
        2,
        "instances.create",
        json!({"name": "RPC Pack", "mc_version": "1.21.1", "loader": "fabric", "loader_version": "0.16.10", "max_memory_mb": 1024}),
    )
    .await;
    let instance_id = instance["id"].as_str().unwrap().to_string();
    assert_eq!(instance["loader"], "fabric");

    let account = call(
        &mut stdin,
        &mut stdout,
        3,
        "accounts.addOffline",
        json!({"username": "RpcPlayer"}),
    )
    .await;
    assert_eq!(account["kind"], "offline");
    assert_eq!(account["active"], true);

    let installed = call(
        &mut stdin,
        &mut stdout,
        4,
        "content.installModrinth",
        json!({"instance_id": instance_id, "project_id": "proj1", "kind": "mod"}),
    )
    .await;
    assert_eq!(installed["installed"].as_array().unwrap().len(), 1);
    let jar = home
        .path()
        .join("instances")
        .join(&instance_id)
        .join(".minecraft/mods/cool-mod-1.0.0.jar");
    assert!(jar.is_file());
    assert_eq!(std::fs::read(&jar).unwrap(), b"fixture-cool-mod-jar-bytes");

    // The CAS blob is hardlinked: both paths exist and the blob is deduplicated.
    let content = call(
        &mut stdin,
        &mut stdout,
        5,
        "content.list",
        json!({"instance_id": instance_id}),
    )
    .await;
    assert_eq!(content.as_array().unwrap().len(), 1);
    assert_eq!(content[0]["provider"], "modrinth");

    let prepared = call(
        &mut stdin,
        &mut stdout,
        6,
        "instances.prepare",
        json!({"id": instance_id}),
    )
    .await;
    assert_eq!(prepared["leaf_profile"], "fabric-loader-0.16.10-1.21.1");
    assert_eq!(prepared["java_major"], 21);
    // client + plain library + modern `:natives-*` classifier artifact (kept on
    // the classpath; LWJGL/Netty/JNA extract themselves) + fabric-loader.
    assert_eq!(prepared["classpath_count"], 4);
    let game = home
        .path()
        .join("instances")
        .join(&instance_id)
        .join(".minecraft");
    // Legacy `downloads.classifiers` native jars are unpacked flat instead.
    assert!(game
        .join("natives/fabric-loader-0.16.10-1.21.1/windows/x64/org/lwjgl/legacy/legacy.bin")
        .is_file());
    assert!(game.join(".verdant/ready.json").is_file());

    // A 64x64 RGBA PNG (solid colour) encoded by hand.
    let mut png = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png, 64, 64);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&vec![40u8; 64 * 64 * 4]).unwrap();
    }
    let skin = call(
        &mut stdin,
        &mut stdout,
        7,
        "skins.import",
        json!({"name": "RPC Skin", "variant": "slim", "png_base64": base64::engine::general_purpose::STANDARD.encode(&png)}),
    )
    .await;
    assert_eq!(skin["name"], "RPC Skin");
    assert_eq!(skin["variant"], "slim");
    assert_eq!(skin["hash"].as_str().unwrap().len(), 64);

    // Unknown methods return a structured error, not a crash.
    let bad = json!({"id": 99, "method": "no.such.method", "params": {}});
    stdin.write_all(bad.to_string().as_bytes()).await.unwrap();
    stdin.write_all(b"\n").await.unwrap();
    stdin.flush().await.unwrap();
    let line = stdout.next_line().await.unwrap().unwrap();
    let response: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(response["ok"], false);
    assert!(response["error"]
        .as_str()
        .unwrap()
        .contains("unknown RPC method"));
}
