use super::*;
use std::io::Write;
use verdant_core::config::Paths;
use verdant_core::hash::{sha1_hex, sha512_hex};
use verdant_providers::mojang::RuleContext;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn native_classifier_for_current_platform() -> String {
    let ctx = RuleContext::current();
    let suffix = match (ctx.os, ctx.arch) {
        ("windows", "x64") => "windows".to_string(),
        ("windows", "arm64") => "windows-arm64".to_string(),
        ("windows", "x86") => "windows-x86".to_string(),
        ("osx", "x64") => "macos".to_string(),
        ("osx", "arm64") => "macos-arm64".to_string(),
        ("linux", "x64") => "linux".to_string(),
        ("linux", "arm64") => "linux-arm64".to_string(),
        (os, arch) => format!("{os}-{arch}"),
    };
    format!("natives-{suffix}")
}

fn tiny_zip(name: &str, body: &[u8]) -> Vec<u8> {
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

#[tokio::test]
async fn prepare_fabric_instance_downloads_verifies_extracts_and_uses_fast_path() {
    let dir = tempfile::tempdir().unwrap();
    let server = MockServer::start().await;
    let ctx = RuleContext::current();
    let native_classifier = native_classifier_for_current_platform();

    let lib_body = b"library-jar-bytes";
    let client_body = b"client-jar-bytes";
    let fabric_body = b"fabric-loader-bytes";
    let native_body = tiny_zip("native.bin", b"native-library");
    let legacy_native_body = tiny_zip("legacy-native.bin", b"legacy-native-library");
    let asset_body = b"{\"hello\":\"world\"}";
    let asset_hash = sha1_hex(asset_body);
    let asset_index_body = serde_json::to_vec(&serde_json::json!({
        "objects": {
            "minecraft/lang/test.json": {"hash": asset_hash, "size": asset_body.len()}
        }
    }))
    .unwrap();

    for (route, body) in [
        ("/files/lib.jar", lib_body.as_slice()),
        ("/files/client.jar", client_body.as_slice()),
        (
            "/maven/net/fabricmc/fabric-loader/0.16.10/fabric-loader-0.16.10.jar",
            fabric_body.as_slice(),
        ),
        ("/files/native.jar", native_body.as_slice()),
        ("/files/legacy-native.jar", legacy_native_body.as_slice()),
    ] {
        Mock::given(method("GET"))
            .and(path(route))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(body.to_vec()))
            .mount(&server)
            .await;
    }
    Mock::given(method("GET"))
        .and(path("/assets/index.json"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(asset_index_body.clone()))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path(format!("/assets/{}/{}", &asset_hash[..2], asset_hash)))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(asset_body.to_vec()))
        .mount(&server)
        .await;

    let base = server.uri();
    let manifest_url = format!("{base}/mc/version_manifest_v2.json");
    Mock::given(method("GET"))
        .and(path("/mc/version_manifest_v2.json"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "latest": {"release": "1.21.1", "snapshot": "1.21.1"},
            "versions": [{"id": "1.21.1", "type": "release", "url": format!("{base}/mc/1.21.1.json")}]
        })))
        .mount(&server)
        .await;

    // Rules allow only the current OS for the native entry.
    let mut os_rule = serde_json::Map::new();
    os_rule.insert("name".into(), serde_json::Value::String(ctx.os.to_string()));
    let mut legacy_natives = serde_json::Map::new();
    legacy_natives.insert(
        ctx.os.to_string(),
        serde_json::Value::String("natives-legacy".into()),
    );
    let version_json = serde_json::json!({
        "id": "1.21.1", "type": "release", "mainClass": "net.minecraft.client.main.Main",
        "arguments": {
            "jvm": ["-Djava.library.path=${natives_directory}", "-cp", "${classpath}"],
            "game": ["--username", "${auth_player_name}"]
        },
        "libraries": [
            {
                "name": "com.example:lib:1.0",
                "downloads": {"artifact": {
                    "path": "com/example/lib/1.0/lib-1.0.jar",
                    "sha1": sha1_hex(lib_body), "size": lib_body.len(),
                    "url": format!("{base}/files/lib.jar")
                }}
            },
            {
                "name": format!("org.lwjgl:lwjgl:3.3.3:{native_classifier}"),
                "rules": [{"action": "allow", "os": {"name": ctx.os}}],
                "downloads": {"artifact": {
                    "path": format!("org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3-{native_classifier}.jar"),
                    "sha1": sha1_hex(&native_body), "size": native_body.len(),
                    "url": format!("{base}/files/native.jar")
                }}
            },
            {
                "name": "com.example:legacy:1.0",
                "natives": legacy_natives,
                "extract": {"exclude": ["META-INF/"]},
                "downloads": {"classifiers": {
                    "natives-legacy": {
                        "path": "com/example/legacy/1.0/legacy-1.0-natives-legacy.jar",
                        "sha1": sha1_hex(&legacy_native_body), "size": legacy_native_body.len(),
                        "url": format!("{base}/files/legacy-native.jar")
                    }
                }}
            }
        ],
        "downloads": {"client": {
            "url": format!("{base}/files/client.jar"), "sha1": sha1_hex(client_body), "size": client_body.len()
        }},
        "assetIndex": {
            "id": "test-index", "sha1": sha1_hex(&asset_index_body), "size": asset_index_body.len(),
            "totalSize": asset_body.len(), "url": format!("{base}/assets/index.json")
        },
        "javaVersion": {"component": "java-runtime-delta", "majorVersion": 21}
    });
    Mock::given(method("GET"))
        .and(path("/mc/1.21.1.json"))
        .respond_with(ResponseTemplate::new(200).set_body_json(version_json))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/fabric/versions/loader/1.21.1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
            {"loader": {"version": "0.17.0-beta.1", "stable": false}},
            {"loader": {"version": "0.16.10", "stable": true}}
        ])))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/fabric/versions/loader/1.21.1/0.16.10/profile/json"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "id": "fabric-loader-0.16.10-1.21.1",
            "inheritsFrom": "1.21.1", "type": "release",
            "mainClass": "net.fabricmc.loader.impl.launch.knot.KnotClient",
            "arguments": {"jvm": ["-DFabricMcEmu= net.minecraft.client.main.Main "], "game": ["--fabric", "1"]},
            "libraries": [{
                "name": "net.fabricmc:fabric-loader:0.16.10",
                "url": format!("{base}/maven/"),
                "sha1": sha1_hex(fabric_body), "size": fabric_body.len()
            }]
        })))
        .mount(&server)
        .await;

    let paths = Paths::from_root(dir.path());
    let config = ServiceConfig {
        modrinth_base_url: Some(base.clone()),
        curseforge: None,
        mojang_manifest_url: Some(manifest_url),
        fabric_meta_url: Some(format!("{base}/fabric")),
        quilt_meta_url: Some(format!("{base}/quilt")),
        adoptium_base_url: None,
        skin_api_base_url: None,
        resources_base_url: Some(format!("{base}/assets")),
        microsoft_client_id: None,
        ..ServiceConfig::default()
    };
    let service = LauncherService::new(paths.clone(), config).unwrap();
    let rec = service
        .create_instance(
            "Fabric Test",
            "1.21.1",
            verdant_core::model::Loader::Fabric,
            Some("0.16.10"),
            Some(2048),
        )
        .await
        .unwrap();

    let fresh_health = service.check_instance_health(&rec.id).await.unwrap();
    assert!(
        fresh_health.ok && fresh_health.skipped,
        "unprepared instance should skip health checks"
    );

    let prepared = service
        .prepare_instance(&rec.id, &CancellationToken::new())
        .await
        .unwrap();
    let healthy = service.check_instance_health(&rec.id).await.unwrap();
    assert!(healthy.ok && !healthy.skipped, "health: {healthy:?}");
    assert_eq!(prepared.leaf_id, "fabric-loader-0.16.10-1.21.1");
    assert_eq!(prepared.vanilla_id, "1.21.1");
    assert_eq!(prepared.java_major, 21);
    assert_eq!(prepared.assets_index, "test-index");

    let game = paths.game_dir(&rec.id);
    assert_eq!(
        std::fs::read(game.join("libraries/com/example/lib/1.0/lib-1.0.jar")).unwrap(),
        lib_body
    );
    assert_eq!(
        std::fs::read(game.join(format!(
            "libraries/org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3-{native_classifier}.jar"
        )))
        .unwrap(),
        native_body
    );
    assert_eq!(
        std::fs::read(
            game.join("libraries/net/fabricmc/fabric-loader/0.16.10/fabric-loader-0.16.10.jar")
        )
        .unwrap(),
        fabric_body
    );
    assert_eq!(
        std::fs::read(game.join("versions/1.21.1/1.21.1.jar")).unwrap(),
        client_body
    );
    // Legacy `natives` classifier jars are extracted into the natives dir.
    assert_eq!(
        std::fs::read(game.join("natives/fabric-loader-0.16.10-1.21.1/legacy-native.bin")).unwrap(),
        b"legacy-native-library"
    );
    // Modern Mojang native classifier jars stay on the classpath and extract
    // themselves (LWJGL/JNA/Netty), so we must not unpack them flat.
    assert!(!game
        .join("natives/fabric-loader-0.16.10-1.21.1/native.bin")
        .exists());
    assert!(game
        .join("natives/fabric-loader-0.16.10-1.21.1/lwjgl")
        .is_dir());
    let asset_path = paths
        .assets_dir
        .join("objects")
        .join(&asset_hash[..2])
        .join(&asset_hash);
    assert_eq!(std::fs::read(&asset_path).unwrap(), asset_body);
    assert!(paths.assets_dir.join("indexes/test-index.json").is_file());
    assert!(game.join("launcher_profiles.json").is_file());
    assert!(game.join(".verdant/ready.json").is_file());

    // Classpath: normal library + modern native-classifier jar + fabric
    // library + client jar; legacy extracted native jar is excluded.
    assert_eq!(prepared.classpath.len(), 4);
    assert!(prepared
        .classpath
        .iter()
        .any(|p| p.ends_with("lib-1.0.jar")));
    assert!(prepared
        .classpath
        .iter()
        .any(|p| p.ends_with("fabric-loader-0.16.10.jar")));
    assert!(prepared.classpath.iter().any(|p| p.ends_with("1.21.1.jar")));
    assert!(prepared.classpath.iter().any(|p| {
        let s = p.to_string_lossy();
        s.contains("lwjgl-3.3.3-natives-") && s.ends_with(".jar")
    }));
    assert!(!prepared
        .classpath
        .iter()
        .any(|p| p.to_string_lossy().contains("legacy-1.0-natives-legacy")));

    // Content-addressed: all downloaded artifacts are deduplicated blobs.
    assert!(service.cas.has(&sha512_hex(lib_body)));
    assert!(service.cas.has(&sha512_hex(&native_body)));
    assert!(service.cas.has(&sha512_hex(&legacy_native_body)));
    assert!(service.cas.has(&sha512_hex(client_body)));

    // Second call takes the marker fast path and performs no new downloads.
    let requests_before = server.received_requests().await.unwrap().len();
    let again = service
        .prepare_instance(&rec.id, &CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(again.classpath, prepared.classpath);
    let requests_after = server.received_requests().await.unwrap().len();
    assert_eq!(
        requests_before, requests_after,
        "fast path must not hit the network"
    );

    // Repair forces re-verification from disk/CAS; the network may be consulted
    // only for profiles, but no file hash mismatch should occur.
    let repaired = service
        .repair_instance(&rec.id, &CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(repaired.classpath, prepared.classpath);

    // Corrupting a library in place also corrupts the shared hardlink in the
    // CAS. The fast path only checks existence and would miss it; repair must
    // detect the checksum mismatch and restore the original bytes from the
    // network, replacing the bad blob instead of reusing it.
    let lib_path =
        game.join("libraries/net/fabricmc/fabric-loader/0.16.10/fabric-loader-0.16.10.jar");
    let mut perms = std::fs::metadata(&lib_path).unwrap().permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    perms.set_readonly(false);
    std::fs::set_permissions(&lib_path, perms).unwrap();
    std::fs::write(&lib_path, b"corrupted-in-place").unwrap();
    let cached = service
        .prepare_instance(&rec.id, &CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(cached.classpath, prepared.classpath);
    assert_eq!(
        std::fs::read(&lib_path).unwrap(),
        b"corrupted-in-place",
        "the install fast path is existence-based"
    );
    let repaired = service
        .repair_instance(&rec.id, &CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(repaired.classpath, prepared.classpath);
    assert_eq!(
        std::fs::read(&lib_path).unwrap(),
        fabric_body,
        "repair must restore a corrupted library"
    );
    assert!(service.cas.has(&sha512_hex(fabric_body)));

    // Removing a required file is reported by the non-destructive health check.
    std::fs::remove_file(game.join("versions/1.21.1/1.21.1.jar")).unwrap();
    let broken = service.check_instance_health(&rec.id).await.unwrap();
    assert!(!broken.ok && !broken.skipped, "health: {broken:?}");
    assert!(broken
        .messages
        .iter()
        .any(|m| m.contains("Missing client jar")));
}

#[tokio::test]
async fn prepare_rejects_vanilla_instance_without_client_download() {
    let dir = tempfile::tempdir().unwrap();
    let server = MockServer::start().await;
    let base = server.uri();
    let manifest_url = format!("{base}/manifest.json");
    Mock::given(method("GET"))
        .and(path("/manifest.json"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "latest": {"release": "1.0", "snapshot": "1.0"},
            "versions": [{"id": "1.0", "type": "release", "url": format!("{base}/1.0.json")}]
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/1.0.json"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "id": "1.0", "type": "release", "mainClass": "Main",
            "libraries": [], "arguments": {"game": ["--x"], "jvm": []}
        })))
        .mount(&server)
        .await;
    let paths = Paths::from_root(dir.path());
    let service = LauncherService::new(
        paths,
        ServiceConfig {
            mojang_manifest_url: Some(manifest_url),
            ..ServiceConfig::default()
        },
    )
    .unwrap();
    let rec = service
        .create_instance(
            "Broken",
            "1.0",
            verdant_core::model::Loader::Vanilla,
            None,
            None,
        )
        .await
        .unwrap();
    let err = service
        .prepare_instance(&rec.id, &CancellationToken::new())
        .await
        .unwrap_err();
    assert!(err.to_string().contains("client download"));
}

#[tokio::test]
async fn playtime_accumulates_and_ranks_last_played() {
    let dir = tempfile::tempdir().unwrap();
    let service =
        LauncherService::new(Paths::from_root(dir.path()), ServiceConfig::default()).unwrap();
    let a = service
        .create_instance(
            "A",
            "1.21.1",
            verdant_core::model::Loader::Vanilla,
            None,
            None,
        )
        .await
        .unwrap();
    let b = service
        .create_instance(
            "B",
            "1.21.1",
            verdant_core::model::Loader::Vanilla,
            None,
            None,
        )
        .await
        .unwrap();
    service.store.touch_playtime(&a.id, 12_345).await.unwrap();
    let updated = service.store.get_instance(&a.id).await.unwrap();
    assert_eq!(updated.total_play_ms, 12_345);
    assert!(updated.last_played_at.is_some());
    let list = service.store.list_instances().await.unwrap();
    assert_eq!(
        list[0].id, a.id,
        "most recently played instance sorts first"
    );
    assert_eq!(list[1].id, b.id);
}
