//! Backup -> move to another phone -> restore, with and without the login session.
use serde_json::{json, Value};

fn call(m: &str, a: Value) -> Value {
    zaleha_core::api::call(m, &a).unwrap_or_else(|e| panic!("{m}: {e}"))
}

fn login(phone: &str, key: &str) -> String {
    let f = call("login.otp_request", json!({"dbKey": key, "phone": phone}));
    let a = call("login.otp_verify", json!({"flow": f["flow"], "phone": phone, "code": "123456"}));
    a["account"]["id"].as_str().unwrap().to_string()
}

fn hits(acc: &str, q: &str) -> usize {
    call("search", json!({"acc": acc, "scope": "acc", "q": q}))["msgs"].as_array().unwrap().len()
}

#[test]
fn backup_restore_roundtrip() {
    let dir = std::env::temp_dir().join(format!("zaleha_bk_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    zaleha_core::api::init(dir.to_str().unwrap(), &"11".repeat(32), "{}").unwrap();
    call("backend.set", json!({"value": "demo"}));
    let acc = login("0901111111", &"22".repeat(32));
    std::thread::sleep(std::time::Duration::from_millis(1200));
    let conv = call("conv.list", json!({"acc": acc}))[0]["id"].as_str().unwrap().to_string();
    call("msg.send", json!({"acc": acc, "conv": conv, "text": "tin cu truoc khi doi may"}));
    let seed = call("dev.seed", json!({"acc": acc, "count": 300}));
    assert_eq!(hits(&acc, "doi may"), 1);

    // 1) full backup with login -> wipe the account -> restore creates it again
    let file = dir.join("full.zlb");
    let r = call("backup.export", json!({"dest": file.to_str().unwrap(), "password": "matkhau123", "login": true}));
    assert_eq!(r["accounts"], 1);
    assert!(zaleha_core::api::call("backup.inspect", &json!({"path": file.to_str().unwrap(), "password": "sai-mat-khau"})).is_err());
    let info = call("backup.inspect", json!({"path": file.to_str().unwrap(), "password": "matkhau123"}));
    assert_eq!(info["accounts"].as_array().unwrap().len(), 1);
    call("accounts.remove", json!({"acc": acc}));
    assert_eq!(call("accounts.list", json!({}))["accounts"].as_array().unwrap().len(), 0);
    let res = call("backup.restore", json!({"path": file.to_str().unwrap(), "password": "matkhau123"}));
    assert_eq!(res["accounts"][0]["status"], "created");
    assert_eq!(res["keys"].as_object().unwrap().len(), 1);
    assert_eq!(hits(&acc, "doi may"), 1);
    let pg = call("msg.page", json!({"acc": acc, "conv": seed["conv"], "limit": 50}));
    assert_eq!(pg.as_array().unwrap().len(), 50);

    // 2) backup without login -> new phone where the user logged in first -> merge
    let file2 = dir.join("nologin.zlb");
    call("backup.export", json!({"dest": file2.to_str().unwrap(), "password": "matkhau123", "login": false}));
    call("accounts.remove", json!({"acc": acc}));
    let acc2 = login("0901111111", &"33".repeat(32));
    assert_eq!(acc2, acc);
    std::thread::sleep(std::time::Duration::from_millis(800));
    assert_eq!(hits(&acc2, "doi may"), 0);
    let res = call("backup.restore", json!({"path": file2.to_str().unwrap(), "password": "matkhau123"}));
    assert_eq!(res["accounts"][0]["status"], "merged");
    assert!(res["accounts"][0]["messages"].as_i64().unwrap() >= 300);
    assert_eq!(hits(&acc2, "doi may"), 1);
    // restoring twice adds nothing
    let res = call("backup.restore", json!({"path": file2.to_str().unwrap(), "password": "matkhau123"}));
    assert_eq!(res["accounts"][0]["messages"], 0);
    let _ = std::fs::remove_dir_all(&dir);
}
