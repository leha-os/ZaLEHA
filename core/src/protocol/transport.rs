//! Generic WebSocket transport with reconnect/backoff and keep-alive.
//! Used by protocol adapters that need a realtime socket.

use futures_util::{SinkExt, StreamExt};
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

pub enum Frame {
    Text(String),
    Binary(Vec<u8>),
    Closed(String),
}

/// Runs until `outgoing` is closed. Every inbound frame goes to `inbound`.
pub async fn run_socket(
    url: String,
    headers: Vec<(String, String)>,
    mut outgoing: mpsc::Receiver<Message>,
    inbound: mpsc::Sender<Frame>,
) {
    let mut backoff = 1u64;
    loop {
        let mut req = match tokio_tungstenite::tungstenite::client::IntoClientRequest::into_client_request(url.as_str()) {
            Ok(r) => r,
            Err(e) => {
                let _ = inbound.send(Frame::Closed(format!("bad url: {e}"))).await;
                return;
            }
        };
        for (k, v) in &headers {
            if let (Ok(name), Ok(val)) = (
                tokio_tungstenite::tungstenite::http::HeaderName::from_bytes(k.as_bytes()),
                tokio_tungstenite::tungstenite::http::HeaderValue::from_str(v),
            ) {
                req.headers_mut().insert(name, val);
            }
        }
        match tokio::time::timeout(Duration::from_secs(10), tokio_tungstenite::connect_async(req)).await {
            Ok(Ok((ws, _))) => {
                backoff = 1;
                let (mut sink, mut stream) = ws.split();
                let mut ping = tokio::time::interval(Duration::from_secs(25));
                loop {
                    tokio::select! {
                        msg = stream.next() => match msg {
                            Some(Ok(Message::Text(t))) => { let _ = inbound.send(Frame::Text(t.to_string())).await; }
                            Some(Ok(Message::Binary(b))) => { let _ = inbound.send(Frame::Binary(b.to_vec())).await; }
                            Some(Ok(_)) => {}
                            Some(Err(e)) => { let _ = inbound.send(Frame::Closed(e.to_string())).await; break; }
                            None => { let _ = inbound.send(Frame::Closed("eof".into())).await; break; }
                        },
                        out = outgoing.recv() => match out {
                            Some(m) => { if sink.send(m).await.is_err() { break; } }
                            None => { let _ = sink.close().await; return; }
                        },
                        _ = ping.tick() => { if sink.send(Message::Ping(Vec::new().into())).await.is_err() { break; } }
                    }
                }
            }
            _ => {
                let _ = inbound.send(Frame::Closed("connect failed".into())).await;
            }
        }
        tokio::time::sleep(Duration::from_secs(backoff)).await;
        backoff = (backoff * 2).min(60);
    }
}
