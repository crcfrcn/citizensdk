//! SQLite同步资源。一个run在同一已有工作线程完成，不跨异步保留连接或Cursor。 / SQLite synchronizes resources. A run is completed in the same existing work thread, and does not cross the asynchronous retention connection or Cursor.
use crate::store::error;
use crate::store::integrity;
use crate::error::ContractErrorCode;
use crate::error::ContractResult;

#[derive(Clone, Eq, PartialEq)]
pub enum Value {
    Null,
    Integer(i64),
    Text(String),
    Blob(Vec<u8>),
}

impl std::fmt::Debug for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // 不把持久化字节或SQL参数写入诊断。 / Do not write persistent bytes or SQL parameters into the diagnosis.
        match self {
            Self::Null => f.write_str("Null"),
            Self::Integer(_) => f.write_str("Integer"),
            Self::Text(value) => f.debug_tuple("Text").field(&value.len()).finish(),
            Self::Blob(value) => f.debug_tuple("Blob").field(&value.len()).finish(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Row(pub Vec<Value>);

impl Row {
    pub fn integer(&self, index: usize, minimum: i64, maximum: i64) -> ContractResult<i64> {
        match self.0.get(index) {
            Some(Value::Integer(value)) if *value >= minimum && *value <= maximum => Ok(*value),
            _ => Err(error(
                ContractErrorCode::Storage,
                "SQLite integer type or range is invalid",
            )),
        }
    }
    pub fn text(&self, index: usize, maximum: usize) -> ContractResult<&str> {
        match self.0.get(index) {
            Some(Value::Text(value)) if value.len() <= maximum => Ok(value),
            _ => Err(error(
                ContractErrorCode::Storage,
                "SQLite text type or length is invalid",
            )),
        }
    }
    pub fn bytes(&self, index: usize, maximum: usize) -> ContractResult<&[u8]> {
        match self.0.get(index) {
            Some(Value::Blob(value)) if value.len() <= maximum => Ok(value),
            _ => Err(error(
                ContractErrorCode::Storage,
                "SQLite blob type or length is invalid",
            )),
        }
    }
}

/// 实现只负责SQLite调用，不解释仓储域、revision、历史状态或业务记录。 / The implementation is only responsible for SQLite calls, and does not explain the warehousing domain, revision, historical status or business records.
pub trait Connection {
    fn execute(&mut self, sql: &str, values: &[Value]) -> ContractResult<u64>;
    fn query(
        &mut self,
        sql: &str,
        values: &[Value],
        rows: usize,
        bytes: usize,
    ) -> ContractResult<Vec<Row>> {
        let mut output = vec![];
        let mut remaining = bytes;
        self.scan(sql, values, rows, bytes, &mut |row| {
            for value in &row.0 {
                let size = match value {
                    Value::Text(v) => v.len(),
                    Value::Blob(v) => v.len(),
                    _ => 0,
                };
                remaining = remaining
                    .checked_sub(size)
                    .ok_or_else(|| integrity("SQLite query byte budget exceeded"))?;
            }
            output.push(row.clone());
            Ok(false)
        })?;
        Ok(output)
    }
    /// 单条借用逐条消费；true只停止当前扫描，不是事务/请求取消。bytes为每条上限。 / Consume borrowed records individually; true stops only the current scan, not the transaction/request. bytes limits each record.
    fn scan(
        &mut self,
        sql: &str,
        values: &[Value],
        rows: usize,
        bytes: usize,
        visitor: &mut dyn FnMut(&Row) -> ContractResult<bool>,
    ) -> ContractResult<()>;
    fn begin(&mut self) -> ContractResult<()>;
    /// 提交前检查文件安全；成功提交后不得追加可失败的检查。 / Check the security of the file before submission; do not add failed checks after successful submission.
    fn end(&mut self, commit: bool) -> ContractResult<()>;
    /// Android通过公开enableWriteAheadLogging配置连接池，其他平台使用SQLite C接口。 / Android configures the connection pool through public enableWriteAheadLogging, and other platforms use the SQLite C interface.
    fn wal(&mut self) -> ContractResult<()>;
}

/// SDK的异步请求已在工作线程执行；资源调用及借用严格限于本次同步run。 / The asynchronous request of SDK has been executed in the working thread; resource call and borrowing are strictly limited to this synchronous run.
/// 实现必须持有同一数据库资源、当前线程会话和平台锁，并恰好调用job一次；事务内不得切换底层连接。 / Hold the same database resource, current-thread session, and platform lock, invoking job exactly once without changing the underlying connection within a transaction.
pub trait Database: Send + Sync {
    fn run(
        &self,
        job: &mut dyn FnMut(&mut dyn Connection) -> ContractResult<()>,
    ) -> ContractResult<()>;
}

pub fn transaction<T>(
    connection: &mut dyn Connection,
    operation: impl FnOnce(&mut dyn Connection) -> ContractResult<T>,
) -> ContractResult<T> {
    connection.begin()?;
    match operation(connection) {
        Ok(value) => match connection.end(true) {
            Ok(()) => Ok(value),
            Err(value) => {
                let _ = connection.end(false);
                Err(value)
            }
        },
        Err(value) => {
            let _ = connection.end(false);
            Err(value)
        }
    }
}

/// 仅在COMMIT返回错误时核对准确写入结果；普通CAS冲突不被当作成功。 / Only check the accurate write results when the COMMIT returns an error; ordinary CAS conflicts are not considered successful.
pub fn transaction_recover<T>(
    connection: &mut dyn Connection,
    operation: impl FnOnce(&mut dyn Connection) -> ContractResult<T>,
    recover: impl FnOnce(&mut dyn Connection, &T) -> ContractResult<bool>,
) -> ContractResult<T> {
    connection.begin()?;
    let value = match operation(connection) {
        Ok(value) => value,
        Err(value) => {
            let _ = connection.end(false);
            return Err(value);
        }
    };
    match connection.end(true) {
        Ok(()) => Ok(value),
        Err(failure) => {
            let _ = connection.end(false);
            if recover(connection, &value).unwrap_or(false) {
                Ok(value)
            } else {
                Err(failure)
            }
        }
    }
}

pub fn scalar(connection: &mut dyn Connection, sql: &str) -> ContractResult<i64> {
    let rows = connection.query(sql, &[], 1, 1024)?;
    if rows.len() != 1 {
        return Err(integrity("SQLite scalar result is missing"));
    }
    rows[0].integer(0, 0, i64::MAX)
}

// 原生SQLite调用与SQL操作在同一所有者内直接执行。 / Native SQLite calls and SQL operations are executed directly within the same owner.

// 同步SQLite资源边界；业务SQL、schema和记录解释只归Rust Store。 / Synchronize SQLite resource boundaries; business SQL, schema and record interpretation only belong to Rust Store.
use crate::abi::error::catch_native_panic;
use crate::abi::error::FfiError;
use crate::abi::error::FfiResult;
use crate::abi::value::CitizenSdkBytesView;
use crate::error::ContractErrorCode as Code;
use std::ffi::c_void;
use std::ptr;
use std::slice;
pub(crate) struct Stores {
    pub scope:String,
    pub lease:Option<std::sync::Arc<StorageLease>>,
    pub public: Option<Sqlite>,
    pub secure: Option<Sqlite>,
    pub vault: Option<crate::wallet::host::HostSecretVault>,
}
impl Stores {
    pub(crate) unsafe fn new(config: *const CitizenSdkStoresV1) -> FfiResult<Self> {
        let config = crate::abi::read_versioned(config, "store configuration")?;
        let bytes=crate::abi::copy_view(config.scope,"resource scope",256)?;
        let scope=String::from_utf8(bytes).map_err(|_|FfiError::invalid("资源归属非UTF8"))?;
        Ok(Self {
            lease:lease_for_scope(&scope),
            scope,
            public: if config.public.is_null() {
                None
            } else {
                Some(Sqlite::new(config.public)?)
            },
            secure: if config.secure.is_null() {
                None
            } else {
                Some(Sqlite::new(config.secure)?)
            },
            vault: if config.vault.is_null() {
                None
            } else {
                Some(
                    crate::wallet::host::HostSecretVault::from_vault(config.vault)
                        .map_err(FfiError::from)?,
                )
            },
        })
    }
}
#[derive(Clone, Copy)]
pub(crate) struct Sqlite(CitizenSdkStoreV1);
// 配置的宿主合同保证run串行化连接，回调同步结束且上下文存活到Core完全销毁。 / The configured host contract ensures that run serialization connection, callback synchronization ends and the context survives until Core is completely destroyed.
unsafe impl Send for Sqlite {}
unsafe impl Sync for Sqlite {}
impl Sqlite {
    pub(crate) unsafe fn new(config: *const CitizenSdkStoreV1) -> FfiResult<Self> {
        if config.is_null() {
            return Err(FfiError::invalid("SQLite resource is null"));
        }
        // 先读取公共头，禁止在尺寸不足时读取整个结构。 / Read the common header first, and it is forbidden to read the whole structure when the size is insufficient.
        let size = ptr::read(config.cast::<u32>());
        let version = ptr::read(config.cast::<u32>().add(1));
        if size as usize != std::mem::size_of::<CitizenSdkStoreV1>()
            || version != crate::abi::value::CITIZENSDK_ABI_VERSION
        {
            return Err(FfiError::invalid("SQLite resource version differs"));
        }
        let value = ptr::read(config);
        if value.run.is_none()
            || value.execute.is_none()
            || value.query.is_none()
            || value.begin.is_none()
            || value.end.is_none()
            || value.wal.is_none()
        {
            return Err(FfiError::invalid(
                "SQLite resource callbacks are incomplete",
            ));
        }
        Ok(Self(value))
    }
}
fn status(value: i32) -> ContractResult<()> {
    let code = crate::abi::value::decode_host_error_code(value)
        .unwrap_or(crate::abi::value::CitizenSdkErrorCode::Internal);
    if code == crate::abi::value::CitizenSdkErrorCode::Ok {
        Ok(())
    } else {
        Err(crate::wallet::host::host_error(
            code,
            "SQLite resource operation failed",
        ))
    }
}

fn view(bytes: &[u8]) -> CitizenSdkBytesView {
    CitizenSdkBytesView {
        data: bytes.as_ptr(),
        len: bytes.len() as u64,
    }
}
fn parameters(values: &[Value]) -> Vec<CitizenSdkSqlValue> {
    values
        .iter()
        .map(|value| {
            let (kind, integer, bytes) = match value {
                Value::Null => (0, 0, &[][..]),
                Value::Integer(n) => (1, *n, &[][..]),
                Value::Text(s) => (2, 0, s.as_bytes()),
                Value::Blob(b) => (3, 0, b.as_slice()),
            };
            CitizenSdkSqlValue {
                kind,
                reserved: 0,
                integer,
                bytes: view(bytes),
            }
        })
        .collect()
}
struct Work<'a> {
    database: Sqlite,
    job: &'a mut dyn FnMut(&mut dyn Connection) -> ContractResult<()>,
    result: Option<ContractResult<()>>,
}
unsafe extern "C" fn run_job(context: *mut c_void) -> i32 {
    let work = &mut *context.cast::<Work<'_>>();
    if work.result.is_some() {
        work.result = Some(Err(integrity("SQLite job executed twice")));
        return 9;
    }
    let result = catch_native_panic(|| (work.job)(&mut work.database))
        .unwrap_or_else(|_| Err(error(Code::Internal, "SQLite job panicked")));
    let code = result
        .as_ref()
        .map_or_else(|e| FfiError::from(e.clone()).code as i32, |_| 0);
    work.result = Some(result);
    code
}
fn callback<T>(value: Option<T>) -> ContractResult<T> {
    value.ok_or_else(|| integrity("validated SQLite callback missing"))
}

impl Database for Sqlite {
    fn run(
        &self,
        job: &mut dyn FnMut(&mut dyn Connection) -> ContractResult<()>,
    ) -> ContractResult<()> {
        let mut work = Work {
            database: *self,
            job,
            result: None,
        };
        let code = unsafe {
            (callback(self.0.run)?)(self.0.context, run_job, (&mut work as *mut Work<'_>).cast())
        };
        if let Err(failure) = status(code) {
            // 宿主返回码和阶段仍优先；只补传同码job已实际产生的固定诊断。 / The host returns the code and the stage is still given priority; only the fixed diagnosis that the same code job has actually generated is transmitted.
            // 未知文本不回显，不改变SQL、事务、清理或成功/失败控制流。 / Do not echo unknown text or change SQL, transactions, cleanup, or success/failure control flow.
            if let Some(Err(inner)) = work.result.as_ref() {
                if inner.code() == failure.code()
                    && matches!(
                        inner.message(),
                        "public database schema version differs"
                            | "public database object set differs"
                            | "public database schema differs"
                            | "public database auto-vacuum differs"
                            | "public database durability setting differs"
                            | "public database trusted-schema setting differs"
                            | "embedded public schema is invalid"
                            | "host record corruption digest does not match"
                            | "host record belongs to a different typed store"
                            | "persisted wallet identity is invalid"
                            | "persisted cold identity is invalid"
                            | "persisted wallet order is duplicated"
                            | "persisted wallet state is invalid"
                            | "persisted wallet profile is invalid"
                    )
                {
                    return Err(crate::error::ContractError::at_stage(
                        failure.code(),
                        failure.stage(),
                        inner.message(),
                    ));
                }
            }
            return Err(failure);
        }
        work.result
            .ok_or_else(|| integrity("SQLite job was not executed"))?
    }
}
struct Rows<'a> {
    visitor: &'a mut dyn FnMut(&Row) -> ContractResult<bool>,
    count: usize,
    stopped: bool,
    maximum: usize,
    budget: usize,
    failure: Option<crate::error::ContractError>,
}
unsafe extern "C" fn receive_row(
    context: *mut c_void,
    cells: *const CitizenSdkSqlValue,
    count: u64,
) -> i32 {
    let rows = &mut *context.cast::<Rows<'_>>();
    if rows.failure.is_some() || rows.stopped {
        return 9;
    }
    let mut remaining = rows.budget;
    let result = catch_native_panic(|| -> ContractResult<()> {
        if count > 64 || (count != 0 && cells.is_null()) || rows.count >= rows.maximum {
            return Err(integrity("SQLite row limit differs"));
        }
        let cells = if count == 0 {
            &[]
        } else {
            slice::from_raw_parts(cells, count as usize)
        };
        let mut values = Vec::with_capacity(cells.len());
        for cell in cells {
            if cell.reserved != 0 {
                return Err(integrity("SQLite cell reserved field differs"));
            }
            let value = match cell.kind {
                0 => Value::Null,
                1 => Value::Integer(cell.integer),
                2 | 3 => {
                    let size = usize::try_from(cell.bytes.len)
                        .map_err(|_| integrity("SQLite cell length overflow"))?;
                    remaining = remaining
                        .checked_sub(size)
                        .ok_or_else(|| integrity("SQLite byte budget exceeded"))?;
                    if size != 0 && cell.bytes.data.is_null() {
                        return Err(integrity("SQLite cell pointer is null"));
                    }
                    let bytes = if size == 0 {
                        &[]
                    } else {
                        slice::from_raw_parts(cell.bytes.data, size)
                    };
                    if cell.kind == 2 {
                        Value::Text(
                            std::str::from_utf8(bytes)
                                .map_err(|_| integrity("SQLite text is not UTF-8"))?
                                .to_owned(),
                        )
                    } else {
                        Value::Blob(bytes.to_vec())
                    }
                }
                _ => return Err(integrity("SQLite value type differs")),
            };
            values.push(value);
        }
        rows.count += 1;
        rows.stopped = (rows.visitor)(&Row(values))?;
        Ok(())
    })
    .unwrap_or_else(|_| Err(error(Code::Internal, "SQLite row copy panicked")));
    match result {
        Ok(()) => {
            if rows.stopped {
                22
            } else {
                0
            }
        }
        Err(failure) => {
            let code = FfiError::from(failure.clone()).code as i32;
            rows.failure = Some(failure);
            code
        }
    }
}
impl Connection for Sqlite {
    fn execute(&mut self, sql: &str, values: &[Value]) -> ContractResult<u64> {
        let values = parameters(values);
        let mut changes = 0;
        status(unsafe {
            (callback(self.0.execute)?)(
                self.0.context,
                view(sql.as_bytes()),
                values.as_ptr(),
                values.len() as u64,
                &mut changes,
            )
        })?;
        Ok(changes)
    }
    fn scan(
        &mut self,
        sql: &str,
        values: &[Value],
        maximum: usize,
        budget: usize,
        visitor: &mut dyn FnMut(&Row) -> ContractResult<bool>,
    ) -> ContractResult<()> {
        let values = parameters(values);
        let mut rows = Rows {
            visitor,
            count: 0,
            stopped: false,
            maximum,
            budget,
            failure: None,
        };
        let code = unsafe {
            (callback(self.0.query)?)(
                self.0.context,
                view(sql.as_bytes()),
                values.as_ptr(),
                values.len() as u64,
                maximum as u64,
                budget as u64,
                receive_row,
                (&mut rows as *mut Rows<'_>).cast(),
            )
        };
        if let Some(failure) = rows.failure {
            return Err(failure);
        }
        if rows.stopped {
            if code != 22 {
                return Err(integrity("SQLite row stop was not respected"));
            }
            return Ok(());
        }
        status(code)?;
        Ok(())
    }
    fn begin(&mut self) -> ContractResult<()> {
        status(unsafe { (callback(self.0.begin)?)(self.0.context) })
    }
    fn end(&mut self, commit: bool) -> ContractResult<()> {
        status(unsafe { (callback(self.0.end)?)(self.0.context, u8::from(commit)) })
    }
    fn wal(&mut self) -> ContractResult<()> {
        status(unsafe { (callback(self.0.wal)?)(self.0.context) })
    }
}

// 平台硬件金库只借用既有数据库资源访问同一Rust状态规则；无新实例/结果表。 / The platform hardware vault only borrows existing database resources to access the same Rust state rules; no new instance/result table is created.
fn secure_resource(
    config: *const CitizenSdkStoreV1,
) -> FfiResult<crate::store::secure::SecureStore<Sqlite>> {
    Ok(crate::store::secure::SecureStore::vault_metadata(unsafe {
        Sqlite::new(config)?
    }))
}
unsafe fn vault_key(
    key: *const crate::abi::value::CitizenSdkHostWalletKeyRefV1,
) -> FfiResult<crate::store::object::Key> {
    if key.is_null() {
        return Err(FfiError::invalid("vault key is null"));
    }
    let key = crate::abi::read_versioned(key, "vault key")?;
    if key.reserved != 0 {
        return Err(FfiError::invalid("vault key reserved field differs"));
    }
    Ok(crate::store::object::Key {
        index: key.wallet_index,
        generation: crate::wallet::vault::VaultGeneration::from_bytes(key.generation.bytes),
    })
}
/// 同步硬件SQL操作只借用本次配置与输入。 / Synchronized hardware SQL operation only borrows this configuration and input.
/// # # 安全要求 / Safety
/// 配置、身份、输入和输出指针须满足声明大小/容量并在本次调用内有效； / Configuration, identity, input and output pointers must meet the declared size/capacity and be valid in this call;
/// 数据库回调保持同线程、同步完成，不保留借用单元格或缓冲。 / The database callback is kept in the same thread and completed synchronously, and does not retain borrowed cells or buffers.
#[no_mangle]
pub unsafe extern "C" fn citizensdk_store_generation(
    config: *const CitizenSdkStoreV1,
    action: u32,
    key: *const crate::abi::value::CitizenSdkHostWalletKeyRefV1,
    operation: *const crate::abi::value::CitizenSdkHostId128,
    out: *mut u8,
) -> i32 {
    crate::abi::ffi_status(|| {
        crate::abi::require_output(out, "vault status")?;
        let key = vault_key(key)?;
        if matches!(action, 1 | 3 | 4) && operation.is_null() {
            return Err(FfiError::invalid("vault operation is null"));
        }
        let operation = if operation.is_null() {
            [0; 16]
        } else {
            (*operation).bytes
        };
        let store = secure_resource(config)?;
        let value = match action {
            1 => store.ensure_generation(key, operation)?,
            2 => store.is_active(key)?,
            3 => store.generation_owned_by(key, operation)?,
            4 => {
                store.retire_generation(key, operation)?;
                true
            }
            5 => store.has_object_key(key.index)?,
            _ => return Err(FfiError::invalid("vault generation action differs")),
        };
        ptr::write(out, u8::from(value));
        Ok(())
    })
}
/// 同步硬件SQL操作只借用本次配置与输入。 / Synchronized hardware SQL operation only borrows this configuration and input.
/// # # 安全要求 / Safety
/// 配置、身份、输入和输出指针须满足声明大小/容量并在本次调用内有效； / Configuration, identity, input and output pointers must meet the declared size/capacity and be valid in this call;
/// 数据库回调保持同线程、同步完成，不保留借用单元格或缓冲。 / The database callback is kept in the same thread and completed synchronously, and does not retain borrowed cells or buffers.
/// 同步硬件SQL操作只借用本次配置与输入。 / Synchronized hardware SQL operation only borrows this configuration and input.
/// # # 安全要求 / Safety
/// 配置、身份、输入和输出指针须满足声明大小/容量并在本次调用内有效； / Configuration, identity, input and output pointers must meet the declared size/capacity and be valid in this call;
/// 数据库回调保持同线程、同步完成，不保留借用单元格或缓冲。 / The database callback is kept in the same thread and completed synchronously, and does not retain borrowed cells or buffers.
#[no_mangle]
pub unsafe extern "C" fn citizensdk_store_generations(
    config: *const CitizenSdkStoreV1,
    output: *mut crate::abi::value::CitizenSdkHostWalletKeyRefV1,
    capacity: u64,
    required: *mut u64,
) -> i32 {
    crate::abi::ffi_status(|| {
        crate::abi::require_output(required, "generation count")?;
        let values = secure_resource(config)?.generations()?;
        if capacity < values.len() as u64 || (!values.is_empty() && output.is_null()) {
            return Err(FfiError::invalid("generation output is too small"));
        }
        for (i, value) in values.iter().enumerate() {
            ptr::write(
                output.add(i),
                crate::abi::value::CitizenSdkHostWalletKeyRefV1 {
                    struct_size: std::mem::size_of::<crate::abi::value::CitizenSdkHostWalletKeyRefV1>(
                    ) as u32,
                    abi_version: crate::abi::value::CITIZENSDK_ABI_VERSION,
                    reserved: 0,
                    wallet_index: value.index,
                    generation: crate::abi::value::CitizenSdkHostId128 {
                        bytes: *value.generation.as_bytes(),
                    },
                },
            );
        }
        ptr::write(required, values.len() as u64);
        Ok(())
    })
}

/// 同步硬件SQL操作只借用本次配置与输入。 / Synchronized hardware SQL operation only borrows this configuration and input.
/// # # 安全要求 / Safety
/// 配置、身份、输入和输出指针须满足声明大小/容量并在本次调用内有效； / Configuration, identity, input and output pointers must meet the declared size/capacity and be valid in this call;
/// 数据库回调保持同线程、同步完成，不保留借用单元格或缓冲。 / The database callback is kept in the same thread and completed synchronously, and does not retain borrowed cells or buffers.
#[no_mangle]
pub unsafe extern "C" fn citizensdk_store_object(
    config: *const CitizenSdkStoreV1,
    action: u32,
    key: *const crate::abi::value::CitizenSdkHostWalletKeyRefV1,
    operation: *const crate::abi::value::CitizenSdkHostId128,
    input: *const CitizenSdkBytesView,
    output: *const crate::abi::value::CitizenSdkMutableBytesView,
    lengths: *mut u64,
    present: *mut u8,
) -> i32 {
    crate::abi::ffi_status(|| {
        crate::abi::require_output(present, "object presence")?;
        let key = vault_key(key)?;
        let store = secure_resource(config)?;
        let operation = if operation.is_null() {
            [0; 16]
        } else {
            (*operation).bytes
        };
        let value = if matches!(action, 2 | 3) {
            if input.is_null() {
                return Err(FfiError::invalid("object fields missing"));
            }
            let fields = slice::from_raw_parts(input, 5);
            let bounds = [43, 8192, 8192, 1024, 16];
            let mut bytes = Vec::with_capacity(5);
            for (field, bound) in fields.iter().zip(bounds) {
                bytes.push(crate::abi::copy_view(*field, "vault object", bound)?);
            }
            let key_name = String::from_utf8(bytes.remove(0))
                .map_err(|_| FfiError::invalid("object key name is not UTF-8"))?;
            Some(crate::store::object::Object {
                key_name,
                public: bytes.remove(0),
                private: bytes.remove(0),
                name: bytes.remove(0),
                salt: bytes.remove(0),
            })
        } else {
            None
        };
        match action {
            1 => {
                crate::abi::require_output(lengths, "object lengths")?;
                if output.is_null() {
                    return Err(FfiError::invalid("object buffers missing"));
                }
                let value = store.load_object(key)?;
                let fields: [&[u8]; 5] = if let Some(value) = value.as_ref() {
                    [
                        value.key_name.as_bytes(),
                        &value.public,
                        &value.private,
                        &value.name,
                        &value.salt,
                    ]
                } else {
                    [&[]; 5]
                };
                let buffers = slice::from_raw_parts(output, 5);
                for (field, buffer) in fields.iter().zip(buffers) {
                    if field.len() as u64 > buffer.len
                        || (!field.is_empty() && buffer.data.is_null())
                    {
                        return Err(FfiError::invalid("object output too small"));
                    }
                }
                for (i, (field, buffer)) in fields.iter().zip(buffers).enumerate() {
                    if !field.is_empty() {
                        ptr::copy_nonoverlapping(field.as_ptr(), buffer.data, field.len());
                    }
                    ptr::write(lengths.add(i), field.len() as u64);
                }
                ptr::write(present, u8::from(value.is_some()));
            }
            2 => {
                store.store_object(
                    key,
                    operation,
                    value.ok_or_else(|| FfiError::invalid("hardware object value missing"))?,
                )?;
                ptr::write(present, 1);
            }
            3 => {
                ptr::write(
                    present,
                    u8::from(store.object_is_active(
                        key,
                        &value.ok_or_else(|| FfiError::invalid("hardware object value missing"))?,
                    )?),
                );
            }
            4 => {
                store.delete_object(key)?;
                ptr::write(present, 0);
            }
            _ => return Err(FfiError::invalid("vault object action differs")),
        }
        Ok(())
    })
}
#[cfg(test)]
mod tests {
//! 验证宿主存储作业执行次数、错误优先级、单元格复制及回调边界。 / Verify the number of host storage job executions, error priority, cell replication and callback boundaries.

use crate::abi::value::{Job, RowCallback};

use super::*;
unsafe extern "C" fn once(_: *mut c_void, job: Job, context: *mut c_void) -> i32 {
    job(context)
}
unsafe extern "C" fn twice(_: *mut c_void, job: Job, context: *mut c_void) -> i32 {
    let _ = job(context);
    let _ = job(context);
    0
}
unsafe extern "C" fn missing(_: *mut c_void, _: Job, _: *mut c_void) -> i32 {
    0
}
unsafe extern "C" fn execute(
    _: *mut c_void,
    _: CitizenSdkBytesView,
    _: *const CitizenSdkSqlValue,
    _: u64,
    out: *mut u64,
) -> i32 {
    *out = 1;
    0
}
unsafe extern "C" fn query(
    _: *mut c_void,
    _: CitizenSdkBytesView,
    _: *const CitizenSdkSqlValue,
    _: u64,
    _: u64,
    _: u64,
    row: RowCallback,
    context: *mut c_void,
) -> i32 {
    let bytes = b"SQLite";
    let cell = CitizenSdkSqlValue {
        kind: 2,
        reserved: 0,
        integer: 0,
        bytes: view(bytes),
    };
    let _ = row(context, &cell, 1);
    0 // 验证宿主忽略回调错误时，Rust仍失败封闭。 / When verifying that the host ignores the callback error, Rust still fails to close.
}
unsafe extern "C" fn ok(_: *mut c_void) -> i32 {
    0
}
unsafe extern "C" fn end(_: *mut c_void, _: u8) -> i32 {
    0
}
fn config() -> CitizenSdkStoreV1 {
    CitizenSdkStoreV1 {
        struct_size: 64,
        abi_version: crate::abi::value::CITIZENSDK_ABI_VERSION,
        context: ptr::null_mut(),
        run: Some(once),
        execute: Some(execute),
        query: Some(query),
        begin: Some(ok),
        end: Some(end),
        wal: Some(ok),
    }
}
#[test]
fn database_job_must_execute_exactly_once() {
    for run in [
        once as unsafe extern "C" fn(*mut c_void, Job, *mut c_void) -> i32,
        twice,
        missing,
    ] {
        let mut config = config();
        config.run = Some(run);
        let db = unsafe { Sqlite::new(&config) }.unwrap();
        let mut calls = 0;
        let result = db.run(&mut |_| {
            calls += 1;
            Ok(())
        });
        assert_eq!(
            result.is_ok(),
            std::ptr::fn_addr_eq(
                run,
                once as unsafe extern "C" fn(*mut c_void, Job, *mut c_void) -> i32
            )
        );
        assert!(calls <= 1);
    }
}
#[test]
fn actual_fixed_job_failure_survives_host_code_without_changing_code_or_stage() {
    let config = config();
    let db = unsafe { Sqlite::new(&config) }.unwrap();
    for reason in [
        "public database schema version differs",
        "public database object set differs",
        "public database schema differs",
        "public database auto-vacuum differs",
        "public database durability setting differs",
        "public database trusted-schema setting differs",
        "embedded public schema is invalid",
        "host record corruption digest does not match",
        "host record belongs to a different typed store",
        "persisted wallet identity is invalid",
        "persisted cold identity is invalid",
        "persisted wallet order is duplicated",
        "persisted wallet state is invalid",
        "persisted wallet profile is invalid",
    ] {
        let mut calls = 0;
        let failure = db
            .run(&mut |_| {
                calls += 1;
                Err(crate::error::ContractError::at_stage(
                    Code::Integrity,
                    crate::error::FailureStage::Persistence,
                    reason,
                ))
            })
            .unwrap_err();
        assert_eq!(calls, 1);
        assert_eq!(failure.code(), Code::Integrity);
        assert_eq!(failure.stage(), status(9).unwrap_err().stage());
        assert_eq!(failure.message(), reason);
    }
}
unsafe extern "C" fn reject_before_job(_: *mut c_void, _: Job, _: *mut c_void) -> i32 {
    14
}
unsafe extern "C" fn reject_after_job(_: *mut c_void, job: Job, context: *mut c_void) -> i32 {
    let _ = job(context);
    14
}
#[test]
fn host_failure_before_job_or_with_different_code_keeps_original_priority() {
    for (callback, expected_calls) in [
        (
            reject_before_job as unsafe extern "C" fn(*mut c_void, Job, *mut c_void) -> i32,
            0,
        ),
        (reject_after_job, 1),
    ] {
        for job_failed in [false, true] {
            let mut config = config();
            config.run = Some(callback);
            let db = unsafe { Sqlite::new(&config) }.unwrap();
            let mut calls = 0;
            let failure = db
                .run(&mut |_| {
                    calls += 1;
                    if job_failed {
                        Err(integrity("public database schema differs"))
                    } else {
                        Ok(())
                    }
                })
                .unwrap_err();
            assert_eq!(calls, expected_calls);
            assert_eq!(failure, status(14).unwrap_err());
        }
    }
}
#[test]
fn unknown_job_text_never_escapes_the_fixed_resource_failure() {
    let config = config();
    let db = unsafe { Sqlite::new(&config) }.unwrap();
    for message in [
        "synthetic-private-content",
        "public database schema differs synthetic-private-content",
    ] {
        let failure = db.run(&mut |_| Err(integrity(message))).unwrap_err();
        assert_eq!(failure, status(9).unwrap_err());
        assert!(!failure.message().contains("synthetic-private-content"));
    }
}
#[test]
fn query_copies_borrowed_cells_and_never_ignores_limits() {
    let config = config();
    let mut db = unsafe { Sqlite::new(&config) }.unwrap();
    assert_eq!(
        db.query("SELECT value", &[], 1, 6).unwrap()[0]
            .text(0, 6)
            .unwrap(),
        "SQLite"
    );
    assert!(db.query("SELECT value", &[], 0, 6).is_err());
    assert!(db.query("SELECT value", &[], 1, 5).is_err());
}
#[test]
fn version_and_incomplete_callbacks_fail_before_resource_calls() {
    let mut config = config();
    config.struct_size = 8;
    assert!(unsafe { Sqlite::new(&config) }.is_err());
    config.struct_size = 64;
    config.query = None;
    assert!(unsafe { Sqlite::new(&config) }.is_err());
}
#[test]
fn resource_group_layout_and_private_metadata_outputs_fail_closed() {
    assert_eq!(std::mem::size_of::<CitizenSdkStoresV1>(), 48);
    assert_eq!(std::mem::offset_of!(CitizenSdkStoresV1, secure), 16);
    assert_eq!(std::mem::offset_of!(CitizenSdkStoresV1, vault), 24);
    assert_eq!(std::mem::offset_of!(CitizenSdkStoresV1, scope), 32);
    let mut key: crate::abi::value::CitizenSdkHostWalletKeyRefV1 = unsafe { std::mem::zeroed() };
    key.struct_size = 32;
    key.abi_version = crate::abi::value::CITIZENSDK_ABI_VERSION;
    key.reserved = 1;
    let mut output = 0xa5;
    assert_ne!(
        unsafe { citizensdk_store_generation(&config(), 2, &key, ptr::null(), &mut output) },
        0
    );
    assert_eq!(output, 0xa5);
    let short = [8u32, 1];
    assert!(unsafe { Stores::new(short.as_ptr().cast()) }.is_err());
}
unsafe extern "C" fn many(
    _: *mut c_void,
    _: CitizenSdkBytesView,
    _: *const CitizenSdkSqlValue,
    _: u64,
    _: u64,
    _: u64,
    row: RowCallback,
    context: *mut c_void,
) -> i32 {
    let cell = CitizenSdkSqlValue {
        kind: 3,
        reserved: 0,
        integer: 0,
        bytes: view(b"row"),
    };
    for _ in 0..3 {
        let code = row(context, &cell, 1);
        if code != 0 {
            return code;
        }
    }
    0
}
#[test]
fn streaming_stop_is_scoped_to_the_current_scan_and_query_keeps_total_budget() {
    let mut config = config();
    config.query = Some(many);
    let mut db = unsafe { Sqlite::new(&config) }.unwrap();
    let mut calls = 0;
    db.scan("SELECT value", &[], 3, 3, &mut |_| {
        calls += 1;
        Ok(true)
    })
    .unwrap();
    assert_eq!(calls, 1);
    assert!(db.query("SELECT value", &[], 3, 8).is_err());
    assert_eq!(db.query("SELECT value", &[], 3, 9).unwrap().len(), 3);
}

}

use {crate::abi::value::CitizenSdkSqlValue, crate::abi::value::CitizenSdkStoreV1, crate::abi::value::CitizenSdkStoresV1};

// 宿主共享同一套空间认领规则；只持有目录租约，不保存另一份国家配置。 / Hosts share the same space-claiming rules and hold only directory leases, without storing another country configuration.
pub(crate) struct StorageLease {
    _file:std::fs::File,
    path:std::path::PathBuf,
    scope:String,
    legacy:bool,
}
impl StorageLease {
    fn info(&self)->serde_json::Value {
        serde_json::json!({"path":self.path.to_string_lossy(),"scope":self.scope,"legacy":self.legacy})
    }
}
fn storage_leases()->&'static std::sync::Mutex<std::collections::BTreeMap<u64,std::sync::Arc<StorageLease>>> {
    static LEASES:std::sync::OnceLock<std::sync::Mutex<std::collections::BTreeMap<u64,std::sync::Arc<StorageLease>>>>=std::sync::OnceLock::new();
    LEASES.get_or_init(||std::sync::Mutex::new(std::collections::BTreeMap::new()))
}
pub(crate) fn lease_for_scope(scope:&str)->Option<std::sync::Arc<StorageLease>> {
    storage_leases().lock().ok()?.values().find(|lease|lease.scope==scope).cloned()
}
fn scope_io(error:std::io::Error)->FfiError {FfiError::new(crate::abi::value::CitizenSdkErrorCode::Storage,format!("SDK空间I/O失败: {error}"))}
// Android的标准库不实现File::try_lock，使用同一文件描述符的系统排他锁，关闭时释放。 / Android uses a descriptor-owned system lock because std File::try_lock is unsupported there.
fn lock_storage(file: &std::fs::File) -> FfiResult<()> {
    #[cfg(target_os = "android")]
    let result = {
        use std::os::fd::AsRawFd;
        loop {
            // SAFETY: 只借用仍由File持有的有效描述符，不转移所有权。 / Borrow a live File descriptor without transferring ownership.
            if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 { break Ok(()); }
            let error = std::io::Error::last_os_error();
            if error.kind() != std::io::ErrorKind::Interrupted { break Err(error); }
        }
    };
    #[cfg(not(target_os = "android"))]
    let result = file.try_lock().map_err(|error| match error {
        std::fs::TryLockError::WouldBlock => std::io::Error::from(std::io::ErrorKind::WouldBlock),
        std::fs::TryLockError::Error(error) => error,
    });
    result.map_err(storage_lock_error)
}
fn storage_lock_error(error: std::io::Error) -> FfiError {
    if error.kind() == std::io::ErrorKind::WouldBlock {
        FfiError::new(crate::abi::value::CitizenSdkErrorCode::Conflict, "SDK存储空间正在使用")
    } else { scope_io(error) }
}
pub(crate) fn open_storage(network:&crate::chain::assets::ChainConfig,base:&str,isolated:bool)->FfiResult<u64> {
    use std::io::{Read,Seek,Write};
    let base=std::path::PathBuf::from(base);
    if !base.is_absolute(){return Err(FfiError::invalid("SDK存储根须为绝对路径"));}
    let root=if isolated || network.country_code=="CN" {base} else {base.join("networks").join(network.scope())};
    if std::fs::symlink_metadata(&root).is_ok_and(|m|m.file_type().is_symlink()) {
        return Err(FfiError::invalid("SDK空间不能是符号链接"));
    }
    std::fs::create_dir_all(&root).map_err(scope_io)?;
    let root=std::fs::canonicalize(root).map_err(scope_io)?;
    let marker=root.join("scope");
    let existing=std::fs::symlink_metadata(&marker).ok();
    if existing.as_ref().is_some_and(|m|!m.is_file() || m.file_type().is_symlink() || m.len()>4096) {
        return Err(FfiError::invalid("SDK归属标记不是受限普通文件"));
    }
    if existing.is_none() && !(network.country_code=="CN" && !isolated)
        && std::fs::read_dir(&root).map_err(scope_io)?.next().is_some() {
        return Err(FfiError::new(crate::abi::value::CitizenSdkErrorCode::Integrity,"不能认领无归属的非空SDK空间"));
    }
    let mut file=if existing.is_some() {
        std::fs::OpenOptions::new().read(true).write(true).open(&marker)
    } else {
        std::fs::OpenOptions::new().read(true).write(true).create_new(true).open(&marker)
    }.map_err(scope_io)?;
    lock_storage(&file)?;
    // 创建标记后、写入归属前中断不构成已认领空间；只按首次认领原准入规则完成空标记。 / An interrupted empty marker can complete initial claiming under the original admission rules.
    let initialized = file.metadata().map_err(scope_io)?.len() != 0;
    if !initialized && !(network.country_code == "CN" && !isolated)
        && std::fs::read_dir(&root).map_err(scope_io)?.any(|entry| entry.map_or(true, |entry| entry.file_name() != "scope")) {
        return Err(FfiError::new(crate::abi::value::CitizenSdkErrorCode::Integrity,"不能认领无归属的非空SDK空间"));
    }
    #[cfg(unix)] {
        use std::os::unix::fs::{PermissionsExt,MetadataExt};
        let before=file.metadata().map_err(scope_io)?;
        let current=std::fs::symlink_metadata(&marker).map_err(scope_io)?;
        if current.file_type().is_symlink() || !current.is_file() || current.dev()!=before.dev() || current.ino()!=before.ino() || before.nlink()!=1 {
            return Err(FfiError::invalid("SDK归属标记被替换或具有多重链接"));
        }
        std::fs::set_permissions(&root,std::fs::Permissions::from_mode(0o700)).map_err(scope_io)?;
        file.set_permissions(std::fs::Permissions::from_mode(0o600)).map_err(scope_io)?;
    }
    let (space,legacy)=if initialized {
        let mut bytes=String::new();file.read_to_string(&mut bytes).map_err(scope_io)?;
        let value:serde_json::Value=serde_json::from_str(&bytes).map_err(|_|FfiError::invalid("SDK空间归属损坏"))?;
        if value["version"]!=1 || value["network"]!=network.scope() {
            return Err(FfiError::new(crate::abi::value::CitizenSdkErrorCode::Integrity,"SDK空间属于其他网络"));
        }
        let space=value["space"].as_str().ok_or_else(||FfiError::invalid("SDK空间ID缺失"))?.to_owned();
        let legacy=value["legacy"].as_bool().ok_or_else(||FfiError::invalid("SDK空间类型缺失"))?;
        if legacy!=(space=="legacy") || legacy && network.country_code!="CN" {
            return Err(FfiError::invalid("SDK空间类型与国家不一致"));
        }
        (space,legacy)
    } else {
        let legacy=network.country_code=="CN" && !isolated;
        let space=if legacy {"legacy".into()} else {
            let mut bytes=[0u8;16];getrandom::fill(&mut bytes).map_err(|_|FfiError::internal("SDK空间随机ID不可用"))?;hex::encode(bytes)
        };
        let value=serde_json::json!({"version":1,"network":network.scope(),"space":space,"legacy":legacy});
        file.rewind().map_err(scope_io)?;
        file.write_all(value.to_string().as_bytes()).map_err(scope_io)?;
        file.sync_all().map_err(scope_io)?;
        (space,legacy)
    };
    let scope=format!("{}/{}",network.scope(),space);
    crate::chain::assets::validate_scope(network,&scope)?;
    let mut leases=storage_leases().lock().map_err(|_|FfiError::internal("SDK空间锁损坏"))?;
    if leases.values().any(|l|l.scope==scope) {
        return Err(FfiError::new(crate::abi::value::CitizenSdkErrorCode::Conflict,"SDK空间ID已在使用"));
    }
    static NEXT:std::sync::atomic::AtomicU64=std::sync::atomic::AtomicU64::new(1);
    let id=NEXT.fetch_update(std::sync::atomic::Ordering::Relaxed,std::sync::atomic::Ordering::Relaxed,|n|n.checked_add(1))
        .map_err(|_|FfiError::internal("SDK空间句柄耗尽"))?;
    leases.insert(id,std::sync::Arc::new(StorageLease{_file:file,path:root,scope,legacy}));Ok(id)
}
pub(crate) fn storage_info(id:u64)->FfiResult<serde_json::Value> {
    let leases=storage_leases().lock().map_err(|_|FfiError::internal("SDK空间锁损坏"))?;
    Ok(leases.get(&id).ok_or_else(||FfiError::invalid("SDK空间句柄无效"))?.info())
}
pub(crate) fn close_storage(id:u64)->FfiResult<()> {
    storage_leases().lock().map_err(|_|FfiError::internal("SDK空间锁损坏"))?
        .remove(&id).ok_or_else(||FfiError::invalid("SDK空间句柄无效"))?;Ok(())
}

#[cfg(test)]
#[test]
fn country_storage_claims_preserve_legacy_and_reject_foreign_or_busy_spaces() {
    let mut random=[0u8;16];getrandom::fill(&mut random).unwrap();
    let root=std::env::temp_dir().join(format!("citizensdk-scope-{}",hex::encode(random)));
    std::fs::create_dir(&root).unwrap();
    let cn=crate::chain::assets::network("CN").unwrap().config;
    let networks=crate::chain::assets::test_networks();
    let legacy=root.join("legacy");std::fs::create_dir(&legacy).unwrap();
    std::fs::write(legacy.join("existing"),b"synthetic-public-record").unwrap();
    let first=open_storage(&cn,legacy.to_str().unwrap(),false).unwrap();
    assert!(storage_info(first).unwrap()["scope"].as_str().unwrap().ends_with("/legacy"));
    assert!(open_storage(&cn,legacy.to_str().unwrap(),false).is_err());
    let held=lease_for_scope(storage_info(first).unwrap()["scope"].as_str().unwrap()).unwrap();
    close_storage(first).unwrap();
    assert!(open_storage(&cn,legacy.to_str().unwrap(),false).is_err());
    drop(held);
    let reopened=open_storage(&cn,legacy.to_str().unwrap(),false).unwrap();close_storage(reopened).unwrap();
    assert_eq!(std::fs::read(legacy.join("existing")).unwrap(),b"synthetic-public-record");
    let isolated=root.join("isolated");
    let other=open_storage(&networks[0].config,isolated.to_str().unwrap(),true).unwrap();
    let info=storage_info(other).unwrap();assert_eq!(info["legacy"],false);
    close_storage(other).unwrap();
    let before=std::fs::read(isolated.join("scope")).unwrap();
    assert!(open_storage(&networks[1].config,isolated.to_str().unwrap(),true).is_err());
    assert_eq!(std::fs::read(isolated.join("scope")).unwrap(),before);
    assert!(open_storage(&networks[0].config,legacy.to_str().unwrap(),true).is_err());
    std::fs::remove_dir_all(root).unwrap();
}

#[cfg(test)]
#[test]
fn storage_lock_errors_and_interrupted_claims_remain_distinct() {
    use crate::abi::value::CitizenSdkErrorCode;
    assert_eq!(storage_lock_error(std::io::ErrorKind::WouldBlock.into()).code, CitizenSdkErrorCode::Conflict);
    assert_eq!(storage_lock_error(std::io::ErrorKind::Unsupported.into()).code, CitizenSdkErrorCode::Storage);
    assert_eq!(storage_lock_error(std::io::ErrorKind::PermissionDenied.into()).code, CitizenSdkErrorCode::Storage);
    let mut random=[0u8;16];getrandom::fill(&mut random).unwrap();
    let root=std::env::temp_dir().join(format!("citizensdk-claim-{}",hex::encode(random)));
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("scope"),b"").unwrap();
    std::fs::write(root.join("existing"),b"synthetic public data").unwrap();
    let cn=crate::chain::assets::network("CN").unwrap().config;
    let first=open_storage(&cn,root.to_str().unwrap(),false).unwrap();
    assert!(storage_info(first).unwrap()["scope"].as_str().unwrap().ends_with("/legacy"));
    assert_eq!(open_storage(&cn,root.to_str().unwrap(),false).unwrap_err().code,CitizenSdkErrorCode::Conflict);
    close_storage(first).unwrap();
    assert_eq!(std::fs::read(root.join("existing")).unwrap(),b"synthetic public data");
    let reopened=open_storage(&cn,root.to_str().unwrap(),false).unwrap();close_storage(reopened).unwrap();
    std::fs::write(root.join("scope"),b"").unwrap();
    assert!(open_storage(&cn,root.to_str().unwrap(),true).is_err());
    assert_eq!(std::fs::read(root.join("scope")).unwrap(),b"");
    std::fs::remove_file(root.join("existing")).unwrap();
    let isolated=open_storage(&cn,root.to_str().unwrap(),true).unwrap();close_storage(isolated).unwrap();
    std::fs::write(root.join("scope"),b"invalid").unwrap();
    assert!(open_storage(&cn,root.to_str().unwrap(),false).is_err());
    assert_eq!(std::fs::read(root.join("scope")).unwrap(),b"invalid");
    std::fs::remove_dir_all(root).unwrap();
}
