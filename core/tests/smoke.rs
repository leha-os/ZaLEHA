//! End-to-end smoke test of the core on the host: two accounts, isolation,
//! messaging, search, recall, forward, removal.
use serde_json::{json, Value};

fn call(m: &str, a: Value) -> Value {
    zaleha_core::api::call(m, &a).unwrap_or_else(|e| panic!("{m}: {e}"))
}

#[test]
fn multi_account_flow() {
    let dir = std::env::temp_dir().join(format!("zaleha_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mk = "11".repeat(32);
    zaleha_core::api::init(dir.to_str().unwrap(), &mk, "{}").unwrap();
    call("backend.set", json!({"value": "demo"}));
    let k1 = "22".repeat(32);
    let k2 = "33".repeat(32);
    let f1 = call("login.otp_request", json!({"dbKey": k1, "phone": "0901234567"}));
    let a1 = call("login.otp_verify", json!({"flow": f1["flow"], "phone": "0901234567", "code": "123456"}));
    let f2 = call("login.otp_request", json!({"dbKey": k2, "phone": "0907654321"}));
    let a2 = call("login.otp_verify", json!({"flow": f2["flow"], "phone": "0907654321", "code": "654321"}));
    let acc1 = a1["account"]["id"].as_str().unwrap().to_string();
    let acc2 = a2["account"]["id"].as_str().unwrap().to_string();
    assert_ne!(acc1, acc2);
    // logging in again on the same account refreshes it instead of adding a duplicate
    let f3 = call("login.otp_request", json!({"dbKey": "44".repeat(32), "phone": "0901234567"}));
    let again = call("login.otp_verify", json!({"flow": f3["flow"], "phone": "0901234567", "code": "123456"}));
    assert_eq!(again["account"]["id"], acc1.as_str());
    assert_eq!(again["account"]["existing"], true);
    assert_eq!(call("accounts.list", json!({}))["accounts"].as_array().unwrap().len(), 2);

    std::thread::sleep(std::time::Duration::from_millis(1500));
    let c1 = call("conv.list", json!({"acc": acc1}));
    let c2 = call("conv.list", json!({"acc": acc2}));
    assert!(c1.as_array().unwrap().len() > 10);
    let ids1: Vec<&str> = c1.as_array().unwrap().iter().map(|c| c["id"].as_str().unwrap()).collect();
    for c in c2.as_array().unwrap() {
        assert!(!ids1.contains(&c["id"].as_str().unwrap()), "conversations leaked between accounts");
    }
    let conv = ids1[0].to_string();
    let sent = call("msg.send", json!({"acc": acc1, "conv": conv, "text": "*Xin chào* Đà Lạt mộng mơ https://example.com"}));
    assert_eq!(sent["body"], "Xin chào Đà Lạt mộng mơ https://example.com");
    let page = call("msg.page", json!({"acc": acc1, "conv": conv, "limit": 50}));
    assert!(page.as_array().unwrap().len() <= 50);
    let r = call("search", json!({"acc": acc1, "scope": "acc", "q": "da lat mong"}));
    assert_eq!(r["msgs"].as_array().unwrap().len(), 1);
    let r = call("search", json!({"acc": acc2, "scope": "acc", "q": "da lat mong"}));
    assert_eq!(r["msgs"].as_array().unwrap().len(), 0);
    let r = call("search", json!({"acc": acc2, "scope": "all", "q": "da lat mong"}));
    assert_eq!(r["msgs"].as_array().unwrap().len(), 1);
    // forward A -> B
    let c2id = c2[0]["id"].as_str().unwrap();
    call("msg.forward", json!({"acc": acc1, "msg": sent["id"], "dstAcc": acc2, "dstConv": c2id}));
    let r = call("search", json!({"acc": acc2, "scope": "acc", "q": "mong mo"}));
    assert_eq!(r["msgs"].as_array().unwrap().len(), 1);
    // poll + vote
    let p = call("poll.create", json!({"acc": acc1, "conv": conv, "question": "Đi đâu?", "options": ["Biển", "Núi"]}));
    call("poll.vote", json!({"acc": acc1, "poll": p["poll"]["id"], "options": [1]}));
    let m = call("msg.get", json!({"acc": acc1, "msg": p["id"]}));
    assert_eq!(m["poll"]["options"][1]["votes"], 1);
    // react, pin, recall
    call("msg.react", json!({"acc": acc1, "msg": sent["id"], "emoji": "❤️"}));
    call("msg.pin", json!({"acc": acc1, "conv": conv, "msg": sent["id"], "pinned": true}));
    let pins = call("conv.pins", json!({"acc": acc1, "conv": conv})); println!("PINS {pins}"); println!("MSG {}", call("msg.get", json!({"acc": acc1, "msg": sent["id"]})));
    assert_eq!(pins.as_array().unwrap().len(), 1);
    call("msg.recall", json!({"acc": acc1, "msg": sent["id"]}));
    let r = call("search", json!({"acc": acc1, "scope": "acc", "q": "mong mo"}));
    assert_eq!(r["msgs"].as_array().unwrap().len(), 0);
    // pins & privacy
    call("pin.set", json!({"acc": acc1, "which": "app", "pin": "1234"}));
    assert_eq!(call("pin.verify", json!({"acc": acc1, "which": "app", "pin": "1234"})), json!(true));
    assert_eq!(call("pin.verify", json!({"acc": acc1, "which": "app", "pin": "0000"})), json!(false));
    // perf seed + paging
    let t = std::time::Instant::now();
    let seed = call("dev.seed", json!({"acc": acc2, "count": 100000}));
    println!("seed 100k: {:?}", t.elapsed());
    let t = std::time::Instant::now();
    let pg = call("msg.page", json!({"acc": acc2, "conv": seed["conv"], "limit": 50}));
    let last = pg.as_array().unwrap().last().unwrap().clone();
    let pg2 = call("msg.page", json!({"acc": acc2, "conv": seed["conv"], "limit": 50, "beforeTs": last["ts"], "beforeRow": last["rowid"]}));
    assert_eq!(pg2.as_array().unwrap().len(), 50);
    println!("2 pages: {:?}", t.elapsed());
    let t = std::time::Instant::now();
    let r = call("search", json!({"acc": acc2, "scope": "acc", "q": "khan cap"}));
    println!("search 100k: {:?} hits={}", t.elapsed(), r["msgs"].as_array().unwrap().len());
    assert!(!r["msgs"].as_array().unwrap().is_empty());
    // inactive friends
    let inactive = call("friends.inactive", json!({"acc": acc1, "days": 30}));
    println!("inactive: {}", inactive.as_array().unwrap().len());
    // ---------- home tabs ----------
    let msgs = call("conv.list", json!({"acc": acc1, "filter": "messages"}));
    assert!(msgs.as_array().unwrap().iter().all(|c| c["lastTs"].as_i64().unwrap_or(0) > 0), "{}", msgs);
    let ts: Vec<i64> = msgs.as_array().unwrap().iter().filter(|c| !c["pinned"].as_bool().unwrap_or(false)).map(|c| c["lastTs"].as_i64().unwrap()).collect();
    assert!(ts.windows(2).all(|w| w[0] >= w[1]), "messages tab must be newest first");
    let groups = call("conv.list", json!({"acc": acc1, "filter": "groups"}));
    assert!(groups.as_array().unwrap().iter().all(|c| c["kind"] == 1));
    let friends = call("friends.list", json!({"acc": acc1}));
    assert!(!friends.as_array().unwrap().is_empty());
    assert!(call("recall.log", json!({"acc": acc1})).is_array());
    // ---------- CRM ----------
    call("sys.tz", json!({"offsetMin": 420}));
    let contacts = call("contacts.list", json!({"acc": acc1}));
    let list = contacts.as_array().unwrap();
    assert!(list.len() > 5);
    assert!(list.iter().any(|c| !c["birthday"].as_str().unwrap_or("").is_empty()));
    let cid = list[0]["id"].as_str().unwrap().to_string();
    call("crm.contact_set", json!({"acc": acc1, "id": cid, "tags": ["VIP", "khach"], "note": "", "birthday": "", "optOut": false}));
    assert_eq!(call("crm.tags", json!({"acc": acc1})), json!(["khach", "vip"]));
    assert!(zaleha_core::api::call("crm.contact_set", &json!({"acc": acc1, "id": cid, "tags": [], "birthday": "99/99"})).is_err());
    let tpl = call("crm.template_save", json!({"acc": acc1, "name": "Sinh nhật", "body": "*Chúc mừng sinh nhật {ten}* {red:🎂}", "attach": []}));
    let tid = tpl["id"].as_str().unwrap().to_string();
    let pv = call("crm.preview", json!({"acc": acc1, "body": tpl["body"], "name": "Trần Thị Bình"}));
    assert_eq!(pv["body"], "Chúc mừng sinh nhật Bình 🎂");
    let job = call("crm.job_save", json!({"acc": acc1, "name": "Chúc SN", "kind": "birthday", "time": "08:00", "templateId": tid, "targets": {"allFriends": true}}));
    assert!(job["nextRun"].as_i64().is_some());
    assert!(zaleha_core::api::call("crm.job_save", &json!({"acc": acc1, "name": "x", "kind": "once", "time": "08:00", "date": "01/01/2020", "templateId": tid, "targets": {"tags": ["vip"]}})).is_err());
    let weekly = call("crm.job_save", json!({"acc": acc1, "name": "Tuần", "kind": "weekly", "time": "09:15", "weekdays": [1, 5], "templateId": tid, "targets": {"tags": ["vip"]}}));
    assert_eq!(weekly["weekdays"], json!([1, 5]));
    assert_eq!(call("crm.job_run", json!({"acc": acc1, "id": weekly["id"]})), json!(1));
    call("crm.settings", json!({"acc": acc1, "intervalSec": 3, "dailyCap": 50}));
    let mut sent = false;
    for _ in 0..40 {
        std::thread::sleep(std::time::Duration::from_millis(500));
        let log = call("crm.log", json!({"acc": acc1}));
        if log["items"].as_array().unwrap().iter().any(|x| x["status"] == 1) {
            sent = true;
            break;
        }
    }
    assert!(sent, "CRM queue item was not sent");
    let bd = call("crm.birthdays", json!({"acc": acc1, "days": 366}));
    assert!(!bd.as_array().unwrap().is_empty());

    // ---------- CRM v3: roster import, birthdays, relay, reports ----------
    let csv = std::env::temp_dir().join("zaleha_import.csv");
    let lnow = chrono::Utc::now() + chrono::Duration::minutes(420);
    let today = lnow.date_naive();
    let tomorrow = today + chrono::Duration::days(1);
    std::fs::write(
        &csv,
        format!(
            "\u{feff}Họ tên;SĐT;Ngày sinh;Nhóm;Ghi chú;Thẻ\nNguyễn Văn An;+84 912 345 678;{};CLB Golf;Handicap 12;#vip #golfer\nTrần B;0987654321;{};HR;;#nhanvien\nLỗi C;12;01/01/1990;Sự kiện;;\n",
            tomorrow.format("%d/%m/1985"),
            today.format("%d/%m/1990")
        ),
    )
    .unwrap();
    let imp = call("crm.import", json!({"acc": acc1, "path": csv.to_string_lossy(), "name": "khach.csv", "match": true}));
    assert_eq!(imp["created"], 2, "{}", imp);
    assert_eq!(imp["problems"].as_array().unwrap().len(), 1);
    let roster = call("crm.people", json!({"acc": acc1, "view": "roster"}));
    let an = roster.as_array().unwrap().iter().find(|p| p["name"] == "Nguyễn Văn An").unwrap().clone();
    assert_eq!(an["phone"], "0912345678");
    assert_eq!(an["segment"], "CLB Golf");
    assert_eq!(an["tags"], json!(["golfer", "vip"]));
    let golf = call("crm.people", json!({"acc": acc1, "tag": "clb golf"}));
    assert_eq!(golf.as_array().unwrap().len(), 1);
    // re-import updates instead of duplicating
    std::fs::write(&csv, "Họ tên,SĐT\nNguyễn Văn An,0912345678\n").unwrap();
    let imp2 = call("crm.import", json!({"acc": acc1, "path": csv.to_string_lossy(), "name": "k.csv"}));
    assert_eq!(imp2["updated"], 1);
    assert_eq!(call("crm.people", json!({"acc": acc1, "view": "roster"})).as_array().unwrap().len(), roster.as_array().unwrap().len());
    // manual entry linked to a friend uid
    let friend = list.iter().find(|c| c["uid"].is_string()).unwrap().clone();
    let man = call("crm.person_save", json!({"acc": acc1, "name": "Khách tay", "phone": "0901000111", "birthday": today.format("%d/%m/1991").to_string(), "uid": friend["uid"], "tags": "#doitac", "segment": "Giải Golf"}));
    assert!(man["id"].as_str().unwrap().starts_with("p_"));
    assert!(zaleha_core::api::call("crm.person_save", &json!({"acc": acc1, "name": "X", "phone": "12"})).is_err());
    // Excel export of acc1, imported into acc2 (restore onto another Zalo account)
    let xl = dir.join("export.xlsx");
    let ex = call("backup.excel", json!({"acc": acc1, "dest": xl.to_string_lossy(), "messages": true, "label": "Test"}));
    assert!(ex["customers"].as_u64().unwrap() >= 3, "{}", ex);
    assert!(ex["messages"].as_u64().unwrap() > 0, "{}", ex);
    let back = call("crm.import", json!({"acc": acc2, "path": xl.to_string_lossy(), "name": "export.xlsx"}));
    assert!(back["created"].as_u64().unwrap() >= 3, "{}", back);
    assert!(back["problems"].as_array().unwrap().is_empty(), "{}", back);
    let r2 = call("crm.people", json!({"acc": acc2, "view": "roster"}));
    assert!(r2.as_array().unwrap().iter().any(|p| p["phone"] == "0912345678" && p["name"] == "Nguyễn Văn An"));
    // birthday batch with approval
    call("crm.bday_cfg_save", json!({"acc": acc1, "enabled": true, "templateId": tid, "time": (lnow - chrono::Duration::minutes(1)).format("%H:%M").to_string(), "leadHours": 48, "mode": "approve"}));
    let batches = call("crm.bday_batches", json!({"acc": acc1}));
    let tb = batches.as_array().unwrap().iter().find(|b| b["day"] == today.format("%Y-%m-%d").to_string()).cloned().expect("today batch");
    assert_eq!(tb["status"], "pending");
    assert!(tb["items"].as_array().unwrap().iter().any(|i| i["name"] == "Khách tay"));
    call("crm.bday_approve", json!({"acc": acc1, "day": tb["day"]}));
    let mut ok = false;
    for _ in 0..60 {
        std::thread::sleep(std::time::Duration::from_millis(500));
        let log = call("crm.log", json!({"acc": acc1}));
        if log["items"].as_array().unwrap().iter().any(|x| x["kind"] == "birthday" && x["status"] == 1) {
            ok = true;
            break;
        }
    }
    assert!(ok, "birthday greeting not sent");
    // same person, same day: refused
    assert!(zaleha_core::api::call("crm.bday_send", &json!({"acc": acc1, "key": man["id"]})).is_err());
    let reports = call("crm.report_log", json!({"acc": acc1}));
    assert!(reports.as_array().unwrap().iter().any(|r| r["text"].as_str().unwrap().contains("sinh nhật")));
    // relay config validation
    assert!(zaleha_core::api::call("crm.relay_cfg_save", &json!({"acc": acc1, "enabled": true})).is_err());
    let rc = call("crm.relay_cfg_save", json!({"acc": acc1, "enabled": true, "groupConv": "g_demo", "autoReply": "offhours", "greeting": "Chào anh/chị, em sẽ phản hồi sớm.", "workStart": "08:00", "workEnd": "17:30", "workDays": [1,2,3,4,5]}));
    assert_eq!(rc["autoReply"], "offhours");
    let _ = call("crm.relay_inbox", json!({"acc": acc1, "filter": "unanswered"}));
    call("crm.relay_cfg_save", json!({"acc": acc1, "enabled": false}));

    // remove acc2 leaves acc1 intact
    call("accounts.remove", json!({"acc": acc2}));
    assert!(!dir.join("accounts").join(&acc2).exists());
    assert!(call("conv.list", json!({"acc": acc1})).as_array().unwrap().len() > 10);
    let l = call("accounts.list", json!({}));
    assert_eq!(l["accounts"].as_array().unwrap().len(), 1);

}
