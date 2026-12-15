//! Live probe: generate a Zalo login QR (no login is completed).
use zaleha_core::protocol::{LoginFlow, LoginStatus};
fn main() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let http = reqwest::Client::builder().user_agent(zaleha_core::protocol::zalo::client::USER_AGENT).build().unwrap();
        println!("api version: {:?}", zaleha_core::protocol::zalo::client::detect_api_version(&http).await);
        let mut f = zaleha_core::protocol::zalo::login::ZaloLogin::new();
        match f.qr_generate().await {
            Ok(img) => {
                println!("qr ok, data-url length {}", img.len());
                let png = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, img.trim_start_matches("data:image/png;base64,")).unwrap();
                std::fs::write(std::env::args().nth(1).unwrap_or("/tmp/qr.png".into()), &png).unwrap();
                match f.qr_poll().await {
                    Ok(LoginStatus::Waiting) => println!("poll: waiting (expected)"),
                    Ok(LoginStatus::Expired) => println!("poll: expired"),
                    Ok(_) => println!("poll: other"),
                    Err(e) => println!("poll error: {e}"),
                }
            }
            Err(e) => println!("qr error: {e}"),
        }
    });
}
