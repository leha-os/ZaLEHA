//! Host for Zalo's "libzproto" WebAssembly module (wasm-bindgen output), which encrypts the
//! "sync messages from the phone" payloads. Nothing from Zalo is bundled: the module is
//! downloaded from chat.zalo.me at runtime (see `locate`) and run with the `wasmi` interpreter.
//!
//! The wasm-bindgen glue keeps JS values in an index table; this file emulates the handful
//! of JS objects the module touches (Uint8Array views, `crypto.getRandomValues`, Object/Array,
//! Error) with the exact same index bookkeeping.

use anyhow::{anyhow, Result};
use parking_lot::Mutex;
use rand::RngCore;
use std::sync::Arc;
use wasmi::{Caller, Engine, Func, Instance, Linker, Memory, Module, Store, Val};

#[derive(Clone)]
enum J {
    Undef,
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Object(Arc<Mutex<Vec<(J, J)>>>),
    Array(Arc<Mutex<Vec<J>>>),
    Error(String),
    Global,
    Crypto,
    Memory,
    Buffer,
    /// Uint8Array backed by JS-side storage.
    Bytes { buf: Arc<Mutex<Vec<u8>>>, off: usize, len: usize },
    /// Uint8Array viewing wasm linear memory.
    MemView { off: usize, len: usize },
    /// `new Function("return this")`
    ReturnThis,
}

struct Host {
    heap: Vec<J>,
    free: Vec<usize>,
    panic: String,
    memory: Option<Memory>,
    malloc: Option<Func>,
    store_exn: Option<Func>,
}

const RESERVED: usize = 132;

impl Host {
    fn new() -> Self {
        let mut heap = vec![J::Undef; 128];
        heap.extend([J::Undef, J::Null, J::Bool(true), J::Bool(false)]);
        Host { heap, free: Vec::new(), panic: String::new(), memory: None, malloc: None, store_exn: None }
    }
    fn add(&mut self, v: J) -> i32 {
        if let Some(i) = self.free.pop() {
            self.heap[i] = v;
            i as i32
        } else {
            self.heap.push(v);
            (self.heap.len() - 1) as i32
        }
    }
    fn get(&self, i: i32) -> J {
        self.heap.get(i as usize).cloned().unwrap_or(J::Undef)
    }
    fn take(&mut self, i: i32) -> J {
        let i = i as usize;
        let v = self.heap.get(i).cloned().unwrap_or(J::Undef);
        if i >= RESERVED && i < self.heap.len() {
            self.heap[i] = J::Undef;
            self.free.push(i);
        }
        v
    }
}

fn mem_of(c: &Caller<'_, Host>) -> Memory {
    c.data().memory.expect("memory")
}

fn read_bytes(c: &Caller<'_, Host>, ptr: i32, len: i32) -> Vec<u8> {
    let m = mem_of(c);
    let d = m.data(c);
    let (p, l) = (ptr as u32 as usize, len as u32 as usize);
    d.get(p..p + l).map(|s| s.to_vec()).unwrap_or_default()
}

fn read_str(c: &Caller<'_, Host>, ptr: i32, len: i32) -> String {
    String::from_utf8_lossy(&read_bytes(c, ptr, len)).into_owned()
}

/// Contents of a Uint8Array-like value.
fn bytes_of(c: &Caller<'_, Host>, v: &J) -> Vec<u8> {
    match v {
        J::Bytes { buf, off, len } => buf.lock()[*off..*off + *len].to_vec(),
        J::MemView { off, len } => {
            let d = mem_of(c).data(c);
            d.get(*off..*off + *len).map(|s| s.to_vec()).unwrap_or_default()
        }
        J::Buffer => mem_of(c).data(c).to_vec(),
        J::Array(a) => a.lock().iter().map(|x| if let J::Num(n) = x { *n as u8 } else { 0 }).collect(),
        _ => Vec::new(),
    }
}

/// Write into a Uint8Array-like value at `at`.
fn write_into(c: &mut Caller<'_, Host>, v: &J, at: usize, src: &[u8]) {
    match v {
        J::Bytes { buf, off, len } => {
            let mut b = buf.lock();
            let n = src.len().min(len.saturating_sub(at));
            b[off + at..off + at + n].copy_from_slice(&src[..n]);
        }
        J::MemView { off, len } => {
            let n = src.len().min(len.saturating_sub(at));
            let m = mem_of(c);
            let d = m.data_mut(c);
            if let Some(dst) = d.get_mut(off + at..off + at + n) {
                dst.copy_from_slice(&src[..n]);
            }
        }
        _ => {}
    }
}

fn len_of(v: &J) -> usize {
    match v {
        J::Bytes { len, .. } | J::MemView { len, .. } => *len,
        _ => 0,
    }
}

fn is_object(v: &J) -> bool {
    !matches!(v, J::Undef | J::Null | J::Bool(_) | J::Num(_) | J::Str(_) | J::ReturnThis)
}

/// Allocate `data` in wasm memory with the module's malloc (used for strings handed back).
fn pass_bytes(c: &mut Caller<'_, Host>, data: &[u8]) -> Result<i32, wasmi::Error> {
    let malloc = c.data().malloc.ok_or_else(|| wasmi::Error::new("malloc missing"))?;
    let mut out = [Val::I32(0)];
    malloc.call(&mut *c, &[Val::I32(data.len() as i32), Val::I32(1)], &mut out)?;
    let ptr = out[0].i32().unwrap_or(0);
    let m = mem_of(c);
    m.write(&mut *c, ptr as u32 as usize, data).map_err(|e| wasmi::Error::new(e.to_string()))?;
    Ok(ptr)
}

/// Report a thrown JS exception to the module (wasm-bindgen `handleError`).
fn throw_into(c: &mut Caller<'_, Host>, msg: &str) -> Result<(), wasmi::Error> {
    let idx = c.data_mut().add(J::Error(msg.to_string()));
    if let Some(f) = c.data().store_exn {
        f.call(&mut *c, &[Val::I32(idx)], &mut [])?;
    }
    Ok(())
}

fn linker(engine: &Engine, module: &Module) -> Result<Linker<Host>> {
    let mut l = Linker::<Host>::new(engine);
    // Bind each import by its name without the wasm-bindgen hash suffix.
    for imp in module.imports() {
        let full = imp.name().to_string();
        let base = match full.rfind('_') {
            Some(i) if full.len() - i == 17 && full[i + 1..].chars().all(|c| c.is_ascii_hexdigit()) => full[..i].to_string(),
            _ => full.clone(),
        };
        let m = imp.module().to_string();
        macro_rules! w {
            ($f:expr) => {{
                l.func_wrap(&m, &full, $f).map_err(|e| anyhow!("link {full}: {e}"))?;
            }};
        }
        match base.as_str() {
            "__wbindgen_object_drop_ref" => w!(|mut c: Caller<'_, Host>, a: i32| { c.data_mut().take(a); }),
            "__wbindgen_object_clone_ref" => w!(|mut c: Caller<'_, Host>, a: i32| -> i32 { let v = c.data().get(a); c.data_mut().add(v) }),
            "__wbindgen_string_new" => w!(|mut c: Caller<'_, Host>, p: i32, n: i32| -> i32 { let s = read_str(&c, p, n); c.data_mut().add(J::Str(s)) }),
            "__wbindgen_number_new" => w!(|mut c: Caller<'_, Host>, x: f64| -> i32 { c.data_mut().add(J::Num(x)) }),
            "__wbindgen_memory" => w!(|mut c: Caller<'_, Host>| -> i32 { c.data_mut().add(J::Memory) }),
            "__wbindgen_is_object" => w!(|c: Caller<'_, Host>, a: i32| -> i32 { is_object(&c.data().get(a)) as i32 }),
            "__wbindgen_is_string" => w!(|c: Caller<'_, Host>, a: i32| -> i32 { matches!(c.data().get(a), J::Str(_)) as i32 }),
            "__wbindgen_is_function" => w!(|c: Caller<'_, Host>, a: i32| -> i32 { matches!(c.data().get(a), J::ReturnThis) as i32 }),
            "__wbindgen_is_undefined" => w!(|c: Caller<'_, Host>, a: i32| -> i32 { matches!(c.data().get(a), J::Undef) as i32 }),
            "__wbindgen_throw" => w!(|c: Caller<'_, Host>, p: i32, n: i32| -> Result<(), wasmi::Error> { Err(wasmi::Error::new(read_str(&c, p, n))) }),
            "__wbg_new" => {
                // Several `new` imports differ only by hash: dispatch on the signature.
                let ty = imp.ty().func().cloned();
                let nparams = ty.as_ref().map(|t| t.params().len()).unwrap_or(0);
                if nparams == 1 {
                    // new Uint8Array(x)
                    w!(|mut c: Caller<'_, Host>, a: i32| -> i32 {
                        let v = c.data().get(a);
                        let nv = match &v {
                            J::Buffer => J::MemView { off: 0, len: mem_of(&c).data(&c).len() },
                            other => {
                                let b = bytes_of(&c, other);
                                let len = b.len();
                                J::Bytes { buf: Arc::new(Mutex::new(b)), off: 0, len }
                            }
                        };
                        c.data_mut().add(nv)
                    })
                } else {
                    match full.as_str() {
                        n if n.starts_with("__wbg_new_78feb") => w!(|mut c: Caller<'_, Host>| -> i32 { c.data_mut().add(J::Array(Arc::new(Mutex::new(Vec::new())))) }),
                        n if n.starts_with("__wbg_new_8a6f") => w!(|mut c: Caller<'_, Host>| -> i32 { c.data_mut().add(J::Error(String::new())) }),
                        _ => w!(|mut c: Caller<'_, Host>| -> i32 { c.data_mut().add(J::Object(Arc::new(Mutex::new(Vec::new())))) }),
                    }
                }
            }
            "__wbg_push" => w!(|c: Caller<'_, Host>, a: i32, b: i32| -> i32 {
                let v = c.data().get(b);
                if let J::Array(arr) = c.data().get(a) { let mut g = arr.lock(); g.push(v); g.len() as i32 } else { 0 }
            }),
            "__wbg_set" => {
                let ty = imp.ty().func().cloned();
                let _ = ty;
                if full.starts_with("__wbg_set_65595") {
                    // typedArray.set(src, offset)
                    w!(|mut c: Caller<'_, Host>, a: i32, b: i32, off: i32| {
                        let (dst, src) = (c.data().get(a), c.data().get(b));
                        let data = bytes_of(&c, &src);
                        write_into(&mut c, &dst, off as u32 as usize, &data);
                    })
                } else {
                    // obj[key] = value (both taken)
                    w!(|mut c: Caller<'_, Host>, a: i32, b: i32, v: i32| {
                        let o = c.data().get(a);
                        let k = c.data_mut().take(b);
                        let val = c.data_mut().take(v);
                        if let J::Object(m) = o { m.lock().push((k, val)); }
                    })
                }
            }
            "__wbg_buffer" => w!(|mut c: Caller<'_, Host>, _a: i32| -> i32 { c.data_mut().add(J::Buffer) }),
            "__wbg_newwithbyteoffsetandlength" => w!(|mut c: Caller<'_, Host>, a: i32, off: i32, len: i32| -> i32 {
                let v = match c.data().get(a) {
                    J::Bytes { buf, off: o, .. } => J::Bytes { buf, off: o + off as u32 as usize, len: len as u32 as usize },
                    _ => J::MemView { off: off as u32 as usize, len: len as u32 as usize },
                };
                c.data_mut().add(v)
            }),
            "__wbg_newwithlength" => w!(|mut c: Caller<'_, Host>, n: i32| -> i32 {
                let n = n as u32 as usize;
                c.data_mut().add(J::Bytes { buf: Arc::new(Mutex::new(vec![0; n])), off: 0, len: n })
            }),
            "__wbg_subarray" => w!(|mut c: Caller<'_, Host>, a: i32, s: i32, e: i32| -> i32 {
                let (s, e) = (s as u32 as usize, e as u32 as usize);
                let v = match c.data().get(a) {
                    J::Bytes { buf, off, len } => { let e = e.min(len); J::Bytes { buf, off: off + s.min(e), len: e - s.min(e) } }
                    J::MemView { off, len } => { let e = e.min(len); J::MemView { off: off + s.min(e), len: e - s.min(e) } }
                    _ => J::Undef,
                };
                c.data_mut().add(v)
            }),
            "__wbg_crypto" => w!(|mut c: Caller<'_, Host>, a: i32| -> i32 {
                let v = if matches!(c.data().get(a), J::Global) { J::Crypto } else { J::Undef };
                c.data_mut().add(v)
            }),
            "__wbg_msCrypto" | "__wbg_process" | "__wbg_versions" | "__wbg_node" => w!(|mut c: Caller<'_, Host>, _a: i32| -> i32 { c.data_mut().add(J::Undef) }),
            "__wbg_require" => w!(|mut c: Caller<'_, Host>| -> Result<i32, wasmi::Error> { throw_into(&mut c, "require is not available")?; Ok(0) }),
            "__wbg_getRandomValues" | "__wbg_randomFillSync" => w!(|mut c: Caller<'_, Host>, _a: i32, b: i32| {
                let t = c.data().get(b);
                let mut r = vec![0u8; len_of(&t)];
                rand::rngs::OsRng.fill_bytes(&mut r);
                write_into(&mut c, &t, 0, &r);
            }),
            "__wbg_newnoargs" => w!(|mut c: Caller<'_, Host>, _p: i32, _n: i32| -> i32 { c.data_mut().add(J::ReturnThis) }),
            "__wbg_call" => {
                let nparams = imp.ty().func().map(|t| t.params().len()).unwrap_or(0);
                if nparams == 2 {
                    w!(|mut c: Caller<'_, Host>, f: i32, _this: i32| -> Result<i32, wasmi::Error> {
                        if matches!(c.data().get(f), J::ReturnThis) { Ok(c.data_mut().add(J::Global)) } else { throw_into(&mut c, "not a function")?; Ok(0) }
                    })
                } else {
                    w!(|mut c: Caller<'_, Host>, _f: i32, _this: i32, _a: i32| -> Result<i32, wasmi::Error> { throw_into(&mut c, "call not supported")?; Ok(0) })
                }
            }
            "__wbg_apply" => w!(|mut c: Caller<'_, Host>, _f: i32, _this: i32, _a: i32| -> Result<i32, wasmi::Error> { throw_into(&mut c, "apply not supported")?; Ok(0) }),
            "__wbg_static_accessor_GLOBAL_THIS" => w!(|mut c: Caller<'_, Host>| -> i32 { c.data_mut().add(J::Global) }),
            "__wbg_static_accessor_GLOBAL" | "__wbg_static_accessor_SELF" | "__wbg_static_accessor_WINDOW" => w!(|_c: Caller<'_, Host>| -> i32 { 0 }),
            "__wbg_error" => w!(|mut c: Caller<'_, Host>, p: i32, n: i32| { let s = read_str(&c, p, n); c.data_mut().panic = s; }),
            "__wbg_stack" => w!(|mut c: Caller<'_, Host>, ret: i32, a: i32| -> Result<(), wasmi::Error> {
                let s = match c.data().get(a) { J::Error(m) => m, _ => String::new() };
                let ptr = pass_bytes(&mut c, s.as_bytes())?;
                let m = mem_of(&c);
                let mut buf = [0u8; 8];
                buf[..4].copy_from_slice(&ptr.to_le_bytes());
                buf[4..].copy_from_slice(&(s.len() as i32).to_le_bytes());
                m.write(&mut c, ret as u32 as usize, &buf).map_err(|e| wasmi::Error::new(e.to_string()))
            }),
            other => return Err(anyhow!("libzproto: import không hỗ trợ {m}.{other} — Zalo đã đổi phiên bản đồng bộ")),
        }
    }
    Ok(l)
}

pub struct KeyPair {
    pub public: Vec<u8>,
    pub private: Vec<u8>,
}

pub struct Metadata {
    pub plaintext: Vec<u8>,
    pub session_record: Vec<u8>,
}

/// An instantiated libzproto module.
pub struct ZProto {
    store: Store<Host>,
    inst: Instance,
}

impl ZProto {
    pub fn new(wasm: &[u8]) -> Result<Self> {
        let engine = Engine::default();
        let module = Module::new(&engine, wasm).map_err(|e| anyhow!("libzproto: {e}"))?;
        let l = linker(&engine, &module)?;
        let mut store = Store::new(&engine, Host::new());
        let inst = l.instantiate(&mut store, &module).map_err(|e| anyhow!("libzproto: {e}"))?.start(&mut store).map_err(|e| anyhow!("libzproto: {e}"))?;
        let memory = inst.get_memory(&store, "memory").ok_or_else(|| anyhow!("libzproto: no memory"))?;
        let malloc = inst.get_func(&store, "__wbindgen_export_2");
        let exn = inst.get_func(&store, "__wbindgen_export_0");
        for name in ["__wbindgen_add_to_stack_pointer", "zprotoEd25519GenerateKeyPair", "zprotoSync2DecryptMetadata", "zprotoSync2DecryptMessage"] {
            if inst.get_func(&store, name).is_none() {
                return Err(anyhow!("libzproto: thiếu hàm {name}"));
            }
        }
        let h = store.data_mut();
        h.memory = Some(memory);
        h.malloc = malloc;
        h.store_exn = exn;
        Ok(ZProto { store, inst })
    }

    fn func(&self, name: &str) -> Result<Func> {
        self.inst.get_func(&self.store, name).ok_or_else(|| anyhow!("libzproto: thiếu hàm {name}"))
    }

    fn call(&mut self, name: &str, args: &[i32]) -> Result<Option<i32>> {
        let f = self.func(name)?;
        let ty = f.ty(&self.store);
        let params: Vec<Val> = args.iter().map(|a| Val::I32(*a)).collect();
        let mut out = vec![Val::I32(0); ty.results().len()];
        f.call(&mut self.store, &params, &mut out).map_err(|e| {
            let p = std::mem::take(&mut self.store.data_mut().panic);
            anyhow!("libzproto lỗi: {}", if p.is_empty() { e.to_string() } else { p })
        })?;
        Ok(out.first().and_then(|v| v.i32()))
    }

    fn mem(&self) -> Memory {
        self.store.data().memory.expect("memory")
    }

    fn pass(&mut self, data: &[u8]) -> Result<(i32, i32)> {
        let ptr = self.call("__wbindgen_export_2", &[data.len() as i32, 1])?.unwrap_or(0);
        let m = self.mem();
        m.write(&mut self.store, ptr as u32 as usize, data).map_err(|e| anyhow!("libzproto mem: {e}"))?;
        Ok((ptr, data.len() as i32))
    }

    fn read_i32(&self, at: i32) -> i32 {
        let mut b = [0u8; 4];
        let _ = self.mem().read(&self.store, at as u32 as usize, &mut b);
        i32::from_le_bytes(b)
    }

    /// Call an export returning `Result<ptr, JsValue>` through the stack return area.
    fn call_ptr(&mut self, name: &str, build: impl FnOnce(&mut Self) -> Result<Vec<i32>>) -> Result<i32> {
        let ret = self.call("__wbindgen_add_to_stack_pointer", &[-16])?.unwrap_or(0);
        let res = (|| {
            let mut args = vec![ret];
            args.extend(build(self)?);
            self.call(name, &args)?;
            let (val, err, is_err) = (self.read_i32(ret), self.read_i32(ret + 4), self.read_i32(ret + 8));
            if is_err != 0 {
                let msg = match self.store.data_mut().take(err) {
                    J::Error(m) | J::Str(m) => m,
                    _ => "unknown".into(),
                };
                return Err(anyhow!("libzproto lỗi: {msg}"));
            }
            Ok(val)
        })();
        let _ = self.call("__wbindgen_add_to_stack_pointer", &[16]);
        res
    }

    fn take_bytes(&mut self, getter: &str, ptr: i32) -> Result<Vec<u8>> {
        let idx = self.call(getter, &[ptr])?.unwrap_or(0);
        let v = self.store.data_mut().take(idx);
        Ok(match v {
            J::Bytes { buf, off, len } => buf.lock()[off..off + len].to_vec(),
            J::MemView { off, len } => self.mem().data(&self.store).get(off..off + len).map(|s| s.to_vec()).unwrap_or_default(),
            _ => Vec::new(),
        })
    }

    pub fn generate_keypair(&mut self) -> Result<KeyPair> {
        let p = self.call_ptr("zprotoEd25519GenerateKeyPair", |_| Ok(vec![]))?;
        let public = self.take_bytes("zprotoed25519keypair_publicKey", p)?;
        let private = self.take_bytes("zprotoed25519keypair_privateKey", p)?;
        let _ = self.call("__wbg_zprotoed25519keypair_free", &[p, 0]);
        Ok(KeyPair { public, private })
    }

    pub fn decrypt_metadata(&mut self, ct: &[u8], ik: &KeyPair, ek_private: &[u8]) -> Result<Metadata> {
        let p = self.call_ptr("zprotoSync2DecryptMetadata", |z| {
            let a = z.pass(ct)?;
            let b = z.pass(&ik.public)?;
            let c = z.pass(&ik.private)?;
            let d = z.pass(ek_private)?;
            Ok(vec![a.0, a.1, b.0, b.1, c.0, c.1, d.0, d.1, 0, 0])
        })?;
        let plaintext = self.take_bytes("zprotosyncmetadatadecrypted_plaintext", p)?;
        let session_record = self.take_bytes("zprotosyncmetadatadecrypted_sessionRecord", p)?;
        let _ = self.call("__wbg_zprotosyncmetadatadecrypted_free", &[p, 0]);
        Ok(Metadata { plaintext, session_record })
    }

    pub fn decrypt_message(&mut self, ct: &[u8], session_record: &[u8]) -> Result<Vec<u8>> {
        let p = self.call_ptr("zprotoSync2DecryptMessage", |z| {
            let a = z.pass(ct)?;
            let b = z.pass(session_record)?;
            Ok(vec![a.0, a.1, b.0, b.1])
        })?;
        let pt = self.take_bytes("zprotosyncmessagedecrypted_plaintext", p)?;
        let _ = self.call("__wbg_zprotosyncmessagedecrypted_free", &[p, 0]);
        Ok(pt)
    }

    /// Phone side of the protocol (test only): encrypt metadata for a receiver.
    #[cfg(test)]
    pub fn create_metadata(&mut self, args: [&[u8]; 5]) -> Result<(Vec<u8>, Vec<u8>)> {
        let p = self.call_ptr("zprotoSync2CreateMetadataCipher", |z| {
            let mut v = Vec::new();
            for a in args {
                let (p, l) = z.pass(a)?;
                v.push(p);
                v.push(l);
            }
            v.extend([0, 0]);
            Ok(v)
        })?;
        let ct = self.take_bytes("zprotosyncmetadataencrypted_ciphertext", p)?;
        let rec = self.take_bytes("zprotosyncmetadataencrypted_sessionRecord", p)?;
        Ok((ct, rec))
    }

    #[cfg(test)]
    pub fn encrypt_message(&mut self, pt: &[u8], rec: &[u8]) -> Result<Vec<u8>> {
        let p = self.call_ptr("zprotoSync2EncryptMessage", |z| {
            let a = z.pass(pt)?;
            let b = z.pass(rec)?;
            Ok(vec![a.0, a.1, b.0, b.1])
        })?;
        self.take_bytes("zprotosyncmessageencrypted_ciphertext", p)
    }
}
