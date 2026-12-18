//! In-process demo backend. It simulates a chat server per account so every
//! feature (multi-account, realtime events, recall, polls, receipts...) can be
//! exercised end-to-end without a real service.

use super::*;
use anyhow::anyhow;
use parking_lot::Mutex;
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use serde_json::json;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub struct DemoBackend;

impl Backend for DemoBackend {
    fn name(&self) -> &'static str {
        "demo"
    }
    fn login(&self) -> Box<dyn LoginFlow> {
        Box::new(DemoLogin { started: None, uid: crate::crypto::random_id("") })
    }
    fn connect(&self, uid: &str, _credentials: &str) -> Arc<dyn Connection> {
        Arc::new(DemoConnection::new(uid))
    }
}

const FIRST: &[&str] = &["An", "Bình", "Chi", "Dũng", "Giang", "Hà", "Hải", "Hạnh", "Hùng", "Khánh", "Lan", "Linh", "Long", "Mai", "Minh", "Nam", "Ngọc", "Nhung", "Phong", "Phương", "Quân", "Quỳnh", "Sơn", "Tâm", "Thảo", "Thắng", "Trang", "Tuấn", "Vân", "Yến"];
const LAST: &[&str] = &["Nguyễn", "Trần", "Lê", "Phạm", "Hoàng", "Huỳnh", "Phan", "Vũ", "Võ", "Đặng", "Bùi", "Đỗ", "Hồ", "Ngô", "Dương"];
const MIDDLE: &[&str] = &["Văn", "Thị", "Minh", "Thu", "Đức", "Ngọc", "Hoài", "Quốc", "Thanh", "Gia"];
const GROUPS: &[&str] = &["Gia đình yêu thương 🏠", "Team Dự án Alpha", "Lớp 12A1 - Hội cựu HS", "Hội chạy bộ sáng sớm", "Phòng Kế toán", "Nhóm đi Đà Lạt"];
const LINES: &[&str] = &[
    "Chào bạn, hôm nay thế nào?",
    "Tối nay đi ăn lẩu không? 🍲",
    "Mình gửi file báo cáo rồi nhé",
    "*Nhắc nhở*: họp lúc 9h sáng mai",
    "Ok nhé 👍",
    "Đang bận chút, lát gọi lại sau",
    "Cuối tuần này có kế hoạch gì chưa?",
    "Xem cái này hay lắm https://vnexpress.net",
    "Haha 😂😂",
    "Đã nhận, cảm ơn bạn nhiều!",
    "Trời mưa to quá, đi đường cẩn thận nha",
    "_Hôm nay_ trời đẹp ghê ☀️",
    "Nhớ mang theo giấy tờ nha",
    "Mai mình đến muộn 15 phút",
    "Chúc mừng sinh nhật! 🎂🎉",
    "Tài liệu ở trong thư mục `Dự án/2026`",
    "Giá vé là 350k/người nhé",
    "Ai đặt bàn chưa vậy?",
    "Đồng ý với phương án 2",
    "{red:Gấp}: duyệt giúp mình đơn hàng",
];
const REPLIES: &[&str] = &["Ok bạn ơi 👌", "Mình biết rồi nha", "Haha đúng rồi", "Để mình xem lại đã", "Tuyệt vời 👏", "Ừ, chốt vậy đi", "Cảm ơn nhé ❤️"];

fn seed_of(s: &str) -> u64 {
    let h = crate::crypto::sha256_hex(s.as_bytes());
    u64::from_str_radix(&h[..16], 16).unwrap_or(7)
}

fn person(rng: &mut StdRng) -> String {
    format!(
        "{} {} {}",
        LAST[rng.gen_range(0..LAST.len())],
        MIDDLE[rng.gen_range(0..MIDDLE.len())],
        FIRST[rng.gen_range(0..FIRST.len())]
    )
}

fn now_ms() -> i64 {
    crate::util::now_ms()
}

struct DemoLogin {
    started: Option<std::time::Instant>,
    uid: String,
}

fn make_result(uid: &str, phone: &str) -> LoginResult {
    let mut rng = StdRng::seed_from_u64(seed_of(uid));
    LoginResult {
        uid: uid.to_string(),
        name: person(&mut rng),
        phone: phone.to_string(),
        avatar: String::new(),
        credentials: json!({ "demo_token": crate::crypto::random_id("t_") }).to_string(),
    }
}

#[async_trait]
impl LoginFlow for DemoLogin {
    async fn qr_generate(&mut self) -> Result<String> {
        self.started = Some(std::time::Instant::now());
        self.uid = crate::crypto::random_id("");
        Ok(format!("zaleha-demo://login?code={}", crate::crypto::random_id("")))
    }
    async fn qr_poll(&mut self) -> Result<LoginStatus> {
        let Some(start) = self.started else { return Err(anyhow!("QR chưa được tạo")) };
        let secs = start.elapsed().as_secs();
        Ok(if secs > 120 {
            LoginStatus::Expired
        } else if secs >= 6 {
            LoginStatus::Done(make_result(&format!("q{}", self.uid), ""))
        } else if secs >= 3 {
            LoginStatus::Scanned { name: make_result(&format!("q{}", self.uid), "").name }
        } else {
            LoginStatus::Waiting
        })
    }
    async fn otp_request(&mut self, phone: &str) -> Result<()> {
        let digits: String = phone.chars().filter(|c| c.is_ascii_digit()).collect();
        if digits.len() < 9 || digits.len() > 12 {
            return Err(anyhow!("Số điện thoại không hợp lệ"));
        }
        tokio::time::sleep(Duration::from_millis(400)).await;
        Ok(())
    }
    async fn otp_verify(&mut self, phone: &str, code: &str) -> Result<LoginResult> {
        if code.len() != 6 || !code.chars().all(|c| c.is_ascii_digit()) {
            return Err(anyhow!("Mã OTP gồm 6 chữ số"));
        }
        tokio::time::sleep(Duration::from_millis(400)).await;
        let digits: String = phone.chars().filter(|c| c.is_ascii_digit()).collect();
        Ok(make_result(&format!("p{}", digits), &digits))
    }
}

struct World {
    contacts: Vec<RemoteContact>,
    convs: Vec<RemoteConversation>,
    my_msgs: Vec<String>,
    polls: Vec<(String, String, usize)>, // (poll_id, conv_id, option count)
    tx: Option<mpsc::Sender<ServerEvent>>,
}

pub struct DemoConnection {
    uid: String,
    world: Mutex<World>,
    stopped: AtomicBool,
}

impl DemoConnection {
    fn new(uid: &str) -> Self {
        let mut rng = StdRng::seed_from_u64(seed_of(uid));
        let tag: String = crate::crypto::sha256_hex(uid.as_bytes())[..6].to_string();
        let n_contacts = rng.gen_range(18..28);
        let mut contacts = Vec::new();
        let mut convs = Vec::new();
        for i in 0..n_contacts {
            let id = format!("c{}_{}", tag, i);
            let name = person(&mut rng);
            contacts.push(RemoteContact {
                id: id.clone(),
                name: name.clone(),
                phone: format!("09{:08}", rng.gen_range(0..99_999_999)),
                avatar: String::new(),
                is_friend: i % 7 != 6,
                birthday: format!("{:02}/{:02}/{}", rng.gen_range(1..29), rng.gen_range(1..13), rng.gen_range(1970..2005)),
            });
            if i < n_contacts - 3 {
                convs.push(RemoteConversation {
                    id: format!("u_{}", id),
                    kind: 0,
                    title: name,
                    avatar: String::new(),
                    peer: Some(id),
                    members: vec![],
                });
            }
        }
        let n_groups = rng.gen_range(3..GROUPS.len());
        for g in 0..n_groups {
            let members: Vec<String> = (0..rng.gen_range(3..8)).map(|_| contacts[rng.gen_range(0..contacts.len())].id.clone()).collect();
            convs.push(RemoteConversation {
                id: format!("g{}_{}", tag, g),
                kind: 1,
                title: GROUPS[(g + rng.gen_range(0..GROUPS.len())) % GROUPS.len()].to_string(),
                avatar: String::new(),
                peer: None,
                members,
            });
        }
        DemoConnection {
            uid: uid.to_string(),
            world: Mutex::new(World { contacts, convs, my_msgs: vec![], polls: vec![], tx: None }),
            stopped: AtomicBool::new(false),
        }
    }

    fn pick_sender(&self, rng: &mut impl Rng, conv: &RemoteConversation) -> (String, String) {
        let w = self.world.lock();
        let id = match &conv.peer {
            Some(p) => p.clone(),
            None => conv.members.get(rng.gen_range(0..conv.members.len().max(1))).cloned().unwrap_or_default(),
        };
        let name = w.contacts.iter().find(|c| c.id == id).map(|c| c.name.clone()).unwrap_or_else(|| "Thành viên".into());
        (id, name)
    }

    fn text_msg(&self, rng: &mut impl Rng, conv: &RemoteConversation, ts: i64) -> RemoteMessage {
        let (sid, sname) = self.pick_sender(rng, conv);
        let raw = LINES[rng.gen_range(0..LINES.len())];
        let (body, spans) = crate::text::format::parse(raw);
        let (kind, body) = if rng.gen_bool(0.05) { (kind::STICKER, ["🐱", "🎉", "😍", "🙏", "🔥"][rng.gen_range(0..5)].to_string()) } else { (kind::TEXT, body) };
        RemoteMessage {
            id: crate::crypto::random_id("s_"),
            conv_id: conv.id.clone(),
            sender_id: sid,
            sender_name: sname,
            ts,
            kind,
            body,
            fmt: if spans.is_empty() { Value::Null } else { serde_json::to_value(spans).unwrap_or(Value::Null) },
            reply_to: None,
            attach: Value::Null,
            poll: None,
            meta: Value::Null,
        }
    }

    fn history(&self) -> Vec<RemoteMessage> {
        let mut rng = StdRng::seed_from_u64(seed_of(&self.uid) ^ 0x55);
        let convs = self.world.lock().convs.clone();
        let now = now_ms();
        let day = 86_400_000i64;
        let mut out = Vec::new();
        for (idx, conv) in convs.iter().enumerate() {
            // Some chats are stale on purpose (for the "inactive friends" filter).
            let last_days = match idx % 9 {
                4 => 45,
                7 => 120,
                _ => rng.gen_range(0..10),
            };
            let count = rng.gen_range(15..60);
            let mut ts = now - last_days * day - (count as i64) * rng.gen_range(600_000..7_200_000);
            for _ in 0..count {
                ts += rng.gen_range(60_000..7_200_000);
                let mut m = self.text_msg(&mut rng, conv, ts.min(now - last_days * day));
                if rng.gen_bool(0.3) {
                    m.sender_id = self.uid.clone();
                    m.sender_name = "Tôi".into();
                }
                out.push(m);
            }
        }
        out
    }
}

#[async_trait]
impl Connection for DemoConnection {
    async fn start(self: Arc<Self>, tx: mpsc::Sender<ServerEvent>, since_ts: i64) -> Result<()> {
        self.world.lock().tx = Some(tx.clone());
        tokio::time::sleep(Duration::from_millis(150)).await;
        let _ = tx.send(ServerEvent::Connected).await;
        if since_ts == 0 {
            let (contacts, convs) = {
                let w = self.world.lock();
                (w.contacts.clone(), w.convs.clone())
            };
            let _ = tx.send(ServerEvent::Contacts(contacts)).await;
            let _ = tx.send(ServerEvent::Conversations(convs)).await;
            let _ = tx.send(ServerEvent::History(self.history())).await;
        } else {
            // Delta: a few messages that "arrived" while we were offline.
            let mut rng = StdRng::from_entropy();
            let convs = self.world.lock().convs.clone();
            let now = now_ms();
            for _ in 0..rng.gen_range(0..3) {
                let conv = &convs[rng.gen_range(0..convs.len())];
                let ts = rng.gen_range(since_ts.min(now - 1)..now);
                let m = self.text_msg(&mut rng, conv, ts);
                let _ = tx.send(ServerEvent::Message(m)).await;
            }
        }
        let me = self.clone();
        tokio::spawn(async move {
            let mut rng = StdRng::from_entropy();
            while !me.stopped.load(Ordering::Relaxed) {
                tokio::time::sleep(Duration::from_secs(rng.gen_range(25..75))).await;
                if me.stopped.load(Ordering::Relaxed) {
                    break;
                }
                let convs = me.world.lock().convs.clone();
                let conv = convs[rng.gen_range(0..convs.len())].clone();
                let (sid, sname) = me.pick_sender(&mut rng, &conv);
                let _ = tx.send(ServerEvent::Typing { conv_id: conv.id.clone(), user_id: sid, name: sname }).await;
                tokio::time::sleep(Duration::from_secs(2)).await;
                let m = me.text_msg(&mut rng, &conv, now_ms());
                let (mid, cid) = (m.id.clone(), m.conv_id.clone());
                let _ = tx.send(ServerEvent::Message(m)).await;
                if rng.gen_bool(0.12) {
                    tokio::time::sleep(Duration::from_secs(5)).await;
                    let _ = tx.send(ServerEvent::Recall { conv_id: cid, msg_id: mid }).await;
                }
                let target = {
                    let w = me.world.lock();
                    if w.my_msgs.is_empty() { None } else { Some(w.my_msgs[rng.gen_range(0..w.my_msgs.len())].clone()) }
                };
                if let Some(t) = target {
                    if rng.gen_bool(0.3) {
                        let emoji = ["❤️", "👍", "😂", "😮"][rng.gen_range(0..4)].to_string();
                        let _ = tx.send(ServerEvent::Reaction { msg_id: t, user_id: "peer".into(), emoji: Some(emoji), action_id: String::new() }).await;
                    }
                }
            }
        });
        Ok(())
    }

    async fn execute(&self, op: &Op, _files: Vec<crate::protocol::UploadFile>) -> Result<Option<crate::protocol::Sent>> {
        tokio::time::sleep(Duration::from_millis(120)).await;
        match op {
            Op::Send(m) => {
                let sid = crate::crypto::random_id("s_");
                let (tx, conv) = {
                    let mut w = self.world.lock();
                    w.my_msgs.push(sid.clone());
                    if let Some(p) = &m.poll {
                        w.polls.push((p.id.clone(), m.conv_id.clone(), p.options.len()));
                    }
                    (w.tx.clone(), w.convs.iter().find(|c| c.id == m.conv_id).cloned())
                };
                if let (Some(tx), Some(conv)) = (tx, conv) {
                    let poll = m.poll.clone();
                    let sid2 = sid.clone();
                    let peer_name = self.pick_sender(&mut StdRng::from_entropy(), &conv);
                    tokio::spawn(async move {
                        let mut rng = StdRng::from_entropy();
                        tokio::time::sleep(Duration::from_millis(1500)).await;
                        let _ = tx.send(ServerEvent::Status { msg_id: sid2.clone(), status: 2 }).await;
                        if let Some(p) = poll {
                            for i in 0..rng.gen_range(1..5) {
                                tokio::time::sleep(Duration::from_secs(2)).await;
                                let _ = tx
                                    .send(ServerEvent::PollVote { poll_id: p.id.clone(), user_id: format!("voter{i}"), options: vec![rng.gen_range(0..p.options.len()) as i64] })
                                    .await;
                            }
                            return;
                        }
                        if conv.kind == 0 {
                            tokio::time::sleep(Duration::from_millis(1500)).await;
                            let _ = tx.send(ServerEvent::Status { msg_id: sid2, status: 3 }).await;
                            let _ = tx.send(ServerEvent::Typing { conv_id: conv.id.clone(), user_id: peer_name.0.clone(), name: peer_name.1.clone() }).await;
                            tokio::time::sleep(Duration::from_secs(2)).await;
                            let body = REPLIES[rng.gen_range(0..REPLIES.len())].to_string();
                            let _ = tx
                                .send(ServerEvent::Message(RemoteMessage {
                                    id: crate::crypto::random_id("s_"),
                                    conv_id: conv.id.clone(),
                                    sender_id: peer_name.0,
                                    sender_name: peer_name.1,
                                    ts: now_ms(),
                                    kind: kind::TEXT,
                                    body,
                                    fmt: Value::Null,
                                    reply_to: None,
                                    attach: Value::Null,
                                    poll: None,
                                    meta: Value::Null,
                                }))
                                .await;
                        }
                    });
                }
                Ok(Some(crate::protocol::Sent { server_id: sid, meta: Value::Null }))
            }
            _ => Ok(None),
        }
    }

    async fn typing(&self, _conv_id: &str) -> Result<()> {
        Ok(())
    }
    async fn seen(&self, _conv_id: &str, _meta: &Value) -> Result<()> {
        Ok(())
    }
    async fn delivered(&self, _conv_id: &str, _meta: &Value) -> Result<()> {
        Ok(())
    }
    async fn stop(&self) {
        self.stopped.store(true, Ordering::Relaxed);
        self.world.lock().tx = None;
    }
}
