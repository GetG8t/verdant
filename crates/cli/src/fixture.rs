//! Local HTTP fixture server for deterministic smoke tests and RPC demos.
//! It serves a tiny fake "Minecraft 1.21.1 + Fabric" universe; it is NOT a
//! replacement for real Mojang/Modrinth data and is only used when explicitly
//! started with `verdant dev fixture-server` or in tests.

use std::io::Write;
use std::sync::Arc;

use axum::extract::{Path as AxPath, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Value};

use verdant_core::hash::{sha1_hex, sha512_hex};

pub const LIB_BODY: &[u8] = b"fixture-library-jar-bytes";
pub const CLIENT_BODY: &[u8] = b"fixture-client-jar-bytes";
pub const FABRIC_BODY: &[u8] = b"fixture-fabric-loader-bytes";
pub const ASSET_BODY: &[u8] = br#"{"text":"fixture asset"}"#;
pub const MOD_BODY: &[u8] = b"fixture-cool-mod-jar-bytes";

/// Optional real JVM fixture: when `VERDANT_FIXTURE_CLIENT_JAR` points to a
/// jar, it is served as the "client jar" and its hash is written to the
/// version JSON. The smoke script compiles `fixtures/FixtureMain.java` into
/// that jar so the launcher can run a real `java` process end-to-end.
pub fn client_jar_bytes() -> Vec<u8> {
    if let Ok(path) = std::env::var("VERDANT_FIXTURE_CLIENT_JAR") {
        if let Ok(bytes) = std::fs::read(&path) {
            if !bytes.is_empty() {
                return bytes;
            }
        }
    }
    CLIENT_BODY.to_vec()
}

pub fn native_classifier() -> String {
    let os = if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    };
    let suffix = match (os, std::env::consts::ARCH) {
        ("windows", "x86_64") => "windows".to_string(),
        ("windows", "aarch64") => "windows-arm64".to_string(),
        ("windows", "x86") => "windows-x86".to_string(),
        ("macos", "x86_64") => "macos".to_string(),
        ("macos", "aarch64") => "macos-arm64".to_string(),
        ("linux", "x86_64") => "linux".to_string(),
        ("linux", "aarch64") => "linux-arm64".to_string(),
        (os, arch) => format!("{os}-{arch}"),
    };
    format!("natives-{suffix}")
}

fn tiny_zip(name: &str, body: &[u8]) -> Vec<u8> {
    use std::io::Write as _;
    let mut cursor = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut cursor);
        writer
            .start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        writer.write_all(body).unwrap();
        writer.finish().unwrap();
    }
    cursor.into_inner()
}

pub fn native_zip() -> Vec<u8> {
    tiny_zip("native.bin", b"fixture-native-library")
}

/// Legacy `downloads.classifiers` jar extracted flat into the natives dir.
pub fn legacy_native_zip() -> Vec<u8> {
    tiny_zip(
        "windows/x64/org/lwjgl/legacy/legacy.bin",
        b"fixture-legacy-native-library",
    )
}

fn asset_index_body() -> Vec<u8> {
    let asset_hash = sha1_hex(ASSET_BODY);
    serde_json::to_vec(&json!({
        "objects": {
            "minecraft/lang/fixture.json": {"hash": asset_hash, "size": ASSET_BODY.len()}
        }
    }))
    .unwrap()
}

fn version_json(base: &str) -> Value {
    let os = if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "osx"
    } else {
        "linux"
    };
    let classifier = native_classifier();
    let native = native_zip();
    let legacy_native = legacy_native_zip();
    let index = asset_index_body();
    let client = client_jar_bytes();
    json!({
        "id": "1.21.1", "type": "release", "mainClass": "net.minecraft.client.main.Main",
        "arguments": {
            "jvm": ["-Djava.library.path=${natives_directory}", "-Dminecraft.launcher.brand=${launcher_name}", "-cp", "${classpath}"],
            "game": ["--username", "${auth_player_name}", "--version", "${version_name}", "--gameDir", "${game_directory}", "--assetsDir", "${assets_root}", "--assetIndex", "${assets_index_name}", "--uuid", "${auth_uuid}", "--accessToken", "${auth_access_token}", "--userType", "${user_type}", "--versionType", "${version_type}"]
        },
        "libraries": [
            {
                "name": "com.example:lib:1.0",
                "downloads": {"artifact": {
                    "path": "com/example/lib/1.0/lib-1.0.jar",
                    "sha1": sha1_hex(LIB_BODY), "size": LIB_BODY.len(),
                    "url": format!("{base}/files/lib.jar")
                }}
            },
            {
                // Modern manifest shape (1.19+): the `:natives-*` classifier
                // artifact (plus any plain artifact) stays on the classpath and
                // is extracted at runtime by LWJGL/Netty/JNA.
                "name": format!("org.lwjgl:lwjgl:3.3.3:{classifier}"),
                "rules": [{"action": "allow", "os": {"name": os}}],
                "downloads": {"artifact": {
                    "path": format!("org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3-{classifier}.jar"),
                    "sha1": sha1_hex(&native), "size": native.len(),
                    "url": format!("{base}/files/native.jar")
                }}
            },
            {
                // Legacy (pre-1.19) manifest shape: a `natives` OS map picks a
                // classifier jar from `downloads.classifiers`; Verdant extracts
                // these jars flat into the natives directory.
                "name": "com.example:legacy-native:1.0",
                "rules": [{"action": "allow", "os": {"name": os}}],
                "natives": {"windows": "natives-64", "osx": "natives-64", "linux": "natives-64"},
                "extract": {"exclude": ["META-INF/"]},
                "downloads": {"classifiers": {
                    "natives-64": {
                        "path": "com/example/legacy-native/1.0/legacy-native-1.0-natives-64.jar",
                        "sha1": sha1_hex(&legacy_native), "size": legacy_native.len(),
                        "url": format!("{base}/files/legacy-native.jar")
                    }
                }}
            }
        ],
        "downloads": {"client": {
            "url": format!("{base}/files/client.jar"),
            "sha1": sha1_hex(&client), "size": client.len()
        }},
        "assetIndex": {
            "id": "fixture-index", "sha1": sha1_hex(&index), "size": index.len(),
            "totalSize": ASSET_BODY.len(), "url": format!("{base}/assets/index.json")
        },
        "javaVersion": {"component": "java-runtime-delta", "majorVersion": 21}
    })
}

pub fn manifest_json(base: &str) -> Value {
    json!({
        "latest": {"release": "1.21.1", "snapshot": "1.21.1"},
        "versions": [{"id": "1.21.1", "type": "release", "url": format!("{base}/mc/1.21.1.json")}]
    })
}

pub fn fabric_profile_json(base: &str) -> Value {
    json!({
        "id": "fabric-loader-0.16.10-1.21.1",
        "inheritsFrom": "1.21.1", "type": "release",
        // The fixture client jar implements net.minecraft.client.main.Main, so
        // the fake Fabric profile points at it; the classpath still carries a
        // synthetic loader jar for argument/classpath verification.
        "mainClass": "net.minecraft.client.main.Main",
        "arguments": {
            "jvm": ["-DFabricMcEmu= net.minecraft.client.main.Main "],
            "game": ["--fabric", "1"]
        },
        "libraries": [{
            "name": "net.fabricmc:fabric-loader:0.16.10",
            "url": format!("{base}/maven/"),
            "sha1": sha1_hex(FABRIC_BODY), "size": FABRIC_BODY.len()
        }]
    })
}

pub fn mod_project_json() -> Value {
    json!({
        "id": "proj1", "slug": "fixture-mod", "title": "Fixture Mod", "description": "A deterministic test mod.",
        "project_type": "mod", "icon_url": null, "categories": ["fabric"], "additional_categories": [],
        "game_versions": ["1.21.1"], "loaders": ["fabric"], "downloads": 1, "followers": 1
    })
}

pub fn mod_version_json(base: &str) -> Value {
    json!([{
        "id": "ver1", "project_id": "proj1", "name": "Fixture Mod", "version_number": "1.0.0",
        "version_type": "release", "game_versions": ["1.21.1"], "loaders": ["fabric"],
        "dependencies": [], "date_published": "2026-01-01T00:00:00Z", "downloads": 1,
        "files": [{
            "url": format!("{base}/files/cool-mod-1.0.0.jar"),
            "filename": "cool-mod-1.0.0.jar", "primary": true, "size": MOD_BODY.len(),
            "hashes": {"sha1": sha1_hex(MOD_BODY), "sha512": sha512_hex(MOD_BODY)}
        }]
    }])
}

pub fn search_json() -> Value {
    json!({
        "hits": [{
            "project_id": "proj1", "project_type": "mod", "slug": "fixture-mod",
            "author": "verdant", "title": "Fixture Mod", "description": "A deterministic test mod.",
            "categories": ["fabric"], "display_categories": ["fabric"], "versions": ["1.21.1"],
            "downloads": 1, "follows": 1, "icon_url": null, "date_modified": "2026-01-01T00:00:00Z"
        }],
        "offset": 0, "limit": 20, "total_hits": 1
    })
}

pub async fn serve(port: u16) -> verdant_core::Result<()> {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    let addr = listener.local_addr()?;
    let base = format!("http://{addr}");
    println!("{base}");
    let _ = std::io::stdout().flush();
    let state: Arc<String> = Arc::new(base);
    let app = Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/mc/version_manifest_v2.json", get(manifest))
        .route("/mc/1.21.1.json", get(version))
        .route("/fabric/versions/loader/1.21.1", get(fabric_loader_list))
        .route(
            "/fabric/versions/loader/1.21.1/0.16.10/profile/json",
            get(fabric_profile),
        )
        .route("/files/lib.jar", get(|| async { LIB_BODY.to_vec() }))
        .route("/files/client.jar", get(|| async { client_jar_bytes() }))
        .route(
            "/files/fabric-loader.jar",
            get(|| async { FABRIC_BODY.to_vec() }),
        )
        .route(
            "/maven/net/fabricmc/fabric-loader/0.16.10/fabric-loader-0.16.10.jar",
            get(|| async { FABRIC_BODY.to_vec() }),
        )
        .route("/files/native.jar", get(|| async { native_zip() }))
        .route(
            "/files/legacy-native.jar",
            get(|| async { legacy_native_zip() }),
        )
        .route(
            "/files/cool-mod-1.0.0.jar",
            get(|| async { MOD_BODY.to_vec() }),
        )
        .route("/assets/index.json", get(|| async { asset_index_body() }))
        .route("/assets/{dir}/{file}", get(asset_object))
        .route(
            "/v2/version_files",
            post(|| async { Json(json!({"files": []})) }),
        )
        .route(
            "/v2/version/files",
            post(|| async { Json(json!({"files": []})) }),
        )
        .route("/v2/search", get(search))
        .route(
            "/v2/project/proj1",
            get(|| async { Json(mod_project_json()) }),
        )
        .route("/v2/project/proj1/version", get(mod_versions))
        .route("/v2/version/ver1", get(mod_version_single))
        .with_state(state);
    axum::serve(listener, app)
        .await
        .map_err(|e| verdant_core::Error::other(e.to_string()))?;
    Ok(())
}

async fn manifest(State(base): State<Arc<String>>) -> Json<Value> {
    Json(manifest_json(&base))
}

async fn version(State(base): State<Arc<String>>) -> Json<Value> {
    Json(version_json(&base))
}

async fn fabric_loader_list() -> Json<Value> {
    Json(json!([{"loader": {"version": "0.16.10", "stable": true}}]))
}

async fn fabric_profile(State(base): State<Arc<String>>) -> Json<Value> {
    Json(fabric_profile_json(&base))
}

async fn asset_object(AxPath((dir, file)): AxPath<(String, String)>) -> Vec<u8> {
    let hash = sha1_hex(ASSET_BODY);
    if dir == hash[..2] && file == hash {
        ASSET_BODY.to_vec()
    } else {
        Vec::new()
    }
}

async fn search() -> Json<Value> {
    // Search result icon URLs are omitted in fixture mode; the UI treats
    // missing icons as a placeholder. The base is irrelevant for smoke tests.
    Json(search_json())
}

async fn mod_versions(State(base): State<Arc<String>>) -> Json<Value> {
    Json(mod_version_json(&base))
}

async fn mod_version_single(State(base): State<Arc<String>>) -> Json<Value> {
    let versions = mod_version_json(&base);
    Json(versions[0].clone())
}
