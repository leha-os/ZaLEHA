use axum::{
    extract::Request,
    http::StatusCode,
    middleware::{from_fn, Next},
    response::{IntoResponse, Response},
};
use jni::{
    objects::{JObject, JString},
    JNIEnv,
};
use std::net::SocketAddr;

#[no_mangle]
pub extern "system" fn Java_com_leha_zaleha_mobile_MobileEngine_start(
    mut env: JNIEnv,
    _obj: JObject,
    path: JString,
    key: JString,
) -> i32 {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let dir: String = env.get_string(&path).ok()?.into();
        let token: String = env.get_string(&key).ok()?.into();
        if token.len() != 64 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .stack_size(8388608)
            .spawn(move || {
                let rt = tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .thread_stack_size(8388608)
                    .enable_all()
                    .build()
                    .unwrap();
                rt.block_on(async move {
                    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
                    let addr = listener.local_addr().unwrap();
                    let cfg = zalo_rs::config::Config::from_values(|k| match k {
                        "ZALO_PC_PERSONAL_MODE" => Some("1".into()),
                        "ZALO_PC_PERSONAL_TOKEN" => Some(token.clone()),
                        "ZALO_PC_DATA_DIR" => Some(dir.clone()),
                        "ZALO_PC_HOST" => Some("127.0.0.1".into()),
                        "ZALO_PC_PORT" => Some(addr.port().to_string()),
                        _ => None,
                    })
                    .unwrap();
                    let cookie = format!("zalo_pc_app={token}");
                    let app =
                        zalo_rs::router(cfg).layer(from_fn(move |req: Request, next: Next| {
                            let h = req.headers();
                            let ok = h.get("host").is_some_and(|x| x == addr.to_string().as_str())
                                && h.get("origin")
                                    .is_none_or(|x| x == format!("http://{addr}").as_str())
                                && h.get("cookie")
                                    .and_then(|v| v.to_str().ok())
                                    .is_some_and(|s| s.split(';').any(|p| p.trim() == cookie));
                            async move {
                                if !ok {
                                    return StatusCode::FORBIDDEN.into_response();
                                }
                                let mut res: Response = next.run(req).await;
                                res.headers_mut()
                                    .insert("referrer-policy", "no-referrer".parse().unwrap());
                                res
                            }
                        }));
                    if tx.send(addr.port()).is_ok() {
                        let _ = axum::serve(
                            listener,
                            app.into_make_service_with_connect_info::<SocketAddr>(),
                        )
                        .await;
                    }
                });
            })
            .ok()?;
        rx.recv_timeout(std::time::Duration::from_secs(35))
            .ok()
            .map(i32::from)
    }))
    .ok()
    .flatten()
    .unwrap_or(0)
}
