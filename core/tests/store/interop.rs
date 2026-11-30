//! 验证既有平台数据库布局互通、系统元数据保留及额外结构拒绝。 / Verify the interoperability of the existing platform database layout, system metadata retention and additional structure rejection.

use citizensdk::{abi, chain, error, sign, store, transaction};
mod db;
use citizensdk::store::sqlite::Connection;
use citizensdk::store::PublicStore;
use citizensdk::store::sqlite::Value;
use citizensdk::{
    chain::{ChainIdentity, ExportedChainState, FinalizedBlockRef, Hash32},
    error::ContractResult,
    transaction::{HistoryTransactionStatus, TransactionHistoryIndex, TransactionHistoryMutation},
    store::contract::{TransactionHistoryStore, ChainDatabaseSnapshot, ChainDatabaseStore, WalletProfileStore},
};
use futures::executor::block_on;

#[test]
fn android_system_metadata_is_preserved_and_extra_business_objects_still_fail() {
    let db = db::Db::open();
    let mut conn = db.0.lock().unwrap();
    // 原Android数据文件可能已由系统写入locale表，不能删除或算作未知业务表。 / The original Android data file may have been written to the locale table by the system and cannot be deleted or counted as an unknown business table.
    conn.execute("PRAGMA auto_vacuum=INCREMENTAL", &[]).unwrap();
    conn.execute("CREATE TABLE android_metadata(locale TEXT)", &[])
        .unwrap();
    conn.execute("INSERT INTO android_metadata VALUES('en_US')", &[])
        .unwrap();
    citizensdk::store::schema::initialize(&mut *conn, true).unwrap();
    assert_eq!(
        conn.query("SELECT locale FROM android_metadata", &[], 1, 1024)
            .unwrap()[0]
            .text(0, 1024)
            .unwrap(),
        "en_US"
    );
    conn.execute("CREATE TABLE sqlitex_extra(value)", &[])
        .unwrap();
    assert!(citizensdk::store::schema::initialize(&mut *conn, true).is_err());
}

#[test]
fn unavailable_android_pragma_is_distinct_from_a_failed_or_weakened_setting() {
    use {citizensdk::store::sqlite::Row, citizensdk::store::sqlite::Value};
    use citizensdk::error::ContractResult;
    struct Older<'a>(&'a mut dyn Connection);
    impl Connection for Older<'_> {
        fn execute(&mut self, sql: &str, values: &[Value]) -> ContractResult<u64> {
            if sql == "PRAGMA trusted_schema=OFF" {
                Ok(0)
            } else {
                self.0.execute(sql, values)
            }
        }
        fn query(
            &mut self,
            sql: &str,
            values: &[Value],
            rows: usize,
            bytes: usize,
        ) -> ContractResult<Vec<Row>> {
            if sql == "PRAGMA trusted_schema" {
                Ok(vec![])
            } else {
                self.0.query(sql, values, rows, bytes)
            }
        }
        fn scan(
            &mut self,
            sql: &str,
            values: &[Value],
            rows: usize,
            bytes: usize,
            visitor: &mut dyn FnMut(&Row) -> ContractResult<bool>,
        ) -> ContractResult<()> {
            self.0.scan(sql, values, rows, bytes, visitor)
        }
        fn begin(&mut self) -> ContractResult<()> {
            self.0.begin()
        }
        fn end(&mut self, commit: bool) -> ContractResult<()> {
            self.0.end(commit)
        }
        fn wal(&mut self) -> ContractResult<()> {
            self.0.wal()
        }
    }
    let db = db::Db::open();
    let mut conn = db.0.lock().unwrap();
    citizensdk::store::schema::initialize(&mut Older(&mut *conn), true).unwrap();
    assert!(citizensdk::store::schema::initialize(&mut Older(&mut *conn), false).is_err());
}

#[test]
fn existing_schema_and_cshr_records_are_read_without_rewrite() {
    let db = db::Db::open();
    let snapshot = ChainDatabaseSnapshot::new(
        7,
        Some(
            ExportedChainState::try_new(
                citizensdk::chain::assets::network("CN").unwrap().config.identity().clone(),
                1,
                FinalizedBlockRef::from_parts(Hash32::from_bytes([7; 32]), 17),
                vec![1, 2, 3],
            )
            .unwrap(),
        ),
    );
    let encoded = citizensdk::store::codec::encode_chain_database_snapshot(&snapshot).unwrap();
    {
        let mut conn = db.0.lock().unwrap();
        conn.execute("PRAGMA auto_vacuum=INCREMENTAL", &[]).unwrap();
        for sql in citizensdk::store::schema::STATEMENTS {
            conn.execute(sql, &[]).unwrap();
        }
        conn.execute("PRAGMA user_version=3", &[]).unwrap();
        conn.execute(
            "INSERT INTO chain VALUES(1,?)",
            &[Value::Blob(encoded.clone())],
        )
        .unwrap();
    }
    let store = PublicStore::new(db.clone());
    assert_eq!(
        block_on(ChainDatabaseStore::load(&store)).unwrap(),
        snapshot
    );
    let rows =
        db.0.lock()
            .unwrap()
            .query("SELECT record_data FROM chain", &[], 1, 524288)
            .unwrap();
    assert_eq!(rows[0].bytes(0, 524288).unwrap(), encoded);
}

#[test]
fn records_written_by_rust_are_readable_as_the_existing_cshr_sql_layout() {
    let db = db::Db::open();
    let store = PublicStore::new(db.clone());
    let record = db::record(3, 7, HistoryTransactionStatus::Pending);
    let weight = record.durable_weight_bytes();
    let index = TransactionHistoryIndex::try_new(1, 1, weight, 1, weight).unwrap();
    block_on(TransactionHistoryStore::compare_and_swap(
        &store,
        TransactionHistoryMutation::try_new(0, index, vec![], vec![record.clone()]).unwrap(),
    ))
    .unwrap();
    let rows =
        db.0.lock()
            .unwrap()
            .query("SELECT execution_id, record_data FROM entry", &[], 1, 33554432)
            .unwrap();
    assert_eq!(
        rows[0].text(0, 32).unwrap(),
        "03000000000000000000000000000000"
    );
    assert_eq!(
        citizensdk::store::codec::decode_transaction_execution_record(rows[0].bytes(1, 33554432).unwrap())
            .unwrap(),
        record
    );
}

#[test]
fn physical_tables_and_columns_are_exact_and_have_no_derived_keys() {
    use citizensdk::store::secure::Format;
    use citizensdk::store::secure::SecureStore;
    for format in [
        None,
        Some(Format::Device),
        Some(Format::Tpm),
        Some(Format::Cng),
    ] {
        let db = db::Db::open();
        let expected = if let Some(format) = format {
            block_on(WalletProfileStore::load(&SecureStore::with_format(citizensdk::chain::assets::network("CN").unwrap().config,
                db.clone(),
                format,
            )))
            .unwrap();
            if format == Format::Device {
                vec!["generation", "secret", "wallet"]
            } else {
                vec!["generation", "object", "secret", "wallet"]
            }
        } else {
            block_on(ChainDatabaseStore::load(&PublicStore::new(db.clone()))).unwrap();
            vec!["chain", "entry", "history", "runtime"]
        };
        let mut conn = db.0.lock().unwrap();
        let rows=conn.query("SELECT name FROM sqlite_master WHERE type='table' AND name NOT GLOB 'sqlite_*' ORDER BY name",&[],4,1024).unwrap();
        let names = rows
            .iter()
            .map(|r| r.text(0, 64).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(names, expected);
        for table in names {
            let rows = conn
                .query(&format!("PRAGMA table_info({table})"), &[], 16, 4096)
                .unwrap();
            let actual = rows
                .iter()
                .map(|r| r.text(1, 64).unwrap())
                .collect::<Vec<_>>();
            let columns: &[&str] = match table {
                "chain" => &["state_id", "record_data"],
                "wallet" => &["wallet_index", "record_data"],
                "runtime" => &["block_hash", "record_data"],
                "history" => &["state_id", "state_rev"],
                "entry" => &[
                    "execution_id",
                    "created_at",
                    "retention_terminal",
                    "chain_terminal",
                    "record_data",
                ],
                "secret" => &["record_key", "record_data"],
                "generation" => &[
                    "wallet_index",
                    "key_generation",
                    "key_state",
                    "operation_id",
                ],
                "object" if format == Some(Format::Cng) => &[
                    "wallet_index",
                    "key_generation",
                    "public_blob",
                    "object_name",
                ],
                "object" => &[
                    "wallet_index",
                    "key_generation",
                    "public_blob",
                    "private_blob",
                    "object_name",
                    "auth_salt",
                ],
                _ => panic!("unexpected physical table: {table}"),
            };
            assert_eq!(actual, columns, "{table} exact physical columns");
            if table == "generation" {
                assert_eq!(rows.len(), 4);
            }
            if table == "object" {
                assert_eq!(rows.len(), if format == Some(Format::Cng) { 4 } else { 6 });
            }
            if matches!(table, "chain" | "wallet" | "secret" | "history") {
                assert_eq!(rows.len(), 2);
            }
            if table == "entry" {
                assert_eq!(rows.len(), 5);
            }
        }
    }
}

#[test]
fn old_database_versions_are_rejected_without_migration() {
    for version in [1, 2] {
        let db = db::Db::open();
        {
            let mut connection = db.0.lock().unwrap();
            connection.execute("CREATE TABLE chain(id INTEGER PRIMARY KEY, data BLOB NOT NULL)", &[]).unwrap();
            connection.execute(&format!("PRAGMA user_version={version}"), &[]).unwrap();
            assert!(citizensdk::store::schema::initialize(&mut *connection, false).is_err());
            assert_eq!(connection.query("PRAGMA user_version", &[], 1, 64).unwrap()[0].integer(0,0,3).unwrap(),version);
            assert_eq!(connection.query("SELECT count(*) FROM pragma_table_info('chain') WHERE name IN ('id','data')", &[], 1, 64).unwrap()[0].integer(0,0,2).unwrap(),2);
        }
    }
    let db = db::Db::open();
    {
        let mut connection=db.0.lock().unwrap();
        connection.execute("CREATE TABLE wallet(wallet_index INTEGER PRIMARY KEY, data BLOB NOT NULL)",&[]).unwrap();
        connection.execute("PRAGMA user_version=1",&[]).unwrap();
    }
    let store=citizensdk::store::secure::SecureStore::with_format(citizensdk::chain::assets::network("CN").unwrap().config, db.clone(),citizensdk::store::secure::Format::Device);
    assert!(block_on(WalletProfileStore::load(&store)).is_err());
    assert_eq!(db.0.lock().unwrap().query("PRAGMA user_version",&[],1,64).unwrap()[0].integer(0,0,2).unwrap(),1);
}

#[test]
fn peer_commit_between_schema_reads_is_not_an_old_database() {
    use citizensdk::store::sqlite::Row;
    struct Interleaved<'a> { connection: &'a mut dyn Connection, peer: &'a db::Db, committed: bool }
    impl Connection for Interleaved<'_> {
        fn execute(&mut self, sql: &str, values: &[Value]) -> ContractResult<u64> { self.connection.execute(sql,values) }
        fn query(&mut self, sql: &str, values: &[Value], rows: usize, bytes: usize) -> ContractResult<Vec<Row>> {
            let result=self.connection.query(sql,values,rows,bytes)?;
            if sql == "PRAGMA user_version" && !self.committed {
                self.committed=true;
                citizensdk::store::schema::initialize(&mut *self.peer.0.lock().unwrap(),false)?;
            }
            Ok(result)
        }
        fn scan(&mut self,sql:&str,values:&[Value],rows:usize,bytes:usize,visitor:&mut dyn FnMut(&Row)->ContractResult<bool>) -> ContractResult<()> { self.connection.scan(sql,values,rows,bytes,visitor) }
        fn begin(&mut self) -> ContractResult<()> { self.connection.begin() }
        fn end(&mut self,commit:bool) -> ContractResult<()> { self.connection.end(commit) }
        fn wal(&mut self) -> ContractResult<()> { self.connection.wal() }
    }
    let directory=std::env::temp_dir().join(format!("citizensdk-schema-read-{}",std::process::id()));
    std::fs::create_dir(&directory).unwrap();
    let path=std::ffi::CString::new(directory.join("state.sqlite3").to_str().unwrap()).unwrap();
    {
        let first=db::Db::named(&path); let peer=db::Db::named(&path);
        let mut connection=first.0.lock().unwrap();
        let mut interleaved=Interleaved {connection:&mut *connection,peer:&peer,committed:false};
        citizensdk::store::schema::initialize(&mut interleaved,false).unwrap();
        assert!(interleaved.committed);
        assert_eq!(connection.query("PRAGMA user_version",&[],1,64).unwrap()[0].integer(0,0,10).unwrap(),3);
    }
    std::fs::remove_dir_all(directory).unwrap();
}
