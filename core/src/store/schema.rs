//! 当前公共数据库唯一结构；严格拒绝不匹配结构，不升级或重建真实数据库。 / The unique structure of the current public database; strictly reject the mismatch structure, and do not upgrade or rebuild the real database.
use crate::store::integrity;
use crate::store::sqlite::scalar;
use crate::store::sqlite::transaction;
use crate::store::sqlite::Connection;
use crate::store::sqlite::Value;
use crate::error::ContractResult;
pub const VERSION: i64 = 3;
pub const STATEMENTS: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS chain (state_id INTEGER PRIMARY KEY CHECK(state_id = 1), record_data BLOB NOT NULL CHECK(typeof(record_data) = 'blob' AND length(record_data) <= 524288))",
    "CREATE TABLE IF NOT EXISTS runtime (block_hash TEXT PRIMARY KEY, record_data BLOB NOT NULL CHECK(typeof(record_data) = 'blob' AND length(record_data) <= 8388608))",
    "CREATE TABLE IF NOT EXISTS history (state_id INTEGER PRIMARY KEY CHECK(state_id = 1), state_rev INTEGER NOT NULL CHECK(state_rev > 0))",
    "CREATE TABLE IF NOT EXISTS entry (execution_id TEXT PRIMARY KEY CHECK(length(execution_id) = 32 AND execution_id NOT GLOB '*[^0-9a-f]*'), created_at INTEGER NOT NULL CHECK(created_at >= 0), retention_terminal INTEGER NOT NULL CHECK(retention_terminal IN (0,1)), chain_terminal INTEGER NOT NULL CHECK(chain_terminal IN (0,1) AND chain_terminal <= retention_terminal), record_data BLOB NOT NULL CHECK(length(record_data) BETWEEN 1 AND 33554432))",
    "CREATE INDEX IF NOT EXISTS entry_newest ON entry(created_at DESC, execution_id DESC)",
    "CREATE INDEX IF NOT EXISTS entry_retention ON entry(retention_terminal, created_at, execution_id)",
    "CREATE INDEX IF NOT EXISTS entry_reconcile ON entry(chain_terminal, created_at, execution_id)",
];

fn canonical(value: &str) -> String {
    let mut output = String::new();
    let mut chars = value.chars().peekable();
    let mut quote = None;
    while let Some(c) = chars.next() {
        if let Some(q) = quote {
            output.push(c);
            let end = if q == '[' { ']' } else { q };
            if c == end {
                if q != '[' && chars.peek() == Some(&end) {
                    output.push(end);
                    let _ = chars.next();
                } else {
                    quote = None;
                }
            }
        } else if matches!(c, '\'' | '"' | '\x60' | '[') {
            quote = Some(c);
            output.push(c);
        } else if !c.is_ascii_whitespace() {
            output.push(c.to_ascii_lowercase());
        }
    }
    for prefix in ["createtable", "createindex"] {
        let optional = format!("{prefix}ifnotexists");
        if output.starts_with(&optional) {
            return format!("{prefix}{}", &output[optional.len()..]);
        }
    }
    output
}

fn settings(connection: &mut dyn Connection, secure: bool) -> ContractResult<()> {
    for sql in [
        "PRAGMA busy_timeout=5000",
        "PRAGMA temp_store=MEMORY",
        "PRAGMA trusted_schema=OFF",
        "PRAGMA wal_autocheckpoint=1000",
    ] {
        connection.execute(sql, &[])?;
    }
    connection.execute(
        if secure {
            "PRAGMA secure_delete=ON"
        } else {
            "PRAGMA secure_delete=OFF"
        },
        &[],
    )?;
    Ok(())
}
fn objects(connection: &mut dyn Connection, android: bool) -> ContractResult<i64> {
    scalar(
        connection,
        if android {
            // NO_LOCALIZED_COLLATORS不再创建此表；已有Android系统元数据保持原样。 / NO_LOCALIZED_COLLATORS no longer creates this table; the existing Android system metadata remains the same.
            "SELECT count(*) FROM sqlite_master WHERE name NOT GLOB 'sqlite_*' AND NOT(type = 'table' AND name = 'android_metadata')"
        } else {
            "SELECT count(*) FROM sqlite_master WHERE name NOT GLOB 'sqlite_*'"
        },
    )
}
pub fn initialize(connection: &mut dyn Connection, android: bool) -> ContractResult<()> {
    initialize_schema(connection, STATEMENTS, VERSION, 2, android, false)
}

pub(crate) fn initialize_schema(
    connection: &mut dyn Connection,
    statements: &[&str],
    version_expected: i64,
    vacuum: i64,
    android: bool,
    secure: bool,
) -> ContractResult<()> {
    settings(connection, secure)?;
    let version = scalar(connection, "PRAGMA user_version")?;
    let count = objects(connection, android)?;
    if version == 0 && count == 0 {
        connection.execute(
            if vacuum == 2 {
                "PRAGMA auto_vacuum=INCREMENTAL"
            } else {
                "PRAGMA auto_vacuum=NONE"
            },
            &[],
        )?;
        transaction(connection, |connection| {
            // 另一个实例可能已先完成初始化；在写锁内重新检查。 / Another instance may have been initialized first; recheck it in the write lock.
            let version = scalar(connection, "PRAGMA user_version")?;
            let count = objects(connection, android)?;
            if version == 0 && count == 0 {
                for sql in statements {
                    connection.execute(sql, &[])?;
                }
                connection.execute(&format!("PRAGMA user_version={version_expected}"), &[])?;
            } else if version != version_expected {
                return Err(integrity("public database schema version differs"));
            }
            Ok(())
        })?;
    } else if version != version_expected
        // 两次独立读取间，对端可能已原子提交完整schema；只回读版本，不重跑初始化。 / Another process may atomically commit the full schema between two independent reads; reread only its version without repeating initialization.
        && scalar(connection, "PRAGMA user_version")? != version_expected
    {
        return Err(integrity("public database schema version differs"));
    }
    if scalar(connection, "PRAGMA user_version")? != version_expected
        || objects(connection, android)? != statements.len() as i64
    {
        return Err(integrity("public database object set differs"));
    }
    for expected in statements {
        let (kind, prefix, delimiter) = if expected.starts_with("CREATE TABLE") {
            ("table", "CREATE TABLE IF NOT EXISTS ", '(')
        } else {
            ("index", "CREATE INDEX IF NOT EXISTS ", ' ')
        };
        let name = expected
            .strip_prefix(prefix)
            .and_then(|tail| tail.split(delimiter).next())
            .ok_or_else(|| integrity("embedded public schema is invalid"))?
            .trim();
        let rows = connection.query(
            "SELECT sql FROM sqlite_master WHERE type = ? AND name = ?",
            &[Value::Text(kind.into()), Value::Text(name.into())],
            1,
            16 * 1024,
        )?;
        if rows.len() != 1 || canonical(rows[0].text(0, 16 * 1024)?) != canonical(expected) {
            return Err(integrity("public database schema differs"));
        }
    }
    if scalar(connection, "PRAGMA auto_vacuum")? != vacuum {
        return Err(integrity("public database auto-vacuum differs"));
    }
    connection.wal()?;
    connection.execute("PRAGMA foreign_keys=ON", &[])?;
    // Android外键/WAL公开API会重配连接池，随后重新应用同一设置到线程会话。 / The Android foreign key/WAL public API will reconfigur the connection pool, and then reapply the same settings to the thread session.
    settings(connection, secure)?;
    for sql in ["PRAGMA synchronous=FULL", "PRAGMA busy_timeout=5000"] {
        connection.execute(sql, &[])?;
    }
    for (sql, expected) in [
        ("PRAGMA synchronous", 2),
        ("PRAGMA foreign_keys", 1),
        ("PRAGMA busy_timeout", 5000),
        ("PRAGMA temp_store", 2),
        ("PRAGMA secure_delete", i64::from(secure)),
        ("PRAGMA wal_autocheckpoint", 1000),
    ] {
        if scalar(connection, sql)? != expected {
            return Err(integrity("public database durability setting differs"));
        }
    }
    let trusted = connection.query("PRAGMA trusted_schema", &[], 1, 1024)?;
    // trusted_schema自SQLite3.31提供；Android API24..30原系统引擎没有此设置。 / Trusted_schema is provided by SQLite3.31; the original system engine of Android API24..30 does not have this setting.
    // 仅该已知平台能力允许空结果；执行错误、错误值及其它平台缺失均拒绝。 / Only the known platform capability allows empty results; execution errors, error values and other missing platforms are rejected.
    if !(android && trusted.is_empty()) && (trusted.len() != 1 || trusted[0].integer(0, 0, 1)? != 0)
    {
        return Err(integrity("public database trusted-schema setting differs"));
    }
    Ok(())
}
