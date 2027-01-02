use super::super::helpers::ServiceConfig;
use super::*;
use verdant_core::config::Paths;
use verdant_core::hash::{sha1_hex, sha512_hex};
use verdant_core::model::{AccountKind, Loader};
use verdant_providers::curseforge::CurseForgeConfig;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

async fn test_service() -> (tempfile::TempDir, LauncherService, MockServer) {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::from_root(dir.path());
    let server = MockServer::start().await;
    let config = ServiceConfig {
        modrinth_base_url: Some(server.uri()),
        curseforge: Some(CurseForgeConfig {
            api_key: "cf-test-key".into(),
            base_url: server.uri(),
        }),
        ..ServiceConfig::default()
    };
    let service = LauncherService::new(paths, config).unwrap();
    (dir, service, server)
}

#[tokio::test]
async fn catalog_modrinth_pack_creates_an_isolated_instance_from_archive_metadata() {
    use std::io::{Cursor, Write};

    let (_dir, service, server) = test_service().await;
    let existing = service
        .create_instance(
            "Catalog Pack",
            "1.21.1",
            Loader::Fabric,
            Some("0.16.10"),
            None,
        )
        .await
        .unwrap();
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    writer.start_file("modrinth.index.json", options).unwrap();
    writer
        .write_all(
            json!({
                "formatVersion": 1, "game": "minecraft", "versionId": "1", "name": "Catalog Pack",
                "files": [], "dependencies": { "minecraft": "1.21.1", "fabric-loader": "0.16.10" }
            })
            .to_string()
            .as_bytes(),
        )
        .unwrap();
    writer
        .start_file("overrides/config/catalog.txt", options)
        .unwrap();
    writer.write_all(b"catalog pack configuration").unwrap();
    let archive = writer.finish().unwrap().into_inner();

    Mock::given(method("GET"))
        .and(path("/project/catalog/version"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([{
            "id": "v1", "project_id": "catalog", "name": "Catalog Pack", "version_number": "1",
            "version_type": "release", "files": [{"primary": true, "filename": "catalog.mrpack",
            "url": format!("{}/catalog.mrpack", server.uri()), "size": archive.len(),
            "hashes": {"sha1": sha1_hex(&archive), "sha512": sha512_hex(&archive)}}]
        }])))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/project/catalog"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "catalog", "slug": "catalog", "title": "Catalog Pack", "description": "A pack",
            "project_type": "modpack", "icon_url": "https://cdn.modrinth.com/data/catalog/icon.png"
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/catalog.mrpack"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(archive))
        .mount(&server)
        .await;

    let outcome = service
        .install_modrinth_modpack("catalog", None, &CancellationToken::new())
        .await
        .unwrap();
    let instance = outcome.instance.unwrap();
    assert_eq!(instance.name, "Catalog Pack (2)");
    assert_eq!(instance.mc_version, "1.21.1");
    assert_eq!(instance.loader, Loader::Fabric);
    assert_eq!(instance.loader_version.as_deref(), Some("0.16.10"));
    assert_eq!(
        instance.icon.as_deref(),
        Some("https://cdn.modrinth.com/data/catalog/icon.png")
    );
    assert!(outcome.manual.is_empty());
    let config = "config/catalog.txt";
    assert_eq!(
        std::fs::read(service.paths.game_dir(&instance.id).join(config)).unwrap(),
        b"catalog pack configuration"
    );
    assert!(!service.paths.game_dir(&existing.id).join(config).exists());
}

#[tokio::test]
async fn local_mrpack_archive_creates_a_new_instance() {
    let (dir, service, _server) = test_service().await;
    let manifest = serde_json::json!({
        "formatVersion": 1, "game": "minecraft", "versionId": "1.0.0", "name": "Local Pack",
        "files": [],
        "dependencies": {"minecraft": "1.21.1", "fabric-loader": "0.16.10"}
    });
    let pack_path = dir.path().join("local-pack.mrpack");
    write_mrpack(
        &pack_path,
        &manifest,
        &[("overrides/config/local.txt", b"local pack config")],
    );

    let outcome = service
        .install_local_pack_archive(&pack_path, &CancellationToken::new())
        .await
        .unwrap();
    let instance = outcome.instance.unwrap();
    assert_eq!(instance.name, "Local Pack");
    assert_eq!(instance.mc_version, "1.21.1");
    assert_eq!(instance.loader, Loader::Fabric);
    assert_eq!(instance.loader_version.as_deref(), Some("0.16.10"));
    assert_eq!(
        std::fs::read(
            service
                .paths
                .game_dir(&instance.id)
                .join("config/local.txt")
        )
        .unwrap(),
        b"local pack config"
    );
}

#[tokio::test]
async fn catalog_curseforge_restricted_archive_returns_manual_link_without_instance() {
    let (_dir, service, server) = test_service().await;
    for (route, body) in [
        (
            "/mods/42/files/100",
            json!({"data": {"id": 100, "modId": 42, "displayName": "Pack", "fileName": "pack.zip", "downloadUrl": null}}),
        ),
        ("/mods/42/files/100/download-url", json!({"data": null})),
        (
            "/mods/42",
            json!({"data": {"id": 42, "name": "Pack", "slug": "restricted-pack"}}),
        ),
    ] {
        Mock::given(method("GET"))
            .and(path(route))
            .respond_with(ResponseTemplate::new(200).set_body_json(body))
            .mount(&server)
            .await;
    }
    let outcome = service
        .install_curseforge_modpack(42, Some(100), &CancellationToken::new())
        .await
        .unwrap();
    assert!(outcome.instance.is_none());
    assert!(service.store.list_instances().await.unwrap().is_empty());
    assert!(
        matches!(&outcome.manual[..], [ManualDownload::AuthorDisallowed { web_url, .. }]
        if web_url == "https://www.curseforge.com/minecraft/modpacks/restricted-pack/files/100")
    );
}

#[tokio::test]
async fn offline_accounts_are_explicitly_flagged_and_stable() {
    let (_dir, service, _server) = test_service().await;
    assert!(service.add_offline_account("ab").await.is_err());
    assert!(service.add_offline_account("bad name").await.is_err());
    let a = service.add_offline_account("Steve").await.unwrap();
    assert_eq!(a.kind, AccountKind::Offline);
    assert!(a.active);
    assert!(matches!(
        service.add_offline_account("Steve").await,
        Err(Error::Conflict(_))
    ));
    let b = service.add_offline_account("Alex").await.unwrap();
    assert!(!b.active);
    service.set_active_account(&b.id).await.unwrap();
    let accounts = service.store.list_accounts().await.unwrap();
    assert!(accounts.iter().find(|x| x.id == b.id).unwrap().active);
    assert!(!accounts.iter().find(|x| x.id == a.id).unwrap().active);
    service.remove_account(&b.id).await.unwrap();
    assert!(service
        .store
        .list_accounts()
        .await
        .unwrap()
        .iter()
        .any(|x| x.id == a.id && x.active));
}

#[tokio::test]
async fn offline_accounts_cannot_use_skin_api() {
    let (_dir, service, _server) = test_service().await;
    service.add_offline_account("Steve").await.unwrap();
    assert!(matches!(
        service.list_capes(None).await,
        Err(Error::Unsupported(_))
    ));
    assert!(matches!(
        service.apply_skin("missing", None, None).await,
        Err(Error::NotFound(_))
    ));
}

#[tokio::test]
async fn content_toggle_remove_and_path_validation() {
    let (_dir, service, _server) = test_service().await;
    let rec = service
        .create_instance("Modded", "1.21.1", Loader::Fabric, Some("0.16.10"), None)
        .await
        .unwrap();
    let game = service.paths.game_dir(&rec.id);
    std::fs::create_dir_all(game.join("mods")).unwrap();
    std::fs::write(game.join("mods/test.jar"), b"jar").unwrap();
    let content = base_content(&rec.id, "c1", "test.jar", ContentKind::Mod);
    service.store.upsert_content(&content).await.unwrap();
    service.set_content_enabled("c1", false).await.unwrap();
    assert!(game.join("mods/test.jar.disabled").is_file());
    assert!(!game.join("mods/test.jar").exists());
    service.set_content_enabled("c1", true).await.unwrap();
    assert!(game.join("mods/test.jar").is_file());
    service.remove_content("c1").await.unwrap();
    assert!(!game.join("mods/test.jar").exists());

    // Traversal filenames are rejected before anything is deleted.
    let evil = base_content(&rec.id, "evil", "../outside.jar", ContentKind::Mod);
    service.store.upsert_content(&evil).await.unwrap();
    assert!(service.remove_content("evil").await.is_err());
}

#[tokio::test]
async fn install_modrinth_project_via_plan_and_switch_versions() {
    let (_dir, service, server) = test_service().await;
    let rec = service
        .create_instance("Modded", "1.21.1", Loader::Fabric, Some("0.16.10"), None)
        .await
        .unwrap();
    let game = service.paths.game_dir(&rec.id);

    let body_v1 = b"mod version one";
    Mock::given(method("GET"))
        .and(path("/project/proj1/version"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!([{
                "id": "ver1", "project_id": "proj1", "name": "Cool Mod", "version_number": "1.0.0",
                "version_type": "release", "game_versions": ["1.21.1"], "loaders": ["fabric"],
                "dependencies": [], "date_published": "2026-01-01T00:00:00Z", "downloads": 1,
                "files": [{"url": format!("{}/files/cool-mod-1.0.0.jar", server.uri()),
                    "filename": "cool-mod-1.0.0.jar", "primary": true, "size": body_v1.len(),
                    "hashes": {"sha1": sha1_hex(body_v1), "sha512": sha512_hex(body_v1)}}]
            }])),
        )
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/project/proj1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "id": "proj1", "slug": "cool-mod", "title": "Cool Mod", "description": "d",
            "project_type": "mod", "icon_url": null, "categories": [], "additional_categories": [],
            "game_versions": ["1.21.1"], "loaders": ["fabric"], "downloads": 1, "followers": 1
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/files/cool-mod-1.0.0.jar"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(body_v1.to_vec()))
        .mount(&server)
        .await;

    let outcome = service
        .install_modrinth_project(
            &rec.id,
            "proj1",
            ContentKind::Mod,
            None,
            &CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(
        outcome.installed.len(),
        1,
        "warnings={:?} conflicts={:?} manual={:?}",
        outcome.warnings,
        outcome.conflicts,
        outcome.manual
    );
    assert_eq!(
        std::fs::read(game.join("mods/cool-mod-1.0.0.jar")).unwrap(),
        body_v1
    );
    let stored = service.store.list_content(&rec.id).await.unwrap();
    assert_eq!(stored.len(), 1);
    assert!(service.cas.has(&sha512_hex(body_v1)));

    let body_v2 = b"mod version two!!";
    Mock::given(method("GET"))
        .and(path("/version/ver2"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "id": "ver2", "project_id": "proj1", "name": "Cool Mod", "version_number": "2.0.0",
            "version_type": "release", "game_versions": ["1.21.1"], "loaders": ["fabric"],
            "dependencies": [], "date_published": "2026-02-01T00:00:00Z", "downloads": 2,
            "files": [{"url": format!("{}/files/cool-mod-2.0.0.jar", server.uri()),
                "filename": "cool-mod-2.0.0.jar", "primary": true, "size": body_v2.len(),
                "hashes": {"sha1": sha1_hex(body_v2), "sha512": sha512_hex(body_v2)}}]
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/files/cool-mod-2.0.0.jar"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(body_v2.to_vec()))
        .mount(&server)
        .await;
    let content_id = stored[0].id.clone();
    let switched = service
        .switch_content_version(&content_id, "ver2", &CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(switched.installed[0].version_id, "ver2");
    assert_eq!(
        std::fs::read(game.join("mods/cool-mod-2.0.0.jar")).unwrap(),
        body_v2
    );
    assert!(!game.join("mods/cool-mod-1.0.0.jar").exists());
    let after = service.store.list_content(&rec.id).await.unwrap();
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].version_id, "ver2");
    assert!(service.cas.has(&sha512_hex(body_v2)));

    service.remove_content(&after[0].id).await.unwrap();
    assert!(!game.join("mods/cool-mod-2.0.0.jar").exists());
    assert!(service
        .store
        .list_content(&rec.id)
        .await
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn install_curseforge_file_resolves_required_dependencies_and_reports_manual() {
    let (_dir, service, server) = test_service().await;
    let rec = service
        .create_instance("CF Mods", "1.21.1", Loader::NeoForge, Some("21.1.72"), None)
        .await
        .unwrap();
    let dep_body = b"dependency bytes";
    Mock::given(method("GET"))
        .and(path("/mods/100/files/200"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "data": {"id": 200, "modId": 100, "displayName": "Root Mod", "fileName": "root.jar",
                "hashes": {"1": sha1_hex(b"root")}, "downloadUrl": format!("{}/cf/root.jar", server.uri()),
                "fileLength": 4, "dependencies": [{"modId": 102, "relationType": 3}, {"modId": 103, "relationType": 2}]}
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/cf/root.jar"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(b"root".to_vec()))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/mods/102/files"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "data": [{"id": 300, "modId": 102, "displayName": "Dep Mod", "fileName": "dep.jar",
                "hashes": {"1": sha1_hex(dep_body)}, "downloadUrl": format!("{}/cf/dep.jar", server.uri()),
                "fileLength": dep_body.len(), "dependencies": [{"modId": 100, "relationType": 3}]}]
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/cf/dep.jar"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(dep_body.to_vec()))
        .mount(&server)
        .await;

    let outcome = service
        .install_curseforge_file(
            &rec.id,
            100,
            200,
            ContentKind::Mod,
            &CancellationToken::new(),
        )
        .await
        .unwrap();
    // Root + required dep; the cycle back to the root is not installed twice;
    // optional dependency (relationType 2) is not fetched. No hashes existed
    // for dep.jar so we do not error on the optional sha1.
    let game = service.paths.game_dir(&rec.id);
    assert!(
        game.join("mods/root.jar").is_file(),
        "warnings: {:?}",
        outcome.warnings
    );
    assert!(
        game.join("mods/dep.jar").is_file(),
        "warnings: {:?}",
        outcome.warnings
    );
    let stored = service.store.list_content(&rec.id).await.unwrap();
    assert_eq!(stored.len(), 2);
    assert!(stored.iter().all(|c| c.provider == Provider::CurseForge));

    // Author-disallowed root becomes a manual download entry.
    Mock::given(method("GET"))
        .and(path("/mods/101/files/201"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "data": {"id": 201, "modId": 101, "displayName": "Held", "fileName": "held.jar",
                "hashes": {}, "downloadUrl": null, "dependencies": []}
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/mods/101/files/201/download-url"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"data": null})))
        .mount(&server)
        .await;
    let held = service
        .install_curseforge_file(
            &rec.id,
            101,
            201,
            ContentKind::Mod,
            &CancellationToken::new(),
        )
        .await
        .unwrap();
    assert!(held.installed.is_empty());
    assert_eq!(held.manual.len(), 1);
    assert!(held.manual[0].url().contains("curseforge.com"));
}

#[tokio::test]
async fn conflict_detection_reports_case_insensitive_and_duplicate_versions() {
    let (_dir, service, _server) = test_service().await;
    let rec = service
        .create_instance("Conflicts", "1.21.1", Loader::Fabric, Some("0.16.10"), None)
        .await
        .unwrap();
    let mut a = base_content(&rec.id, "a", "Foo.jar", ContentKind::Mod);
    a.project_id = "projA".into();
    a.version_id = "v1".into();
    let mut b = base_content(&rec.id, "b", "foo.jar", ContentKind::Mod);
    b.project_id = "projB".into();
    b.version_id = "v1".into();
    // Same project, two different versions and filenames.
    let mut c = base_content(&rec.id, "c", "cool-1.jar", ContentKind::Mod);
    c.project_id = "projC".into();
    c.version_id = "v1".into();
    let mut d = base_content(&rec.id, "d", "cool-2.jar", ContentKind::Mod);
    d.project_id = "projC".into();
    d.version_id = "v2".into();
    for item in [&a, &b, &c, &d] {
        service.store.upsert_content(item).await.unwrap();
    }
    let reports = service.detect_content_conflicts(&rec.id).await.unwrap();
    assert!(reports
        .iter()
        .any(|r| r.items.iter().any(|i| i.filename == "Foo.jar")
            && r.items.iter().any(|i| i.filename == "foo.jar")));
    assert!(reports.iter().any(|r| r
        .reason
        .as_deref()
        .unwrap_or("")
        .contains("Several versions")
        && r.items.len() == 2));
}

#[tokio::test]
async fn update_content_reports_up_to_date() {
    let (_dir, service, server) = test_service().await;
    let rec = service
        .create_instance("Modded", "1.21.1", Loader::Fabric, Some("0.16.10"), None)
        .await
        .unwrap();
    let content = ContentRecord {
        id: "c1".into(),
        instance_id: rec.id.clone(),
        provider: Provider::Modrinth,
        project_id: "proj1".into(),
        version_id: "ver1".into(),
        name: "Cool Mod".into(),
        filename: "cool-mod-1.0.0.jar".into(),
        kind: ContentKind::Mod,
        enabled: true,
        installed_at: 0,
        meta: serde_json::json!({}),
    };
    service.store.upsert_content(&content).await.unwrap();
    Mock::given(method("GET"))
        .and(path("/project/proj1/version"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!([{
                "id": "ver1", "project_id": "proj1", "name": "Cool Mod", "version_number": "1.0.0",
                "version_type": "release", "game_versions": ["1.21.1"], "loaders": ["fabric"],
                "dependencies": [], "files": []
            }])),
        )
        .mount(&server)
        .await;
    let outcome = service
        .update_content("c1", &CancellationToken::new())
        .await
        .unwrap();
    assert!(outcome.installed.is_empty());
    assert!(outcome.warnings.iter().any(|w| w.contains("up to date")));
}

/// Builds an `.mrpack` zip with optional override files.
pub(crate) fn write_mrpack(path: &Path, manifest: &serde_json::Value, overrides: &[(&str, &[u8])]) {
    use std::io::Write;
    let file = std::fs::File::create(path).unwrap();
    let mut writer = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default();
    writer.start_file("modrinth.index.json", options).unwrap();
    writer
        .write_all(serde_json::to_string(manifest).unwrap().as_bytes())
        .unwrap();
    for (name, body) in overrides {
        writer.start_file(*name, options).unwrap();
        writer.write_all(body).unwrap();
    }
    writer.finish().unwrap();
}

#[tokio::test]
async fn install_mrpack_resolves_cdn_files_applies_overrides_and_is_idempotent() {
    use verdant_providers::mrpack::{ModrinthHashHit, ModrinthHashLookup};
    let (_dir, service, server) = test_service().await;
    let rec = service
        .create_instance("Packed", "1.21.1", Loader::Fabric, Some("0.16.10"), None)
        .await
        .unwrap();
    let game = service.paths.game_dir(&rec.id);
    let mod_body = b"mrpack mod jar bytes";
    let mod_sha1 = sha1_hex(mod_body);
    let mod_sha512 = sha512_hex(mod_body);

    // The hash lookup endpoint is called as POST /version_files, not cached.
    Mock::given(method("POST"))
        .and(path("/version/files"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "files": [{
                "url": format!("{}/cdn/sodium.jar", server.uri()),
                "hashes": {"sha1": mod_sha1, "sha512": mod_sha512},
                "size": mod_body.len(), "filename": "sodium.jar"
            }]
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/cdn/sodium.jar"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(mod_body.to_vec()))
        .mount(&server)
        .await;

    let manifest = serde_json::json!({
        "formatVersion": 1, "game": "minecraft", "versionId": "1.0.0", "name": "Test Pack",
        "files": [{
            "path": "mods/sodium.jar",
            "hashes": {"sha1": mod_sha1, "sha512": mod_sha512},
            "downloads": [format!("{}/cdn/sodium.jar", server.uri())],
            "fileSize": mod_body.len()
        }],
        "dependencies": {"minecraft": "1.21.1", "fabric-loader": "0.16.10"}
    });
    let zip_dir = tempfile::tempdir().unwrap();
    let pack = zip_dir.path().join("pack.mrpack");
    write_mrpack(
        &pack,
        &manifest,
        &[
            ("overrides/config/pack.toml", b"base=true"),
            ("client-overrides/config/pack.toml", b"client=true"),
            ("overrides/options.txt", b"lang:ru_ru"),
        ],
    );

    let outcome = service
        .install_mrpack(&rec.id, &pack, &CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(
        outcome.installed.len(),
        1,
        "warnings: {:?}",
        outcome.warnings
    );
    assert!(outcome.manual.is_empty());
    assert_eq!(
        std::fs::read(game.join("mods/sodium.jar")).unwrap(),
        mod_body
    );
    assert_eq!(
        std::fs::read(game.join("config/pack.toml")).unwrap(),
        b"client=true"
    );
    assert_eq!(
        std::fs::read(game.join("options.txt")).unwrap(),
        b"lang:ru_ru"
    );
    let stored = service.store.list_content(&rec.id).await.unwrap();
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].provider, Provider::Modrinth);
    assert_eq!(stored[0].filename, "sodium.jar");

    // Second install: file already verified in place, no duplicate rows, and
    // a modified override file is overwritten again by the pack.
    std::fs::write(game.join("config/pack.toml"), b"tampered").unwrap();
    let again = service
        .install_mrpack(&rec.id, &pack, &CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(again.installed.len(), 1);
    assert_eq!(service.store.list_content(&rec.id).await.unwrap().len(), 1);
    assert_eq!(
        std::fs::read(game.join("config/pack.toml")).unwrap(),
        b"client=true"
    );
    let _ = ModrinthHashLookup {
        files: Vec::<ModrinthHashHit>::new(),
    };
}

#[tokio::test]
async fn install_mrpack_with_held_content_hashes_and_unknown_downloads() {
    let (_dir, service, server) = test_service().await;
    let rec = service
        .create_instance("Held", "1.21.1", Loader::Fabric, Some("0.16.10"), None)
        .await
        .unwrap();
    // Held file: not on Modrinth (downloads use the hash); unknown URL entry.
    let manifest = serde_json::json!({
        "formatVersion": 1, "game": "minecraft", "versionId": "1", "name": "Held Pack",
        "files": [
            {"path": "mods/selfhosted.jar", "hashes": {"sha1": "a".repeat(40)},
             "downloads": ["1111111111111111111111111111111111111111111111111111111111111111"],
             "fileSize": 10, "env": {"client": "required"}},
            {"path": "mods/serveronly.jar", "hashes": {"sha1": "b".repeat(40)},
             "downloads": ["2222222222222222222222222222222222222222222222222222222222222222"],
             "env": {"client": "unsupported", "server": "required"}}
        ],
        "dependencies": {"minecraft": "1.21.1", "fabric-loader": "0.16.10"}
    });
    Mock::given(method("POST"))
        .and(path("/version_files"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"files": []})))
        .mount(&server)
        .await;
    let zip_dir = tempfile::tempdir().unwrap();
    let pack = zip_dir.path().join("held.mrpack");
    write_mrpack(&pack, &manifest, &[]);
    let outcome = service
        .install_mrpack(&rec.id, &pack, &CancellationToken::new())
        .await
        .unwrap();
    assert!(outcome.installed.is_empty());
    assert_eq!(outcome.manual.len(), 1);
    assert_eq!(outcome.manual[0].filename(), "selfhosted.jar");
    assert_ne!(outcome.manual[0].project_id(), 0);
    // Server-only files are skipped without becoming manual downloads.
    assert!(outcome
        .manual
        .iter()
        .all(|m| m.filename() != "serveronly.jar"));
}

#[tokio::test]
async fn install_mrpack_rejects_wrong_instance_and_tampered_files() {
    let (_dir, service, server) = test_service().await;
    let rec = service
        .create_instance("Other", "1.20.1", Loader::Fabric, Some("0.15.0"), None)
        .await
        .unwrap();
    let manifest = serde_json::json!({
        "formatVersion": 1, "game": "minecraft", "versionId": "1", "name": "Pack",
        "files": [{"path": "mods/bad.jar", "hashes": {"sha1": sha1_hex(b"expected")},
            "downloads": [format!("{}/files/bad.jar", server.uri())], "fileSize": 8}],
        "dependencies": {"minecraft": "1.21.1", "fabric-loader": "0.16.10"}
    });
    let zip_dir = tempfile::tempdir().unwrap();
    let pack = zip_dir.path().join("pack.mrpack");
    write_mrpack(&pack, &manifest, &[]);

    let wrong = service
        .install_mrpack(&rec.id, &pack, &CancellationToken::new())
        .await
        .unwrap_err();
    assert!(wrong.to_string().contains("requires Minecraft 1.21.1"));

    let rec = service
        .create_instance("Right", "1.21.1", Loader::Fabric, Some("0.16.10"), None)
        .await
        .unwrap();
    Mock::given(method("GET"))
        .and(path("/files/bad.jar"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(b"tampered".to_vec()))
        .mount(&server)
        .await;
    let outcome = service
        .install_mrpack(&rec.id, &pack, &CancellationToken::new())
        .await
        .unwrap();
    // Hash mismatch: never placed in the instance; reported for manual download.
    assert!(!service
        .paths
        .game_dir(&rec.id)
        .join("mods/bad.jar")
        .exists());
    assert!(outcome.installed.is_empty());
    assert!(outcome
        .warnings
        .iter()
        .any(|w| w.contains("integrity") || w.contains("sha1")));
    assert!(outcome.manual.iter().any(|m| m.filename() == "bad.jar"));
    assert!(service
        .store
        .list_content(&rec.id)
        .await
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn install_curseforge_pack_installs_auto_files_and_reports_manual_ones() {
    let (_dir, service, server) = test_service().await;
    let rec = service
        .create_instance("CF Pack", "1.21.1", Loader::NeoForge, Some("21.1.72"), None)
        .await
        .unwrap();
    let auto_body = b"cf auto file";
    Mock::given(method("GET"))
        .and(path("/mods/100/files/200"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "data": {
                "id": 200, "modId": 100, "displayName": "Auto Mod", "fileName": "automod.jar",
                "hashes": {"1": sha1_hex(auto_body)},
                "downloadUrl": format!("{}/cf/automod.jar", server.uri()),
                "fileLength": auto_body.len(), "gameVersions": ["1.21.1"], "dependencies": []
            }
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/cf/automod.jar"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(auto_body.to_vec()))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/mods/101/files/201"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "data": {
                "id": 201, "modId": 101, "displayName": "Held Mod", "fileName": "heldmod.jar",
                "hashes": {"1": sha1_hex(b"held")}, "downloadUrl": null, "fileLength": 4
            }
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/mods/101/files/201/download-url"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"data": null})))
        .mount(&server)
        .await;

    let zip_dir = tempfile::tempdir().unwrap();
    let pack = zip_dir.path().join("cf.zip");
    {
        use std::io::Write;
        let mut writer = zip::ZipWriter::new(std::fs::File::create(&pack).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        writer.start_file("manifest.json", options).unwrap();
        writer
            .write_all(
                serde_json::to_string(&serde_json::json!({
                    "manifestType": "minecraftModpack", "manifestVersion": 1, "name": "CF Pack",
                    "files": [
                        {"projectID": 100, "fileID": 200, "required": true},
                        {"projectID": 101, "fileID": 201, "required": true}
                    ],
                    "overrides": "overrides",
                    "minecraft": {"version": "1.21.1", "modLoaders": [{"id": "neoforge-21.1.72", "primary": true}]}
                }))
                .unwrap()
                .as_bytes(),
            )
            .unwrap();
        writer
            .start_file("overrides/config/cf.toml", options)
            .unwrap();
        writer.write_all(b"cf=1").unwrap();
        writer.finish().unwrap();
    }

    let (requests, manual_before) = service.plan_curseforge_pack(&pack).await.unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(manual_before.len(), 1);
    assert_eq!(manual_before[0].filename(), "heldmod.jar");

    let outcome = service
        .install_curseforge_pack(&rec.id, &pack, &requests, &CancellationToken::new())
        .await
        .unwrap();
    let game = service.paths.game_dir(&rec.id);
    assert!(
        game.join("mods/automod.jar").is_file(),
        "warnings: {:?}",
        outcome.warnings
    );
    assert_eq!(
        std::fs::read(game.join("mods/automod.jar")).unwrap(),
        auto_body
    );
    assert_eq!(std::fs::read(game.join("config/cf.toml")).unwrap(), b"cf=1");
    assert!(outcome.manual.iter().any(|m| m.filename() == "heldmod.jar"));
    let stored = service.store.list_content(&rec.id).await.unwrap();
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].provider, Provider::CurseForge);
    assert_eq!(stored[0].project_id, "100");
    assert_eq!(stored[0].filename, "automod.jar");

    let archive = std::fs::read(&pack).unwrap();
    Mock::given(method("GET"))
        .and(path("/mods/42/files"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": [{
            "id": 100, "modId": 42, "displayName": "CF Pack", "fileName": "pack.zip",
            "downloadUrl": format!("{}/cf/pack.zip", server.uri()), "releaseType": 1,
            "hashes": {"1": sha1_hex(&archive)}, "fileLength": archive.len()
        }]})))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/cf/pack.zip"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(archive))
        .mount(&server)
        .await;
    let catalog = service
        .install_curseforge_modpack(42, None, &CancellationToken::new())
        .await
        .unwrap();
    let installed = catalog.instance.unwrap();
    assert_eq!(installed.name, "CF Pack (2)");
    assert_eq!(installed.loader, Loader::NeoForge);
    assert_eq!(catalog.installed.len(), 1);
    assert_eq!(catalog.manual.len(), 1);
    assert!(service
        .paths
        .game_dir(&installed.id)
        .join("config/cf.toml")
        .is_file());
}

fn base_content(instance_id: &str, id: &str, filename: &str, kind: ContentKind) -> ContentRecord {
    ContentRecord {
        id: id.into(),
        instance_id: instance_id.into(),
        provider: Provider::Modrinth,
        project_id: "p".into(),
        version_id: "v".into(),
        name: "n".into(),
        filename: filename.into(),
        kind,
        enabled: true,
        installed_at: 0,
        meta: serde_json::json!({}),
    }
}

#[tokio::test]
async fn discovers_local_mods_and_folders_and_can_toggle_and_remove_them() {
    let (_dir, service, _server) = test_service().await;
    let instance = service
        .create_instance(
            "Local Pack",
            "1.21.1",
            Loader::Fabric,
            Some("0.16.10"),
            None,
        )
        .await
        .unwrap();
    let game_dir = service.paths.game_dir(&instance.id);
    let mods = game_dir.join("mods");
    std::fs::create_dir_all(&mods).unwrap();
    std::fs::write(mods.join("community-mod.jar"), b"jar").unwrap();
    std::fs::write(mods.join("old-mod.jar.disabled"), b"jar").unwrap();

    let content = service.list_content(&instance.id).await.unwrap();
    assert_eq!(content.len(), 2);
    assert!(content.iter().all(|item| item.provider == Provider::Local));
    let community = content
        .iter()
        .find(|item| item.name == "community-mod")
        .unwrap();
    assert!(community.enabled);
    let disabled = content.iter().find(|item| item.name == "old-mod").unwrap();
    assert!(!disabled.enabled);

    service
        .set_content_enabled(&disabled.id, true)
        .await
        .unwrap();
    assert!(mods.join("old-mod.jar").is_file());
    assert!(!mods.join("old-mod.jar.disabled").exists());
    service.remove_content(&community.id).await.unwrap();
    assert!(!mods.join("community-mod.jar").exists());

    let packs = game_dir.join("resourcepacks").join("local-pack");
    std::fs::create_dir_all(&packs).unwrap();
    std::fs::write(packs.join("pack.mcmeta"), b"{}").unwrap();
    let content = service.list_content(&instance.id).await.unwrap();
    let local_pack = content
        .iter()
        .find(|item| item.kind == ContentKind::ResourcePack)
        .unwrap();
    assert_eq!(local_pack.name, "local-pack");
    service.remove_content(&local_pack.id).await.unwrap();
    assert!(!packs.exists());
}

#[tokio::test]
async fn install_local_content_accepts_dropped_mods_and_resource_packs() {
    use std::io::{Cursor, Write};

    let (dir, service, _server) = test_service().await;
    let instance = service
        .create_instance("Dropped Content", "1.21.1", Loader::Fabric, Some("0.16.10"), None)
        .await
        .unwrap();
    let drop_dir = dir.path().join("drop");
    std::fs::create_dir_all(&drop_dir).unwrap();
    let mod_path = drop_dir.join("leaf-mod.jar");
    std::fs::write(&mod_path, b"jar-bytes").unwrap();
    let outcome = service
        .install_local_content(&instance.id, &mod_path, None, &CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(outcome.installed.len(), 1);
    assert_eq!(outcome.installed[0].kind, ContentKind::Mod);
    let mods_dir = service.paths.game_dir(&instance.id).join("mods");
    assert_eq!(std::fs::read(mods_dir.join("leaf-mod.jar")).unwrap(), b"jar-bytes");

    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    writer.start_file("pack.mcmeta", options).unwrap();
    writer.write_all(b"{}").unwrap();
    writer.start_file("assets/test.txt", options).unwrap();
    writer.write_all(b"texture").unwrap();
    let pack_path = drop_dir.join("leaf-pack.zip");
    std::fs::write(&pack_path, writer.finish().unwrap().into_inner()).unwrap();
    let outcome = service
        .install_local_content(&instance.id, &pack_path, None, &CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(outcome.installed[0].kind, ContentKind::ResourcePack);
    assert!(service
        .paths
        .game_dir(&instance.id)
        .join("resourcepacks")
        .join("leaf-pack.zip")
        .is_file());

    let vanilla = service
        .create_instance("Vanilla Only", "1.21.1", Loader::Vanilla, None, None)
        .await
        .unwrap();
    let err = service
        .install_local_content(&vanilla.id, &mod_path, None, &CancellationToken::new())
        .await
        .unwrap_err();
    assert!(err.to_string().to_lowercase().contains("mod loader"));
}
