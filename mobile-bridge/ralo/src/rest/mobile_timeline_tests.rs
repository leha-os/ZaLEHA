use std::collections::BTreeMap;

use serde_json::json;

use super::{
    router,
    tests::{login_ok, send},
};
use crate::{
    mobile::{
        constants::*,
        session::{
            DeviceProfile, MobileDeviceIdentity, MobileSession, MobileSessionStore, MobileStateFile,
        },
        timeline::PostPrivacy,
    },
    storage::write_private_atomic,
    test_support::Fixture,
};

pub(super) fn sample_mobile_session(uid: i64) -> MobileSession {
    MobileSession {
        uid,
        session_key: "sk_isolated_secret".into(),
        crypt_key: vec![0x22; 16],
        zcid: "1_ABCDEF0123456789ABCDEF0123456789".into(),
        zcid_is_native: true,
        api_key: DEFAULT_API_KEY.into(),
        api_secret: DEFAULT_API_SECRET.into(),
        display_name: "Account Two".into(),
        avatar_url: String::new(),
        femc_host: DEFAULT_FEMC_HOST.into(),
        mfetch_host: DEFAULT_MFETCH_HOST.into(),
        group_api_host: DEFAULT_GROUP_API_HOST.into(),
        tapi_host: DEFAULT_TAPI_HOST.into(),
        friend_host: DEFAULT_FRIEND_HOST.into(),
        failover_url: DEFAULT_FAILOVER_HOST.into(),
        failover_url_e2ee: DEFAULT_FAILOVER_URL_E2EE.into(),
        send_to_me_id: DEFAULT_SEND_TO_ME_ID,
        group_ids: vec![],
        session_box_tokens: BTreeMap::new(),
        service_hosts: BTreeMap::new(),
        service_host_lists: BTreeMap::new(),
        service_map_synced_at_ms: 0,
        socket_servers: vec![],
        key_set_id: None,
        key_set_value: None,
        aes_public_id: None,
        aes_private_id: None,
        access_token: None,
        login_phone: None,
        expired_code: None,
        expired_reason: None,
        feed_reactions_json: None,
    }
}

#[tokio::test]
async fn unauthenticated_and_no_mobile_session_gates_and_status_19_keys() {
    let root = Fixture::new();
    let app = router(root.config(&[("ZALO_PC_WS", "0")]).unwrap());

    for path in ["/api/mobile/status", "/api/timeline/feed", "/api/timeline/post_options"] {
        let (code, _, body) = send(&app, "GET", path, "", "").await;
        assert_eq!((code, body), (401, json!({"error": "chua_dang_nhap_app"})));
    }

    let cookie = login_ok(&app).await;

    let (code, _, mob_status) = send(&app, "GET", "/api/mobile/status", &cookie, "").await;
    assert_eq!(code, 200);
    assert_eq!(mob_status["logged_in"], false);

    let (code, _, feed_err) = send(&app, "GET", "/api/timeline/feed", &cookie, "").await;
    assert_eq!(code, 501);
    assert_eq!(feed_err["error"], "chi_che_do_dien_thoai");

    let (code, _, options) = send(&app, "GET", "/api/timeline/post_options", &cookie, "").await;
    assert_eq!(code, 501);
    assert_eq!(options["error"], "chi_che_do_dien_thoai");

    let (code, _, status) = send(&app, "GET", "/api/status", &cookie, "").await;
    assert_eq!(code, 200);
    assert_eq!(status.as_object().unwrap().len(), 21);
}

#[tokio::test]
async fn account_query_isolates_root_and_additional_mobile_runtimes() {
    let root = Fixture::new();
    write_private_atomic(
        &root.0.join("session.json"),
        br#"{"uid":"one","zpw_sek":"fake-cookie-one","client":"pc"}"#,
    )
    .unwrap();
    let accounts = crate::accounts::Accounts::open(&root.0, None);
    let dir_two = accounts.prepare_additional("two").unwrap();
    write_private_atomic(
        &dir_two.join("session.json"),
        br#"{"uid":"two","zpw_sek":"fake-cookie-two","client":"web"}"#,
    )
    .unwrap();

    let store_two = MobileSessionStore::new(&dir_two);
    store_two
        .save(&MobileStateFile {
            device: None,
            session: Some(sample_mobile_session(200_000_202)),
            updated_at_ms: 1_700_000_000_000,
        })
        .unwrap();

    let app = router(root.config(&[("ZALO_PC_WS", "0")]).unwrap());
    let cookie = login_ok(&app).await;

    let (c1, _, st_root) = send(&app, "GET", "/api/mobile/status?account=one", &cookie, "").await;
    assert_eq!(c1, 200);
    assert_eq!(st_root["logged_in"], false);

    let (c2, _, st_two) = send(&app, "GET", "/api/mobile/status?account=two", &cookie, "").await;
    assert_eq!(c2, 200);
    assert_eq!(st_two["logged_in"], true);
    assert_eq!(st_two["uid"], 200_000_202_i64);
    assert!(st_two.get("session_key").is_none());
    assert!(st_two.get("crypt_key").is_none());

    let (c_unk, _, unk_body) =
        send(&app, "GET", "/api/mobile/status?account=unknown", &cookie, "").await;
    assert_eq!((c_unk, unk_body), (404, json!({"error": "khong_ro_tai_khoan"})));

    let (c_mis, _, mis_body) = send(
        &app,
        "POST",
        "/api/mobile/login?account=one",
        &cookie,
        r#"{"account":"two","phone":"0912345678","password":"pw"}"#,
    )
    .await;
    assert_eq!((c_mis, mis_body), (400, json!({"error": "account_khong_khop"})));
}

#[tokio::test]
async fn timeline_image_proxy_blocks_ssrf_urls_with_403() {
    let root = Fixture::new();
    write_private_atomic(&root.0.join("accounts.json"), br#"{"root_uid":"1001","modes":{"1001":"mobile"},"mobile_uids":{"1001":1001}}"#).unwrap();
    let app = router(root.config(&[("ZALO_PC_WS", "0")]).unwrap());
    let cookie = login_ok(&app).await;

    for bad_url in [
        "http://127.0.0.1/x.jpg",
        "https://evil.example/x.jpg",
        "file:///etc/passwd",
        "https://zadn.vn.evil.example/x.jpg",
        "https://user:pass@zpsocial.zadn.vn/x.jpg",
    ] {
        let encoded = bad_url.replace(':', "%3A").replace('/', "%2F");
        let path = format!("/api/timeline/image?url={encoded}");
        let (code, _, _) = send(&app, "GET", &path, &cookie, "").await;
        assert_eq!(code, 403, "expected 403 for {bad_url}");
    }
}

#[test]
fn post_privacy_default_is_only_me() {
    assert_eq!(PostPrivacy::from_str_or_default(None), PostPrivacy::OnlyMe);
    assert_eq!(PostPrivacy::from_str_or_default(Some("friends")), PostPrivacy::Friends);
}

#[tokio::test]
async fn fresh_install_qr_attach_updates_mobile_sse_routing_uid() {
    let root = Fixture::new();
    let config = root.config(&[("ZALO_PC_WS", "0")]).unwrap();
    let events = std::sync::Arc::new(crate::events::EventHub::default());
    let runtime = super::zalo_login::AccountRuntime::load(
        &config,
        &root.0,
        None,
        crate::zalo::http::ZaloEndpoints::default(),
        None,
        std::sync::Arc::new(tokio::sync::Semaphore::new(1)),
        events.clone(),
    );

    let sub = events.subscribe(Some("111111".into())).unwrap();

    let session: crate::zalo::session::Session = serde_json::from_value(json!({
        "uid": "111111",
        "zpw_sek": "fake-cookie-111111",
        "zpw_enk": "MDEyMzQ1Njc4OWFiY2RlZg==",
        "device_id": "device-111111",
        "client": "pc"
    }))
    .unwrap();
    runtime
        .install(session, crate::zalo::qr_login::ClientKind::Pc.identity())
        .unwrap();

    runtime
        .mobile
        .push_notification(json!({"id": 77, "body": "hello qr"}), None);

    let ev = tokio::time::timeout(std::time::Duration::from_secs(2), sub.next())
        .await
        .unwrap();
    assert_eq!(ev["type"], "mobile_notification");
    assert_eq!(ev["account"], "111111");
    assert_eq!(ev["data"]["id"], 77);
}

#[tokio::test]
async fn mobile_only_status_exposes_account_uid_and_sse_events_accepts_routing_uid() {
    let root = Fixture::new();
    write_private_atomic(&root.0.join("accounts.json"), br#"{"root_uid":"1001","modes":{"1001":"mobile"},"mobile_uids":{"1001":1001}}"#).unwrap();
    let store = MobileSessionStore::new(&root.0);
    store
        .save(&MobileStateFile {
            device: None,
            session: Some(sample_mobile_session(1001)),
            updated_at_ms: 1_700_000_000_000,
        })
        .unwrap();

    let app = router(root.config(&[("ZALO_PC_WS", "0")]).unwrap());
    let cookie = login_ok(&app).await;

    let (code, _, st) = send(&app, "GET", "/api/mobile/status", &cookie, "").await;
    assert_eq!(code, 200);
    assert_eq!(st["logged_in"], true);
    assert_eq!(st["uid"], 1001_i64);
    assert_eq!(st["account_uid"], "1001");

    use tower::ServiceExt as _;
    let sse_ok = app
        .clone()
        .oneshot(
            axum::http::Request::builder()
                .uri("/api/events?account=1001")
                .header(axum::http::header::COOKIE, &cookie)
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(sse_ok.status().as_u16(), 200);

    let (code_404, _, body_404) = send(&app, "GET", "/api/events?account=2002", &cookie, "").await;
    assert_eq!((code_404, body_404), (404, json!({"error": "khong_ro_tai_khoan"})));
}

#[tokio::test]
async fn root_mobile_session_survives_web_revocation_and_records_mobile_uid_in_accounts_json() {
    use base64::Engine as _;

    let root = Fixture::new();
    write_private_atomic(
        &root.0.join("accounts.json"),
        br#"{"root_uid":"710000000000001393","modes":{"710000000000001393":"mobile"},"mobile_uids":{"710000000000001393":900005311}}"#,
    )
    .unwrap();

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let srv_task = tokio::spawn(async move {
        let mut sockets = Vec::new();
        while let Ok((socket, _)) = listener.accept().await {
            sockets.push(socket);
        }
    });

    let mut session = sample_mobile_session(900_005_311);
    session.key_set_id = Some("ks_ha200_live_16".into());
    session.key_set_value = Some(base64::engine::general_purpose::STANDARD.encode([0x55_u8; 32]));
    session.access_token = Some("tok_ha200".into());
    session.socket_servers = vec![crate::mobile::session::SocketServerEntry {
        host_name: "127.0.0.1".into(),
        host_port: addr.port(),
        key: 5,
        pub_key: base64::engine::general_purpose::STANDARD.encode([0x11_u8; 32]),
        tag_name: String::new(),
        aes_key: String::new(),
    }];

    let store = MobileSessionStore::new(&root.0);
    store
        .save(&MobileStateFile {
            device: None,
            session: Some(session),
            updated_at_ms: 1_700_000_000_000,
        })
        .unwrap();

    let app = router(root.config(&[("ZALO_PC_WS", "0")]).unwrap());
    let cookie = login_ok(&app).await;

    let (code, _, st) = send(&app, "GET", "/api/mobile/status", &cookie, "").await;
    assert_eq!(code, 200);
    assert_eq!(st["logged_in"], true);
    assert_eq!(st["has_key_set"], true);
    assert_eq!(st["uid"], 900_005_311_i64);
    assert_eq!(st["account_uid"], "710000000000001393");
    // Máy chủ socket giả chỉ nhận kết nối, không bắt tay ⇒ lần nối lại có thể ghi lỗi mạng.
    // Điều cần chứng minh: chốt UID KHÔNG bỏ phiên (không có lý do «không khớp»).
    assert!(!st["last_error"].as_str().unwrap_or("").contains("không khớp"), "{st}");

    assert_eq!(
        crate::accounts::Accounts::open(&root.0, None).mobile_uid("710000000000001393"),
        Some(900_005_311)
    );

    drop(app);

    store
        .save(&MobileStateFile {
            device: None,
            session: Some(sample_mobile_session(999_888_777)),
            updated_at_ms: 1_700_000_000_001,
        })
        .unwrap();
    let wrong_bytes = std::fs::read(root.0.join("mobile_session.json")).unwrap();

    let app2 = router(root.config(&[("ZALO_PC_WS", "0")]).unwrap());
    let cookie2 = login_ok(&app2).await;

    let (code2, _, st2) = send(&app2, "GET", "/api/mobile/status", &cookie2, "").await;
    assert_eq!(code2, 200);
    assert_eq!(st2["logged_in"], false);
    assert!(st2["last_error"].as_str().is_some_and(|s| s.contains("không khớp")));
    assert_eq!(
        std::fs::read(root.0.join("mobile_session.json")).unwrap(),
        wrong_bytes
    );

    srv_task.abort();
}

#[tokio::test]
async fn new_timeline_endpoints_gate_unauthenticated_and_pc_mode() {
    let root = Fixture::new();
    let app = router(root.config(&[("ZALO_PC_WS", "0")]).unwrap());

    for (method, path, body) in [
        ("POST", "/api/timeline/link_preview", r#"{"url":"https://example.com"}"#),
        ("GET", "/api/timeline/stickers", ""),
        ("GET", "/api/timeline/music", ""),
        ("GET", "/api/timeline/friends", ""),
        ("GET", "/api/timeline/places", ""),
    ] {
        let (code, _, resp) = send(&app, method, path, "", body).await;
        assert_eq!(
            (code, resp),
            (401, json!({"error": "chua_dang_nhap_app"})),
            "{method} {path}"
        );
    }

    let cookie = login_ok(&app).await;

    for (method, path, body) in [
        ("POST", "/api/timeline/link_preview", r#"{"url":"https://example.com"}"#),
        ("GET", "/api/timeline/stickers", ""),
        ("GET", "/api/timeline/music", ""),
        ("GET", "/api/timeline/friends", ""),
        ("GET", "/api/timeline/places", ""),
    ] {
        let (code, _, resp) = send(&app, method, path, &cookie, body).await;
        assert_eq!(code, 501, "{method} {path}");
        assert_eq!(resp["error"], "chi_che_do_dien_thoai", "{method} {path}");
    }
}

#[tokio::test]
async fn timeline_typo_font_route_requires_auth_and_serves_cached_font_per_account() {
    use tower::ServiceExt as _;

    let root = Fixture::new();
    write_private_atomic(
        &root.0.join("accounts.json"),
        br#"{"root_uid":"1001","modes":{"1001":"mobile","2002":"mobile"},"mobile_uids":{"1001":1001,"2002":2002}}"#,
    )
    .unwrap();
    MobileSessionStore::new(&root.0)
        .save(&MobileStateFile {
            device: None,
            session: Some(sample_mobile_session(1001)),
            updated_at_ms: 1_700_000_000_000,
        })
        .unwrap();

    let accounts = crate::accounts::Accounts::open(&root.0, None);
    let dir_two = accounts.prepare_additional("2002").unwrap();
    MobileSessionStore::new(&dir_two)
        .save(&MobileStateFile {
            device: None,
            session: Some(sample_mobile_session(2002)),
            updated_at_ms: 1_700_000_000_001,
        })
        .unwrap();

    let app = router(root.config(&[("ZALO_PC_WS", "0")]).unwrap());

    let (code_unauth, _, body_unauth) =
        send(&app, "GET", "/api/timeline/typo_font/123/1", "", "").await;
    assert_eq!(
        (code_unauth, body_unauth),
        (401, json!({"error": "chua_dang_nhap_app"}))
    );

    let cookie = login_ok(&app).await;

    for bad_path in [
        "/api/timeline/typo_font/0/1",
        "/api/timeline/typo_font/-5/1",
        "/api/timeline/typo_font/abc/1",
        "/api/timeline/typo_font/123/-1",
    ] {
        let (code, _, body) = send(&app, "GET", bad_path, &cookie, "").await;
        assert_eq!(
            (code, body),
            (400, json!({"error": "ma_mau_nen_khong_hop_le"})),
            "{bad_path}"
        );
    }

    let (code_miss, _, body_miss) =
        send(&app, "GET", "/api/timeline/typo_font/123/1", &cookie, "").await;
    assert_eq!(
        (code_miss, body_miss),
        (404, json!({"error": "khong_tim_thay_phong_chu"}))
    );

    let mut font_bytes = b"\x00\x01\x00\x00".to_vec();
    font_bytes.extend_from_slice(&[0x44_u8; 24]);
    let meta = super::typo_pack::TypoPackMeta {
        font_file: Some("SeedFont.ttf".into()),
        ..Default::default()
    };
    super::typo_pack::save_pack_to_cache(
        &root.0,
        123,
        1,
        &meta,
        Some(&("SeedFont.ttf".into(), font_bytes.clone())),
    )
    .await
    .unwrap();

    let resp = app
        .clone()
        .oneshot(
            axum::http::Request::builder()
                .uri("/api/timeline/typo_font/123/1")
                .header(axum::http::header::COOKIE, &cookie)
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 200);
    assert_eq!(
        resp.headers()
            .get(axum::http::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok()),
        Some("font/ttf")
    );
    assert_eq!(
        resp.headers()
            .get(axum::http::header::CONTENT_DISPOSITION)
            .and_then(|v| v.to_str().ok()),
        Some("inline")
    );
    assert_eq!(
        resp.headers()
            .get(axum::http::header::X_CONTENT_TYPE_OPTIONS)
            .and_then(|v| v.to_str().ok()),
        Some("nosniff")
    );
    assert_eq!(
        resp.headers()
            .get(axum::http::header::REFERRER_POLICY)
            .and_then(|v| v.to_str().ok()),
        Some("no-referrer")
    );
    assert_eq!(
        resp.headers()
            .get(axum::http::header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok()),
        Some("private, max-age=86400, immutable")
    );
    let served = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    assert_eq!(served.as_ref(), font_bytes.as_slice());

    let (code_other, _, body_other) = send(
        &app,
        "GET",
        "/api/timeline/typo_font/123/1?account=2002",
        &cookie,
        "",
    )
    .await;
    assert_eq!(
        (code_other, body_other),
        (404, json!({"error": "khong_tim_thay_phong_chu"}))
    );
}


#[tokio::test]
async fn mobile_login_rejects_invalid_device_profile_and_status_reports_profile() {
    let root = Fixture::new();
    write_private_atomic(
        &root.0.join("session.json"),
        br#"{"uid":"one","zpw_sek":"fake-cookie-one","client":"pc"}"#,
    )
    .unwrap();
    let mut accounts = crate::accounts::Accounts::open(&root.0, None);
    accounts
        .set_mode("one", crate::accounts::SessionMode::Mobile)
        .unwrap();
    let dir_two = accounts.prepare_additional("two").unwrap();
    write_private_atomic(
        &dir_two.join("session.json"),
        br#"{"uid":"two","zpw_sek":"fake-cookie-two","client":"web"}"#,
    )
    .unwrap();

    let iphone_dev = MobileDeviceIdentity::generate_new().unwrap();
    MobileSessionStore::new(&root.0)
        .save(&MobileStateFile {
            device: Some(iphone_dev),
            session: None,
            updated_at_ms: 1_700_000_000_000_i64,
        })
        .unwrap();

    let mut ipad_dev = MobileDeviceIdentity::generate_new().unwrap();
    assert!(
        ipad_dev
            .apply_profile(DeviceProfile::Ipad, 1_700_000_000_000_i64)
            .unwrap()
    );
    MobileSessionStore::new(&dir_two)
        .save(&MobileStateFile {
            device: Some(ipad_dev),
            session: Some(sample_mobile_session(200_000_202)),
            updated_at_ms: 1_700_000_000_000_i64,
        })
        .unwrap();

    let app = router(root.config(&[("ZALO_PC_WS", "0")]).unwrap());
    let cookie = login_ok(&app).await;

    let (c1, _, st_one) = send(&app, "GET", "/api/mobile/status?account=one", &cookie, "").await;
    assert_eq!(c1, 200);
    assert_eq!(st_one["device_profile"], "iphone");

    let (c2, _, st_two) = send(&app, "GET", "/api/mobile/status?account=two", &cookie, "").await;
    assert_eq!(c2, 200);
    assert_eq!(st_two["device_profile"], "ipad");

    for payload in [
        r#"{"risk_ack":true,"phone":"0912345678","password":"pw","device_profile":"android"}"#,
        r#"{"risk_ack":true,"phone":"0912345678","password":"pw","device_profile":123}"#,
    ] {
        let (code, _, body) = send(
            &app,
            "POST",
            "/api/mobile/login?account=one",
            &cookie,
            payload,
        )
        .await;
        assert_eq!(
            (code, body),
            (400, json!({"error": "device_profile_khong_hop_le"}))
        );
    }
}

#[tokio::test]
async fn timeline_places_sends_cmd_813_and_filters_or_requests_location() {
    use super::mobile_test_harness::{
        FakeSocketReply, seed_mobile_account, session_with_fake_socket_and_http,
        spawn_fake_mobile_socket,
    };

    let replies = vec![
        FakeSocketReply::Json(json!({
            "error_code": 0,
            "data": {
                "srcType": 3,
                "current_location": {
                    "title": "Quán Cà Phê",
                    "address": "10 Đường Nguyễn Huệ",
                    "srcId": "cur_1",
                    "distance": 0,
                    "location": {"lat": 10.7769, "lon": 106.7009}
                },
                "entries": [
                    {
                        "title": "Công Viên",
                        "address": "2 Đường Lê Lợi",
                        "srcId": "ent_1",
                        "distance": 250,
                        "location": {"lat": 10.777, "lon": 106.701}
                    }
                ]
            }
        })),
        FakeSocketReply::Json(json!({
            "error_code": 0,
            "data": {
                "srcType": 3,
                "current_location": {
                    "title": "Quán Cà Phê",
                    "address": "10 Đường Nguyễn Huệ",
                    "srcId": "cur_1",
                    "distance": 0,
                    "location": {"lat": 10.7769, "lon": 106.7009}
                },
                "entries": [
                    {
                        "title": "Công Viên",
                        "address": "2 Đường Lê Lợi",
                        "srcId": "ent_1",
                        "distance": 250,
                        "location": {"lat": 10.777, "lon": 106.701}
                    }
                ]
            }
        })),
    ];
    let (port, fake_sock) = spawn_fake_mobile_socket(1001, replies).await;
    let session = session_with_fake_socket_and_http(1001, port, None, &[]);
    let root = Fixture::new();
    seed_mobile_account(&root, session);

    let app = router(root.config(&[("ZALO_PC_WS", "0")]).unwrap());
    let cookie = login_ok(&app).await;

    // Missing both lat and lng -> needs_location: true, no socket command
    let (c_empty, _, body_empty) = send(&app, "GET", "/api/timeline/places", &cookie, "").await;
    assert_eq!(c_empty, 200);
    assert_eq!(body_empty["ok"], true);
    assert_eq!(body_empty["needs_location"], true);
    assert_eq!(body_empty["keyword_search_supported"], false);
    assert_eq!(body_empty["places"], json!([]));
    assert!(fake_sock.recorded.lock().unwrap().is_empty());

    // Only lat provided -> 400, no socket command
    let (c_half, _, body_half) =
        send(&app, "GET", "/api/timeline/places?lat=10.7769", &cookie, "").await;
    assert_eq!((c_half, body_half), (400, json!({"error": "toa_do_khong_hop_le"})));
    assert!(fake_sock.recorded.lock().unwrap().is_empty());

    // Valid coords with Vietnamese ASCII-folded filter `q`
    let (c_ok, _, body_ok) = send(
        &app,
        "GET",
        "/api/timeline/places?lat=10.7769&lng=106.7009&page=2&limit=15&src_type=3&q=nguyen%20hue",
        &cookie,
        "",
    )
    .await;
    assert_eq!(c_ok, 200);
    assert_eq!(body_ok["ok"], true);
    assert_eq!(body_ok["needs_location"], false);
    assert_eq!(body_ok["keyword_search_supported"], false);
    assert_eq!(body_ok["src_type"], 3);
    assert_eq!(body_ok["has_more"], false);
    let places = body_ok["places"].as_array().unwrap();
    assert_eq!(places.len(), 1);
    assert_eq!(places[0]["name"], "Quán Cà Phê");
    assert_eq!(places[0]["is_current"], true);

    {
        let recorded = fake_sock.recorded.lock().unwrap();
        assert_eq!(recorded.len(), 1);
        let call = &recorded[0];
        assert_eq!(call.cmd, 813_i16);
        assert_eq!(call.sub_cmd, 0_i8);
        assert_eq!(call.body.len(), 25);
        assert_eq!(&call.body[0..8], &106.7009_f64.to_le_bytes());
        assert_eq!(&call.body[8..16], &10.7769_f64.to_le_bytes());
        assert_eq!(&call.body[16..20], &2_i32.to_le_bytes());
        assert_eq!(&call.body[20..24], &15_i32.to_le_bytes());
        assert_eq!(call.body[24], 3_u8);
    }

    // limit=1 with 1 entry -> has_more: true, and NFD-decomposed q matches NFC address
    let (c_nfd, _, body_nfd) = send(
        &app,
        "GET",
        "/api/timeline/places?lat=10.7769&lng=106.7009&limit=1&q=nguye%CC%82%CC%83n%20hue%CC%A3%CC%82",
        &cookie,
        "",
    )
    .await;
    assert_eq!(c_nfd, 200);
    assert_eq!(body_nfd["has_more"], true);
    let nfd_places = body_nfd["places"].as_array().unwrap();
    assert_eq!(nfd_places.len(), 1);
    assert_eq!(nfd_places[0]["name"], "Quán Cà Phê");

    // Reject self UID in privacy_ids
    let (c_self, _, body_self) = send(
        &app,
        "POST",
        "/api/timeline/post",
        &cookie,
        r#"{"text":"hi","privacy":"some","privacy_ids":[1001]}"#,
    )
    .await;
    assert_eq!(
        (c_self, body_self),
        (400, json!({"error": "privacy_ids_khong_hop_le"}))
    );

    fake_sock.peer.abort();
}

#[tokio::test]
async fn timeline_photo_post_with_song_location_normalizes_odd_exif_photo_and_preserves_1796_packet()
{
    use std::sync::{Arc, Mutex};

    use axum::{
        Json, Router,
        body::{Body, to_bytes},
        extract::{Request, State},
        http::{Method, StatusCode, header},
        response::{IntoResponse, Response},
    };
    use serde_json::Value;
    use tokio::io::AsyncWriteExt as _;
    use tower::ServiceExt as _;

    use super::mobile_test_harness::{
        FakeSocketReply, seed_mobile_account, session_with_fake_socket_and_http,
        spawn_fake_mobile_socket,
    };
    use crate::{
        mobile::timeline::{
            PostExtras, PostLocation, PostSong, build_create_photo_post_with_extras,
        },
        test_support::FakeZalo,
        zalo::image_size::inspect_jpeg,
    };

    #[derive(Clone)]
    struct UploadMockState {
        base_url: Arc<Mutex<String>>,
        config_queries: Arc<Mutex<Vec<BTreeMap<String, String>>>>,
        uploaded_bytes: Arc<Mutex<Vec<Vec<u8>>>>,
    }

    async fn handle_upload_mock(
        State(state): State<UploadMockState>,
        request: Request,
    ) -> Response {
        let path = request.uri().path().to_owned();
        let parsed =
            reqwest::Url::parse(&format!("http://fake.invalid{}", request.uri())).unwrap();
        let query: BTreeMap<String, String> = parsed
            .query_pairs()
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();

        if request.method() == Method::GET && path == "/upload-config" {
            let base = state.base_url.lock().unwrap().clone();
            state.config_queries.lock().unwrap().push(query);
            return Json(json!({
                "error_code": 0,
                "data": { "listUrls": [format!("{base}/upload")] }
            }))
            .into_response();
        }
        if request.method() == Method::POST && path == "/upload" {
            let body = to_bytes(request.into_body(), 16 * 1024 * 1024)
                .await
                .unwrap();
            state.uploaded_bytes.lock().unwrap().push(body.to_vec());
            return Json(json!({
                "error_code": 0,
                "data": { "sFileId": "50000012345" }
            }))
            .into_response();
        }
        (
            StatusCode::NOT_FOUND,
            Json(json!({ "error_code": -1, "path": path })),
        )
            .into_response()
    }

    let base_holder = Arc::new(Mutex::new(String::new()));
    let config_queries = Arc::new(Mutex::new(Vec::new()));
    let uploaded_bytes = Arc::new(Mutex::new(Vec::new()));
    let fake_http = FakeZalo::spawn(
        Router::new()
            .fallback(handle_upload_mock)
            .with_state(UploadMockState {
                base_url: Arc::clone(&base_holder),
                config_queries: Arc::clone(&config_queries),
                uploaded_bytes: Arc::clone(&uploaded_bytes),
            }),
    )
    .await;
    let base = format!("http://{}", fake_http.addr);
    *base_holder.lock().unwrap() = base.clone();

    let (port, fake_sock) = spawn_fake_mobile_socket(
        1001_i32,
        vec![FakeSocketReply::Json(json!({
            "error_code": 0,
            "data": { "feed_id": 99001_i64 }
        }))],
    )
    .await;

    let mut session = session_with_fake_socket_and_http(1001_i64, port, None, &[]);
    session
        .service_hosts
        .insert("upload_config".into(), format!("{base}/upload-config"));
    session.service_map_synced_at_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;

    let root = Fixture::new();
    seed_mobile_account(&root, session);
    let app = router(root.config(&[("ZALO_PC_WS", "0")]).unwrap());
    let cookie = login_ok(&app).await;

    // 2556x1179 raw sensor image with 4 color quadrants laid out so rotating 90° CW
    // (EXIF Orientation=6) yields 1179x2556: TL=red, TR=green, BL=blue, BR=yellow.
    let src_w = 2556_usize;
    let src_h = 1179_usize;
    let mut rgb = vec![0_u8; src_w * src_h * 3];
    for y in 0..src_h {
        for x in 0..src_w {
            let color: [u8; 3] = match (x < src_w / 2, y < src_h / 2) {
                // (x_src, y_src) -> (x_dst = H_src - 1 - y_src, y_dst = x_src)
                (true, false) => [255_u8, 0_u8, 0_u8],   // BL src -> TL dst (red)
                (true, true) => [0_u8, 255_u8, 0_u8],    // TL src -> TR dst (green)
                (false, false) => [0_u8, 0_u8, 255_u8],  // BR src -> BL dst (blue)
                (false, true) => [255_u8, 255_u8, 0_u8], // TR src -> BR dst (yellow)
            };
            let idx = (y * src_w + x) * 3;
            rgb[idx..idx + 3].copy_from_slice(&color);
        }
    }

    let mut enc_child = tokio::process::Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-s",
            "2556x1179",
            "-i",
            "pipe:0",
            "-frames:v",
            "1",
            "-q:v",
            "2",
            "-f",
            "image2pipe",
            "-c:v",
            "mjpeg",
            "pipe:1",
        ])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .expect("cần cài ffmpeg để chạy test chuẩn hoá ảnh Tường nhà (FFMPEG_REQUIRED=1)");
    let mut enc_stdin = enc_child.stdin.take().unwrap();
    let enc_writer = tokio::spawn(async move {
        let _ = enc_stdin.write_all(&rgb).await;
    });
    let enc_out = enc_child.wait_with_output().await.unwrap();
    let _ = enc_writer.await;
    assert!(
        enc_out.status.success(),
        "ffmpeg encode failed: {}",
        String::from_utf8_lossy(&enc_out.stderr)
    );
    let base_jpeg = enc_out.stdout;
    assert!(
        base_jpeg.len() > 2 && base_jpeg[0] == 0xff_u8 && base_jpeg[1] == 0xd8_u8,
        "ffmpeg output is not a valid JPEG"
    );

    // 36-byte APP1 Exif\0\0 Little-Endian segment with IFD0 Orientation=6 (Rotate 90 CW).
    let exif_app1: [u8; 36] = [
        0xff, 0xe1, 0x00, 0x22, // APP1 marker + length 34 (2 + 32)
        b'E', b'x', b'i', b'f', 0x00, 0x00, // Exif\0\0 header
        b'I', b'I', 0x2a, 0x00, // Little-Endian TIFF, magic 42
        0x08, 0x00, 0x00, 0x00, // IFD0 offset = 8
        0x01, 0x00, // 1 IFD entry
        0x12, 0x01, // Tag 0x0112 (Orientation)
        0x03, 0x00, // Type SHORT (3)
        0x01, 0x00, 0x00, 0x00, // Count = 1
        0x06, 0x00, 0x00, 0x00, // Value = 6 (Rotate 90 CW)
        0x00, 0x00, 0x00, 0x00, // Next IFD = 0
    ];
    let mut exif_jpeg = Vec::with_capacity(base_jpeg.len() + exif_app1.len());
    exif_jpeg.extend_from_slice(&base_jpeg[..2]);
    exif_jpeg.extend_from_slice(&exif_app1);
    exif_jpeg.extend_from_slice(&base_jpeg[2..]);

    let boundary = "ralo-test-boundary";
    let location_json = r#"{"longitude":105.826,"latitude":20.967,"name":"Chung cư D2-CT2"}"#;
    let song_json = r#"{"id":"ZW12345","enable_lyric":false}"#;
    let mut mp = Vec::with_capacity(exif_jpeg.len() + 1024);
    mp.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"cold.jpg\"\r\nContent-Type: image/jpeg\r\n\r\n"
        )
        .as_bytes(),
    );
    mp.extend_from_slice(&exif_jpeg);
    mp.extend_from_slice(
        format!(
            "\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"caption\"\r\n\r\nNgày lạnh\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"privacy\"\r\n\r\nfriends\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"location\"\r\n\r\n{location_json}\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"song\"\r\n\r\n{song_json}\r\n--{boundary}--\r\n"
        )
        .as_bytes(),
    );

    let resp = app
        .clone()
        .oneshot(
            axum::http::Request::builder()
                .method(Method::POST)
                .uri("/api/timeline/post")
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .header(header::COOKIE, &cookie)
                .body(Body::from(mp))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = resp.status().as_u16();
    let resp_bytes = to_bytes(resp.into_body(), 1024 * 1024).await.unwrap();
    let resp_json: Value = serde_json::from_slice(&resp_bytes).unwrap();
    assert_eq!(status, 200, "{resp_json}");
    assert_eq!(resp_json["ok"], true);
    assert_eq!(resp_json["feed_id"], 99001_i64);

    let uploaded = {
        let guard = uploaded_bytes.lock().unwrap();
        assert_eq!(guard.len(), 1);
        guard[0].clone()
    };

    {
        let queries = config_queries.lock().unwrap();
        assert_eq!(queries.len(), 1);
        let q = &queries[0];
        assert_eq!(q.get("uploadFeature").map(String::as_str), Some("1"));
        assert_eq!(q.get("width").map(String::as_str), Some("1179"));
        assert_eq!(q.get("height").map(String::as_str), Some("2556"));
        assert!(
            q.get("fileName")
                .is_some_and(|name| name.ends_with(".jpg")),
            "unexpected fileName: {:?}",
            q.get("fileName")
        );
        assert_eq!(
            q.get("fileSize").map(String::as_str),
            Some(uploaded.len().to_string().as_str())
        );
    }

    let meta = inspect_jpeg(&uploaded).expect("uploaded photo must be valid JPEG");
    assert!(
        meta.is_timeline_safe_baseline(),
        "uploaded photo is not timeline-safe baseline JPEG: {meta:?}"
    );
    assert_eq!(meta.orientation, 1_u16);
    assert_eq!(meta.raw_width, 1179_u32);
    assert_eq!(meta.raw_height, 2556_u32);

    let uploaded_for_dec = uploaded.clone();
    let mut dec_child = tokio::process::Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "jpeg_pipe",
            "-i",
            "pipe:0",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "pipe:1",
        ])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .expect("cần cài ffmpeg để giải mã ảnh JPEG test (FFMPEG_REQUIRED=1)");
    let mut dec_stdin = dec_child.stdin.take().unwrap();
    let dec_writer = tokio::spawn(async move {
        let _ = dec_stdin.write_all(&uploaded_for_dec).await;
    });
    let dec_out = dec_child.wait_with_output().await.unwrap();
    let _ = dec_writer.await;
    assert!(
        dec_out.status.success(),
        "ffmpeg decode failed: {}",
        String::from_utf8_lossy(&dec_out.stderr)
    );
    let dst_w = 1179_usize;
    let dst_h = 2556_usize;
    assert_eq!(dec_out.stdout.len(), dst_w * dst_h * 3);

    let pixel = |x: usize, y: usize| -> (u8, u8, u8) {
        let i = (y * dst_w + x) * 3;
        (dec_out.stdout[i], dec_out.stdout[i + 1], dec_out.stdout[i + 2])
    };
    let (tl_r, tl_g, tl_b) = pixel(dst_w / 4, dst_h / 4);
    assert!(
        tl_r > 200_u8 && tl_g < 60_u8 && tl_b < 60_u8,
        "TL expected red, got ({tl_r}, {tl_g}, {tl_b})"
    );
    let (tr_r, tr_g, tr_b) = pixel(3 * dst_w / 4, dst_h / 4);
    assert!(
        tr_r < 60_u8 && tr_g > 200_u8 && tr_b < 60_u8,
        "TR expected green, got ({tr_r}, {tr_g}, {tr_b})"
    );
    let (bl_r, bl_g, bl_b) = pixel(dst_w / 4, 3 * dst_h / 4);
    assert!(
        bl_r < 60_u8 && bl_g < 60_u8 && bl_b > 200_u8,
        "BL expected blue, got ({bl_r}, {bl_g}, {bl_b})"
    );
    let (br_r, br_g, br_b) = pixel(3 * dst_w / 4, 3 * dst_h / 4);
    assert!(
        br_r > 200_u8 && br_g > 200_u8 && br_b < 60_u8,
        "BR expected yellow, got ({br_r}, {br_g}, {br_b})"
    );

    {
        let recorded = fake_sock.recorded.lock().unwrap();
        assert_eq!(recorded.len(), 1);
        let call = &recorded[0];
        assert_eq!(call.cmd, 1796_i16);
        assert_eq!(call.sub_cmd, 1_i8);
        assert!(call.body.len() >= 25, "1796 packet too short: {}", call.body.len());
        let ts_ms = i64::from_le_bytes(call.body[17..25].try_into().unwrap());
        assert!(ts_ms > 0_i64, "unexpected timestamp_ms: {ts_ms}");
        let expected = build_create_photo_post_with_extras(
            50_000_012_345_i64,
            "Ngày lạnh",
            PostPrivacy::Friends,
            1179_i32,
            2556_i32,
            ts_ms,
            DEFAULT_DEVICE_TYPE,
            &PostExtras {
                location: Some(PostLocation {
                    longitude: 105.826_f64,
                    latitude: 20.967_f64,
                    name: "Chung cư D2-CT2".into(),
                }),
                song: Some(PostSong {
                    id: "ZW12345".into(),
                    enable_lyric: false,
                }),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(call.body, expected);
    }

    fake_sock.peer.abort();
}

#[tokio::test]
async fn timeline_video_with_song_returns_400_without_upload_or_socket_and_multi_photo_with_song_location_sends_1245()
{
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    use axum::{
        Json, Router,
        body::{Body, to_bytes},
        extract::{Request, State},
        http::{Method, StatusCode, header},
        response::{IntoResponse, Response},
    };
    use serde_json::Value;
    use tower::ServiceExt as _;

    use super::mobile_test_harness::{
        FakeSocketReply, seed_mobile_account, session_with_fake_socket_and_http,
        spawn_fake_mobile_socket,
    };
    use crate::{
        mobile::timeline::{PostExtras, PostLocation, PostSong, build_create_album_post_params},
        test_support::FakeZalo,
    };

    #[derive(Clone)]
    struct CountingUploadState {
        upload_calls: Arc<AtomicUsize>,
    }

    async fn handle_counting_upload(
        State(state): State<CountingUploadState>,
        request: Request,
    ) -> Response {
        let path = request.uri().path().to_owned();
        if path == "/upload-config" || path == "/upload" {
            state.upload_calls.fetch_add(1_usize, Ordering::SeqCst);
        }
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error_code": -1, "path": path })),
        )
            .into_response()
    }

    let upload_calls = Arc::new(AtomicUsize::new(0_usize));
    let fake_http = FakeZalo::spawn(
        Router::new()
            .fallback(handle_counting_upload)
            .with_state(CountingUploadState {
                upload_calls: Arc::clone(&upload_calls),
            }),
    )
    .await;
    let base = format!("http://{}", fake_http.addr);

    let (port, fake_sock) = spawn_fake_mobile_socket(
        1001_i32,
        vec![FakeSocketReply::Json(json!({
            "error_code": 0,
            "data": { "feed_id": 99002_i64 }
        }))],
    )
    .await;

    let mut session = session_with_fake_socket_and_http(1001_i64, port, None, &[]);
    session
        .service_hosts
        .insert("upload_config".into(), format!("{base}/upload-config"));
    session.service_map_synced_at_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;

    let root = Fixture::new();
    seed_mobile_account(&root, session);
    let app = router(root.config(&[("ZALO_PC_WS", "0")]).unwrap());
    let cookie = login_ok(&app).await;

    // Case 1: JSON video + song -> 400 nhac_chi_gan_voi_anh, no upload, no socket
    let (c_vid_json, _, body_vid_json) = send(
        &app,
        "POST",
        "/api/timeline/post",
        &cookie,
        r#"{"type":"video","video_id":"vid_1","width":720,"height":1280,"song":{"id":"ZW1","enable_lyric":false}}"#,
    )
    .await;
    assert_eq!(c_vid_json, 400_u16, "{body_vid_json}");
    assert_eq!(body_vid_json["error"], "nhac_chi_gan_voi_anh");
    assert_eq!(fake_sock.recorded.lock().unwrap().len(), 0_usize);
    assert_eq!(upload_calls.load(Ordering::SeqCst), 0_usize);

    // Case 2: Multipart video + song -> 400 nhac_chi_gan_voi_anh, no upload, no socket
    let boundary = "ralo-video-song-boundary";
    let mut mp = Vec::new();
    mp.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"video\"; filename=\"clip.mp4\"\r\nContent-Type: video/mp4\r\n\r\n"
        )
        .as_bytes(),
    );
    mp.extend_from_slice(b"\x00\x00\x00\x18ftypisom\x00\x00\x02\x00");
    mp.extend_from_slice(
        format!(
            "\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"song\"\r\n\r\n{{\"id\":\"ZW1\",\"enable_lyric\":false}}\r\n--{boundary}--\r\n"
        )
        .as_bytes(),
    );
    let resp_mp = app
        .clone()
        .oneshot(
            axum::http::Request::builder()
                .method(Method::POST)
                .uri("/api/timeline/post")
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .header(header::COOKIE, &cookie)
                .body(Body::from(mp))
                .unwrap(),
        )
        .await
        .unwrap();
    let status_mp = resp_mp.status().as_u16();
    let body_mp_bytes = to_bytes(resp_mp.into_body(), 1024 * 1024).await.unwrap();
    let body_mp: Value = serde_json::from_slice(&body_mp_bytes).unwrap();
    assert_eq!(status_mp, 400_u16, "{body_mp}");
    assert_eq!(body_mp["error"], "nhac_chi_gan_voi_anh");
    assert_eq!(fake_sock.recorded.lock().unwrap().len(), 0_usize);
    assert_eq!(upload_calls.load(Ordering::SeqCst), 0_usize);

    // Case 3: JSON multi-photo (type:"album", 2 photos) + song + location -> 200, sends 1245/11
    let caption = "Nhiều ảnh có nhạc";
    let (c_album, _, body_album) = send(
        &app,
        "POST",
        "/api/timeline/post",
        &cookie,
        r#"{"type":"album","caption":"Nhiều ảnh có nhạc","privacy":"friends","photos":[{"photo_id":101,"width":800,"height":600},{"photo_id":102,"width":1080,"height":1350}],"location":{"longitude":105.826,"latitude":20.967,"name":"Hà Nội"},"song":{"id":"ZW999","enable_lyric":true}}"#,
    )
    .await;
    assert_eq!(c_album, 200_u16, "{body_album}");
    assert_eq!(body_album["ok"], true);
    assert_eq!(body_album["feed_id"], 99002_i64);
    assert_eq!(upload_calls.load(Ordering::SeqCst), 0_usize);

    {
        let recorded = fake_sock.recorded.lock().unwrap();
        assert_eq!(recorded.len(), 1_usize);
        let call = &recorded[0];
        assert_eq!(call.cmd, 1245_i16);
        assert_eq!(call.sub_cmd, 11_i8);
        // 1245/11 layout: count(4) + 2*photo_id(16) + device_type(4) + cap_len(4) + cap + tags_len(4) + ts_ms(8)
        let ts_off = 4_usize + 2_usize * 8_usize + 4_usize + 4_usize + caption.len() + 4_usize;
        assert!(
            call.body.len() >= ts_off + 8_usize,
            "1245/11 packet too short: {}",
            call.body.len()
        );
        let ts_ms = i64::from_le_bytes(call.body[ts_off..ts_off + 8_usize].try_into().unwrap());
        assert!(ts_ms > 0_i64, "unexpected timestamp_ms: {ts_ms}");
        let expected = build_create_album_post_params(
            &[(101_i64, 800_i32, 600_i32), (102_i64, 1080_i32, 1350_i32)],
            caption,
            PostPrivacy::Friends,
            ts_ms,
            DEFAULT_DEVICE_TYPE,
            &PostExtras {
                location: Some(PostLocation {
                    longitude: 105.826_f64,
                    latitude: 20.967_f64,
                    name: "Hà Nội".into(),
                }),
                song: Some(PostSong {
                    id: "ZW999".into(),
                    enable_lyric: true,
                }),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(call.body, expected);
    }

    fake_sock.peer.abort();
}
