//! 为仓储测试提供同一真实SQLite连接及同步C资源回调。 / Provide the same real SQLite connection and synchronous C resource callback for warehousing testing.

#![allow(unsafe_code)]
use super::store::error;
use super::store::sqlite::Connection;
use super::store::sqlite::Database;
use super::store::sqlite::Row;
use super::store::sqlite::Value;
use super::error::ContractErrorCode;
use super::error::ContractResult;
use std::ffi::c_char;
use std::ffi::c_int;
use std::ffi::c_void;
use std::ffi::CString;
use std::ptr;
use std::sync::Arc;
use std::sync::Mutex;

#[link(name = "sqlite3")]
unsafe extern "C" {
    fn sqlite3_open(name: *const c_char, out: *mut *mut c_void) -> c_int;
    fn sqlite3_close(db: *mut c_void) -> c_int;
    fn sqlite3_set_authorizer(db:*mut c_void,callback:Option<unsafe extern "C" fn(*mut c_void,c_int,*const c_char,*const c_char,*const c_char,*const c_char)->c_int>,context:*mut c_void)->c_int;
    fn sqlite3_prepare_v2(
        db: *mut c_void,
        sql: *const c_char,
        len: c_int,
        out: *mut *mut c_void,
        tail: *mut *const c_char,
    ) -> c_int;
    fn sqlite3_finalize(stmt: *mut c_void) -> c_int;
    fn sqlite3_bind_null(stmt: *mut c_void, i: c_int) -> c_int;
    fn sqlite3_bind_int64(stmt: *mut c_void, i: c_int, v: i64) -> c_int;
    fn sqlite3_bind_text(
        stmt: *mut c_void,
        i: c_int,
        p: *const c_char,
        n: c_int,
        d: Option<unsafe extern "C" fn(*mut c_void)>,
    ) -> c_int;
    fn sqlite3_bind_blob(
        stmt: *mut c_void,
        i: c_int,
        p: *const c_void,
        n: c_int,
        d: Option<unsafe extern "C" fn(*mut c_void)>,
    ) -> c_int;
    fn sqlite3_step(stmt: *mut c_void) -> c_int;
    fn sqlite3_column_count(stmt: *mut c_void) -> c_int;
    fn sqlite3_column_type(stmt: *mut c_void, i: c_int) -> c_int;
    fn sqlite3_column_int64(stmt: *mut c_void, i: c_int) -> i64;
    fn sqlite3_column_blob(stmt: *mut c_void, i: c_int) -> *const u8;
    fn sqlite3_column_bytes(stmt: *mut c_void, i: c_int) -> c_int;
    fn sqlite3_changes64(db: *mut c_void) -> i64;
    fn sqlite3_busy_timeout(db: *mut c_void, ms: c_int) -> c_int;
    fn sqlite3_get_autocommit(db: *mut c_void) -> c_int;
}
fn failure() -> super::error::ContractError {
    error(ContractErrorCode::Storage, "test SQLite failed")
}
// 仅记录SQLite状态码和闭集阶段，不输出SQL正文、绑定值或秘密材料。 / Only record the SQLite status code and closed set stage, and do not output SQL body, binding value or secret material.
fn sql_failure(code: i32, sql: &str) -> super::error::ContractError {
    let phase = if sql == "PRAGMA journal_mode=WAL" { "wal" }
        else if sql.starts_with("PRAGMA auto_vacuum") { "vacuum" }
        else if sql == "BEGIN IMMEDIATE" { "begin" }
        else { "statement" };
    super::error::ContractError::new(ContractErrorCode::Storage, format!("test SQLite {phase} failed: {code}"))
}
struct Statement(*mut c_void);
impl Drop for Statement {
    fn drop(&mut self) {
        unsafe {
            sqlite3_finalize(self.0);
        }
    }
}
pub struct Sqlite {
    db: *mut c_void,
    persistent: bool,
    pub commit_error: bool,
    pub commit_landed: bool,
}

/// 同一真实SQLite夹具直接提供公开C资源表；不复制钱包、历史或链记录实现。 / The same real SQLite fixtures directly provides public C resource tables; does not copy wallets, history or chain records.
pub struct Resource {
    db: Db,
    current: std::cell::Cell<*mut Sqlite>,
}
// run持有原连接互斥锁，所有机械回调仅在同一同步job内借用current。 / Run holds the original connection mutual exclusion lock, and all mechanical callbacks only borrow current in the same synchronous job.
unsafe impl Send for Resource {}
unsafe impl Sync for Resource {}
impl Resource {
    pub fn new() -> Self {
        Self {
            db: Db::open(),
            current: std::cell::Cell::new(ptr::null_mut()),
        }
    }
    pub fn config(&self) -> super::abi::value::CitizenSdkStoreV1 {
        super::abi::value::CitizenSdkStoreV1 {
            struct_size: std::mem::size_of::<super::abi::value::CitizenSdkStoreV1>() as u32,
            abi_version: super::abi::value::CITIZENSDK_ABI_VERSION,
            context: (self as *const Self).cast_mut().cast(),
            run: Some(resource_run),
            execute: Some(resource_execute),
            query: Some(resource_query),
            begin: Some(resource_begin),
            end: Some(resource_end),
            wal: Some(resource_wal),
        }
    }
}
unsafe fn resource_values(raw: *const super::abi::value::CitizenSdkSqlValue, count: u64) -> Vec<Value> {
    let values = if count == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(raw, count as usize) }
    };
    values
        .iter()
        .map(|v| {
            let bytes = if v.bytes.len == 0 {
                &[]
            } else {
                unsafe { std::slice::from_raw_parts(v.bytes.data, v.bytes.len as usize) }
            };
            match v.kind {
                0 => Value::Null,
                1 => Value::Integer(v.integer),
                2 => Value::Text(std::str::from_utf8(bytes).unwrap().to_owned()),
                3 => Value::Blob(bytes.to_vec()),
                _ => panic!("SQL资源参数类型无效"),
            }
        })
        .collect()
}
unsafe fn resource_sql<'a>(view: super::abi::value::CitizenSdkBytesView) -> &'a str {
    std::str::from_utf8(unsafe { std::slice::from_raw_parts(view.data, view.len as usize) })
        .unwrap()
}
unsafe extern "C" fn resource_run(
    context: *mut c_void,
    job: unsafe extern "C" fn(*mut c_void) -> i32,
    argument: *mut c_void,
) -> i32 {
    let resource = unsafe { &*context.cast::<Resource>() };
    let mut guard = resource.db.0.lock().unwrap();
    assert!(resource.current.get().is_null());
    resource.current.set(&mut *guard);
    let result = unsafe { job(argument) };
    resource.current.set(ptr::null_mut());
    result
}
unsafe extern "C" fn resource_execute(
    context: *mut c_void,
    sql: super::abi::value::CitizenSdkBytesView,
    values: *const super::abi::value::CitizenSdkSqlValue,
    count: u64,
    changed: *mut u64,
) -> i32 {
    let resource = unsafe { &*context.cast::<Resource>() };
    match unsafe { &mut *resource.current.get() }.execute(unsafe { resource_sql(sql) }, &unsafe {
        resource_values(values, count)
    }) {
        Ok(value) => {
            unsafe { *changed = value };
            0
        }
        Err(_) => 14,
    }
}
unsafe extern "C" fn resource_query(
    context: *mut c_void,
    sql: super::abi::value::CitizenSdkBytesView,
    values: *const super::abi::value::CitizenSdkSqlValue,
    count: u64,
    rows: u64,
    bytes: u64,
    receive: unsafe extern "C" fn(*mut c_void, *const super::abi::value::CitizenSdkSqlValue, u64) -> i32,
    receiver: *mut c_void,
) -> i32 {
    let resource = unsafe { &*context.cast::<Resource>() };
    let result = unsafe { &mut *resource.current.get() }.scan(
        unsafe { resource_sql(sql) },
        &unsafe { resource_values(values, count) },
        rows as usize,
        bytes as usize,
        &mut |row| {
            let values: Vec<_> = row
                .0
                .iter()
                .map(|v| {
                    let (kind, integer, data, len) = match v {
                        Value::Null => (0, 0, ptr::null(), 0),
                        Value::Integer(n) => (1, *n, ptr::null(), 0),
                        Value::Text(s) => (2, 0, s.as_ptr(), s.len()),
                        Value::Blob(b) => (3, 0, b.as_ptr(), b.len()),
                    };
                    super::abi::value::CitizenSdkSqlValue {
                        kind,
                        reserved: 0,
                        integer,
                        bytes: super::abi::value::CitizenSdkBytesView {
                            data,
                            len: len as u64,
                        },
                    }
                })
                .collect();
            match unsafe { receive(receiver, values.as_ptr(), values.len() as u64) } {
                0 => Ok(false),
                22 => Ok(true),
                _ => Err(failure()),
            }
        },
    );
    if result.is_ok() {
        0
    } else {
        14
    }
}
unsafe extern "C" fn resource_begin(context: *mut c_void) -> i32 {
    let resource = unsafe { &*context.cast::<Resource>() };
    if unsafe { &mut *resource.current.get() }.begin().is_ok() {
        0
    } else {
        14
    }
}
unsafe extern "C" fn resource_end(context: *mut c_void, commit: u8) -> i32 {
    let resource = unsafe { &*context.cast::<Resource>() };
    if unsafe { &mut *resource.current.get() }
        .end(commit == 1)
        .is_ok()
    {
        0
    } else {
        14
    }
}
unsafe extern "C" fn resource_wal(context: *mut c_void) -> i32 {
    let resource = unsafe { &*context.cast::<Resource>() };
    if unsafe { &mut *resource.current.get() }.wal().is_ok() {
        0
    } else {
        14
    }
}
// 每个连接只在Database的互斥锁内借用，SQLite不会跨线程并发调用。 / Each connection is only borrowed within the mutual exclusion lock of Database, and SQLite will not call simultaneously across threads.
unsafe impl Send for Sqlite {}
impl Drop for Sqlite {
    fn drop(&mut self) {
        unsafe {
            sqlite3_close(self.db);
        }
    }
}
unsafe extern "C" fn ignore_wal_pragma(_: *mut c_void,action:c_int,name:*const c_char,_:*const c_char,_:*const c_char,_:*const c_char)->c_int {
    if action==19 && !name.is_null() && unsafe { std::ffi::CStr::from_ptr(name) }.to_bytes()==b"journal_mode" {2} else {0}
}
impl Sqlite {
    pub fn ignore_wal_result(&mut self,enabled:bool) {
        assert_eq!(unsafe { sqlite3_set_authorizer(self.db,if enabled {Some(ignore_wal_pragma)} else {None},ptr::null_mut()) },0);
    }
    fn prepare(&self, sql: &str, values: &[Value]) -> ContractResult<Statement> {
        let sql = CString::new(sql).map_err(|_| failure())?;
        let mut raw = ptr::null_mut();
        let code = unsafe { sqlite3_prepare_v2(self.db, sql.as_ptr(), -1, &mut raw, ptr::null_mut()) };
        if code != 0 {
            return Err(sql_failure(code, sql.to_str().unwrap_or_default()));
        }
        let stmt = Statement(raw);
        for (i, value) in values.iter().enumerate() {
            let i = i as c_int + 1;
            let code = unsafe {
                match value {
                    Value::Null => sqlite3_bind_null(raw, i),
                    Value::Integer(n) => sqlite3_bind_int64(raw, i, *n),
                    Value::Text(s) => {
                        sqlite3_bind_text(raw, i, s.as_ptr().cast(), s.len() as c_int, None)
                    }
                    Value::Blob(b) => {
                        sqlite3_bind_blob(raw, i, b.as_ptr().cast(), b.len() as c_int, None)
                    }
                }
            };
            if code != 0 {
                return Err(failure());
            }
        }
        Ok(stmt)
    }
}
impl Connection for Sqlite {
    fn execute(&mut self, sql: &str, values: &[Value]) -> ContractResult<u64> {
        let stmt = self.prepare(sql, values)?;
        loop {
            match unsafe { sqlite3_step(stmt.0) } {
                100 => {}
                101 => break,
                code => return Err(sql_failure(code, sql)),
            }
        }
        Ok(unsafe { sqlite3_changes64(self.db) } as u64)
    }
    fn scan(
        &mut self,
        sql: &str,
        values: &[Value],
        maximum: usize,
        budget: usize,
        visitor: &mut dyn FnMut(&Row) -> ContractResult<bool>,
    ) -> ContractResult<()> {
        let stmt = self.prepare(sql, values)?;
        let mut rows = 0;

        loop {
            match unsafe { sqlite3_step(stmt.0) } {
                101 => break,
                100 => {}
                code => return Err(sql_failure(code, sql)),
            }
            if rows >= maximum {
                return Err(failure());
            }
            let mut cells = vec![];
            let mut size = 0;
            for i in 0..unsafe { sqlite3_column_count(stmt.0) } {
                let value = match unsafe { sqlite3_column_type(stmt.0, i) } {
                    5 => Value::Null,
                    1 => Value::Integer(unsafe { sqlite3_column_int64(stmt.0, i) }),
                    kind @ (3 | 4) => {
                        let n = unsafe { sqlite3_column_bytes(stmt.0, i) } as usize;
                        size += n;
                        if size > budget {
                            return Err(failure());
                        }
                        let p = unsafe { sqlite3_column_blob(stmt.0, i) };
                        let bytes = if n == 0 {
                            vec![]
                        } else {
                            unsafe { std::slice::from_raw_parts(p, n) }.to_vec()
                        };
                        if kind == 3 {
                            Value::Text(String::from_utf8(bytes).map_err(|_| failure())?)
                        } else {
                            Value::Blob(bytes)
                        }
                    }
                    _ => return Err(failure()),
                };
                cells.push(value);
            }
            rows += 1;
            if visitor(&Row(cells))? {
                break;
            }
        }
        Ok(())
    }
    fn begin(&mut self) -> ContractResult<()> {
        self.execute("BEGIN IMMEDIATE", &[]).map(|_| ())
    }
    fn end(&mut self, commit: bool) -> ContractResult<()> {
        if commit && self.commit_error {
            self.commit_error = false;
            if self.commit_landed {
                self.execute("COMMIT", &[])?;
            }
            return Err(failure());
        }
        self.execute(if commit { "COMMIT" } else { "ROLLBACK" }, &[])
            .map(|_| ())
    }
    fn wal(&mut self) -> ContractResult<()> {
        // 内存连接只用于机械SQL用例；WAL持久性和并发断言全部使用真实文件库。 / Memory connections are only used in mechanical SQL use cases; WAL persistence and concurrent assertions all use real file libraries.
        if !self.persistent { return self.execute("PRAGMA journal_mode=WAL", &[]).map(|_| ()); }
        let rows = self.query("PRAGMA busy_timeout", &[], 1, 64)?;
        let budget = rows.first().ok_or_else(failure)?.integer(0, 0, i32::MAX as i64)? as i32;
        struct Restore { database: *mut c_void, timeout: i32 }
        impl Drop for Restore { fn drop(&mut self) { unsafe { sqlite3_busy_timeout(self.database, self.timeout); } } }
        let _restore = Restore { database: self.db, timeout: budget };
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(budget as u64);
        loop {
            let remaining = deadline.saturating_duration_since(std::time::Instant::now()).as_millis() as i32;
            if unsafe { sqlite3_busy_timeout(self.db, remaining) } != 0 { return Err(failure()); }
            let mut raw = ptr::null_mut();
            let mut code = unsafe { sqlite3_prepare_v2(self.db, c"PRAGMA journal_mode=WAL".as_ptr(), -1, &mut raw, ptr::null_mut()) };
            {
                let stmt = Statement(raw);
                if code == 0 {
                    code = unsafe { sqlite3_step(stmt.0) };
                    if code == 101 { return Err(failure()); }
                    if code == 100 {
                        let length = unsafe { sqlite3_column_bytes(stmt.0, 0) };
                        let bytes = unsafe { sqlite3_column_blob(stmt.0, 0) };
                        if length != 3 || bytes.is_null() || unsafe { std::slice::from_raw_parts(bytes, 3) } != b"wal" { return Err(failure()); }
                        code = unsafe { sqlite3_step(stmt.0) };
                    }
                }
            }
            if code == 101 { return Ok(()); }
            if code & 0xff != 5 || unsafe { sqlite3_get_autocommit(self.db) } == 0 || std::time::Instant::now() >= deadline {
                return Err(sql_failure(code, "PRAGMA journal_mode=WAL"));
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
}
#[derive(Clone)]
pub struct Db(pub Arc<Mutex<Sqlite>>);
impl Db {
    pub fn open() -> Self {
        Self::named(c":memory:")
    }
    pub fn named(name: &std::ffi::CStr) -> Self {
        let mut db = ptr::null_mut();
        assert_eq!(unsafe { sqlite3_open(name.as_ptr(), &mut db) }, 0);
        Self(Arc::new(Mutex::new(Sqlite {
            db,
            persistent: name.to_bytes() != b":memory:",
            commit_error: false,
            commit_landed: false,
        })))
    }
}
impl Database for Db {
    fn run(
        &self,
        job: &mut dyn FnMut(&mut dyn Connection) -> ContractResult<()>,
    ) -> ContractResult<()> {
        job(&mut *self.0.lock().unwrap())
    }
}

pub fn record(
    id: usize,
    time: u64,
    status: super::transaction::HistoryTransactionStatus,
) -> super::transaction::TransactionExecutionRecord {
    use {super::chain::AccountId32, super::chain::ChainIdentity, super::chain::Hash32, super::chain::RuntimeVersion, super::chain::VerifiedBlockRef, super::sign::blake2_256, super::transaction::SignedExtrinsic, super::transaction::TransactionExecutionId, super::transaction::TransactionExecutionRecord};
    let call = vec![4, 0, (id % 256) as u8];
    let mut hash = [0; 32];
    hash[..16].copy_from_slice(&(id as u128).to_le_bytes());
    TransactionExecutionRecord::try_new(
        TransactionExecutionId::try_new((id as u128).to_le_bytes()).unwrap(),
        AccountId32::from_bytes([1; 32]),
        Hash32::from_bytes(blake2_256(&call).unwrap()),
        call,
        Hash32::from_bytes(hash),
        SignedExtrinsic::try_new(vec![4, 0x84]).unwrap(),
        VerifiedBlockRef::best(Hash32::from_bytes([7; 32]), 8),
        RuntimeVersion::new(100, 12),
        super::chain::assets::network("CN").unwrap().config.identity().clone().genesis_hash(),
        3,
        status,
        time,
        time,
    )
    .unwrap()
}
