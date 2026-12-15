//! ZaLEHA core library. All business logic lives here; the Android layer only
//! renders state and forwards user input through the JNI functions below.

pub mod account_manager;
pub mod ai;
pub mod auto;
pub mod api;
pub mod backup;
pub mod crm;
pub mod crypto;
pub mod events;
pub mod export_xlsx;
pub mod ext;
pub mod link_preview;
pub mod media;
pub mod ota;
pub mod pro;
pub mod pro2;
pub mod protocol;
pub mod qr;
pub mod session;
pub mod storage;
pub mod text;
pub mod util;

use jni::objects::{JClass, JString};
use jni::sys::{jboolean, jbyteArray, jint, jstring};
use jni::JNIEnv;
use serde_json::{json, Value};
use std::panic::{catch_unwind, AssertUnwindSafe};

fn ok(v: Value) -> String {
    json!({"ok": true, "data": v}).to_string()
}

fn err(e: impl std::fmt::Display) -> String {
    json!({"ok": false, "error": e.to_string()}).to_string()
}

fn jstr(env: &mut JNIEnv, s: &JString) -> String {
    env.get_string(s).map(|x| x.into()).unwrap_or_default()
}

fn out(env: &mut JNIEnv, s: String) -> jstring {
    env.new_string(s).map(|x| x.into_raw()).unwrap_or(std::ptr::null_mut())
}

/// Run a closure, converting errors and panics into an error JSON.
fn guarded(f: impl FnOnce() -> anyhow::Result<Value>) -> String {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(Ok(v)) => ok(v),
        Ok(Err(e)) => err(e),
        Err(_) => err("internal error"),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_leha_zaleha_core_Native_init<'l>(
    mut env: JNIEnv<'l>,
    _c: JClass<'l>,
    data_dir: JString<'l>,
    master_key: JString<'l>,
    keys_json: JString<'l>,
) -> jstring {
    let (d, k, keys) = (jstr(&mut env, &data_dir), jstr(&mut env, &master_key), jstr(&mut env, &keys_json));
    let r = guarded(|| api::init(&d, &k, &keys));
    out(&mut env, r)
}

#[no_mangle]
pub extern "system" fn Java_com_leha_zaleha_core_Native_call<'l>(
    mut env: JNIEnv<'l>,
    _c: JClass<'l>,
    method: JString<'l>,
    args: JString<'l>,
) -> jstring {
    let (m, a) = (jstr(&mut env, &method), jstr(&mut env, &args));
    let r = guarded(|| {
        let v: Value = serde_json::from_str(&a).unwrap_or(Value::Null);
        api::call(&m, &v)
    });
    out(&mut env, r)
}

#[no_mangle]
pub extern "system" fn Java_com_leha_zaleha_core_Native_nextEvent<'l>(mut env: JNIEnv<'l>, _c: JClass<'l>, timeout_ms: jint) -> jstring {
    match events::next(timeout_ms.max(0) as u64) {
        Some(e) => out(&mut env, e),
        None => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_leha_zaleha_core_Native_mediaBytes<'l>(
    mut env: JNIEnv<'l>,
    _c: JClass<'l>,
    acc: JString<'l>,
    id: JString<'l>,
    thumb: jboolean,
) -> jbyteArray {
    let (a, i) = (jstr(&mut env, &acc), jstr(&mut env, &id));
    let bytes = catch_unwind(AssertUnwindSafe(|| -> anyhow::Result<Vec<u8>> {
        let core = api::core()?;
        let s = core.session(&a)?;
        if i.starts_with("https://") {
            // Avatar URL: encrypted small-image cache.
            return core.rt.block_on(media::avatar(&s.db, &i));
        }
        let _ = core.rt.block_on(media::fetch_remote(&s.db, &i, thumb != 0));
        media::read(&s.db, &i, thumb != 0)
    }));
    match bytes {
        Ok(Ok(b)) => env.byte_array_from_slice(&b).map(|x| x.into_raw()).unwrap_or(std::ptr::null_mut()),
        _ => std::ptr::null_mut(),
    }
}
