//! Protocol layer. Everything that knows about the wire format of the chat
//! service lives under `protocol/`. The rest of the core only talks to the
//! `LoginFlow` and `Connection` traits, so an API change touches one place.

pub mod demo;
pub mod transport;
pub mod zalo;

use anyhow::Result;
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Arc;
use tokio::sync::mpsc;

pub mod kind {
    pub const TEXT: i64 = 0;
    pub const IMAGE: i64 = 1;
    pub const FILE: i64 = 2;
    pub const VOICE: i64 = 3;
    pub const STICKER: i64 = 4;
    pub const POLL: i64 = 5;
    pub const SYSTEM: i64 = 6;
    pub const VIDEO: i64 = 7;
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoginResult {
    pub uid: String,
    pub name: String,
    pub phone: String,
    pub avatar: String,
    /// Opaque session credentials (cookies, secret keys...). Stored only inside
    /// the encrypted per-account database, never logged.
    pub credentials: String,
}

#[derive(Debug, Clone)]
pub enum LoginStatus {
    Waiting,
    Scanned { name: String },
    Done(LoginResult),
    Expired,
}

#[async_trait]
pub trait LoginFlow: Send {
    /// Returns the payload to encode as QR code.
    async fn qr_generate(&mut self) -> Result<String>;
    async fn qr_poll(&mut self) -> Result<LoginStatus>;
    async fn otp_request(&mut self, phone: &str) -> Result<()>;
    async fn otp_verify(&mut self, phone: &str, code: &str) -> Result<LoginResult>;
    /// Import an existing web session (cookies + device id) exported by the user.
    async fn import_session(&mut self, _raw: &str) -> Result<LoginResult> {
        Err(anyhow::anyhow!("Chế độ này không hỗ trợ nhập phiên"))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteContact {
    pub id: String,
    pub name: String,
    pub phone: String,
    pub avatar: String,
    pub is_friend: bool,
    /// "DD/MM/YYYY" or "DD/MM" when known.
    #[serde(default)]
    pub birthday: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteConversation {
    pub id: String,
    /// 0 = direct, 1 = group
    pub kind: i64,
    pub title: String,
    pub avatar: String,
    /// For direct chats: the peer user id.
    pub peer: Option<String>,
    pub members: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PollDef {
    pub id: String,
    pub question: String,
    pub options: Vec<String>,
    pub multi: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteMessage {
    pub id: String,
    pub conv_id: String,
    pub sender_id: String,
    pub sender_name: String,
    pub ts: i64,
    pub kind: i64,
    pub body: String,
    /// Style spans (JSON array) or null.
    pub fmt: Value,
    pub reply_to: Option<String>,
    pub attach: Value,
    pub poll: Option<PollDef>,
    /// Protocol-specific ids needed to react / recall / mark seen later.
    #[serde(default)]
    pub meta: Value,
}

#[derive(Debug, Clone)]
pub enum ServerEvent {
    Connected,
    Disconnected(String),
    Contacts(Vec<RemoteContact>),
    Conversations(Vec<RemoteConversation>),
    Message(RemoteMessage),
    /// Batch of history (does not trigger notifications or unread counters).
    History(Vec<RemoteMessage>),
    Recall { conv_id: String, msg_id: String },
    Reaction { msg_id: String, user_id: String, emoji: Option<String>, action_id: String },
    Typing { conv_id: String, user_id: String, name: String },
    Status { msg_id: String, status: i64 },
    PollVote { poll_id: String, user_id: String, options: Vec<i64> },
    Pin { conv_id: String, msg_id: String, pinned: bool },
    /// Server-side conversation state: muted (conv, until ms / 1 = forever) and pinned chats.
    ConvState { mutes: Vec<(String, i64)>, pinned: Option<Vec<String>> },
    /// Sync progress: {"phase": connecting|contacts|groups|messages|done|error, "text": ..., ...}
    Sync(Value),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutgoingMessage {
    pub local_id: String,
    pub conv_id: String,
    pub kind: i64,
    pub body: String,
    pub fmt: Value,
    pub reply_to: Option<String>,
    pub attach: Value,
    pub poll: Option<PollDef>,
    /// Client message id (numeric) used to match the server echo.
    #[serde(default)]
    pub cli: i64,
    /// Meta of the replied message (for quoting).
    #[serde(default)]
    pub reply_meta: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op")]
pub enum Op {
    Send(OutgoingMessage),
    React {
        msg_id: String,
        emoji: Option<String>,
        #[serde(default)]
        conv_id: String,
        #[serde(default)]
        meta: Value,
    },
    Recall {
        conv_id: String,
        msg_id: String,
        #[serde(default)]
        meta: Value,
    },
    Pin { conv_id: String, msg_id: String, pinned: bool },
    Vote { poll_id: String, options: Vec<i64> },
}

/// Result of a successful send.
#[derive(Debug, Clone)]
pub struct Sent {
    pub server_id: String,
    pub meta: Value,
}

/// Decrypted attachment bytes handed to the protocol for upload.
#[derive(Clone)]
pub struct UploadFile {
    pub name: String,
    pub mime: String,
    /// Plaintext size in bytes.
    pub size: u64,
    pub src: UploadSrc,
    pub width: u32,
    pub height: u32,
    /// JPEG preview frame (videos).
    pub thumb: Option<Vec<u8>>,
    pub duration_ms: i64,
}

/// Where the plaintext of an upload comes from: memory, or an encrypted media file
/// that is decrypted piece by piece while uploading.
#[derive(Clone)]
pub enum UploadSrc {
    Bytes(Vec<u8>),
    Stored(std::path::PathBuf, [u8; 32]),
}

impl UploadFile {
    pub fn reader(&self) -> anyhow::Result<crate::media::PieceReader> {
        match &self.src {
            UploadSrc::Bytes(b) => Ok(crate::media::PieceReader::from_bytes(b.clone())),
            UploadSrc::Stored(p, k) => crate::media::PieceReader::open(p, k),
        }
    }

    /// Whole plaintext (small files only: photos, voice).
    pub fn bytes(&self) -> anyhow::Result<Vec<u8>> {
        if let UploadSrc::Bytes(b) = &self.src {
            return Ok(b.clone());
        }
        let mut r = self.reader()?;
        let mut out = Vec::with_capacity(self.size as usize);
        while let Some(p) = r.next(4 << 20)? {
            out.extend_from_slice(&p);
        }
        Ok(out)
    }
}

#[async_trait]
pub trait Connection: Send + Sync {
    /// Open the realtime channel and deliver events into `tx`.
    /// `since_ts` is the last sync point (0 = full sync).
    async fn start(self: Arc<Self>, tx: mpsc::Sender<ServerEvent>, since_ts: i64) -> Result<()>;
    /// Execute one queued operation; returns server ids for sends.
    async fn execute(&self, op: &Op, files: Vec<UploadFile>) -> Result<Option<Sent>>;
    async fn typing(&self, conv_id: &str) -> Result<()>;
    /// `meta` is the stored protocol meta of the message (or `{"id": ...}`).
    async fn seen(&self, conv_id: &str, meta: &Value) -> Result<()>;
    async fn delivered(&self, conv_id: &str, meta: &Value) -> Result<()>;
    /// Older messages of one conversation (`before` = oldest known server id).
    async fn load_history(&self, _conv_id: &str, _before: Option<String>) -> Result<Vec<RemoteMessage>> {
        Ok(vec![])
    }
    /// Resolve phone numbers to user ids: (phone, uid, name).
    async fn lookup_phones(&self, _phones: &[String]) -> Result<Vec<(String, String, String)>> {
        Ok(vec![])
    }
    /// Restore old messages from the user's phone (Zalo "đồng bộ tin nhắn").
    async fn sync_from_phone(&self, _from_ms: i64, _cache: std::path::PathBuf, _tx: mpsc::Sender<ServerEvent>) -> Result<Value> {
        Err(anyhow::anyhow!("Tài khoản này không hỗ trợ đồng bộ từ điện thoại"))
    }
    /// Delete a message on the server (`only_me` = for this account on all its devices).
    async fn delete_msg(&self, _conv_id: &str, _meta: &Value, _only_me: bool) -> Result<()> {
        Ok(())
    }
    /// Protocol extras: "mute", "pin", "unread", "card", "reminder", "link".
    async fn extra(&self, _op: &str, _args: &Value) -> Result<Value> {
        Ok(Value::Null)
    }
    /// what: "self" (own display name), "alias" (friend nickname), "group" (group name).
    async fn rename(&self, _what: &str, _target: &str, _name: &str) -> Result<()> {
        Err(anyhow::anyhow!("Tài khoản demo không đổi tên được"))
    }
    /// Current (possibly refreshed) credentials to persist.
    async fn credentials(&self) -> Option<String> {
        None
    }
    async fn stop(&self);
}

pub trait Backend: Send + Sync {
    fn name(&self) -> &'static str;
    fn login(&self) -> Box<dyn LoginFlow>;
    fn connect(&self, uid: &str, credentials: &str) -> Arc<dyn Connection>;
}

pub fn backend(mode: &str) -> Box<dyn Backend> {
    match mode {
        "zalo" => Box::new(zalo::ZaloBackend),
        _ => Box::new(demo::DemoBackend),
    }
}
