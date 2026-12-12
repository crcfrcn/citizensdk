// 归并同功能Apple SDK声明与实现，保持原接口、访问边界和资源生命周期。 / The declaration and implementation of Apple SDK with the same function, maintaining the original interface, access boundary and resource lifecycle.

// 实现Apple数据库资源和系统文件锁，将记录及事务策略交由Rust。 / Implement Apple database resources and system file locks, leaving record and transaction policies to Rust.

import Foundation
internal import CitizenSDKInternal
import SQLite3
import Darwin
import OSLog

private enum TransferDiagnostics {
    static let enabled = ProcessInfo.processInfo.environment["CITIZENSDK_TRANSACTION_DIAGNOSTICS"] == "1"

    static func transferID(in request: Data) -> String? {
        guard enabled, let json = try? JSONSerialization.jsonObject(with: request) as? [String: Any],
              let id = json["transferId"] as? String,
              id.range(of: "^0x[0-9a-f]{32}$", options: .regularExpression) != nil else { return nil }
        return id
    }

    static func event(_ stage: String, _ fields: @autoclosure () -> String) {
        guard enabled else { return }
        let now = UInt64(Date().timeIntervalSince1970 * 1_000_000)
        try? FileHandle.standardError.write(contentsOf: Data(
            "CITIZENSDK_APPLE_TX_DIAG at_us=\(now) stage=\(stage) \(fields())\n".utf8
        ))
    }

    static func measure<T>(_ stage: String, _ fields: @autoclosure () -> String, _ run: () throws -> T) rethrows -> T {
        guard enabled else { return try run() }
        let fields = fields()
        let start = DispatchTime.now().uptimeNanoseconds
        event(stage, "phase=start \(fields)")
        var succeeded = false
        defer {
            let elapsed = (DispatchTime.now().uptimeNanoseconds - start) / 1_000
            event(stage, "phase=end elapsed_us=\(elapsed) success=\(succeeded) \(fields)")
        }
        let value = try run()
        succeeded = true
        return value
    }
}

private final class VaultLockRegistry: @unchecked Sendable {
    private let guardLock = NSLock()
    private var locks: [String: NSLock] = [:]

    func lock(for path: String) -> NSLock {
        guardLock.lock()
        defer { guardLock.unlock() }
        if let existing = locks[path] { return existing }
        let created = NSLock()
        locks[path] = created
        return created
    }
}



/// SQLite资源与系统文件锁；schema、SQL、记录解释和事务策略归Rust。 / SQLite resources and system file locks; Rust owns schema, SQL, record interpretation, and transaction policy.
internal final class Database: @unchecked Sendable {
    private static let vaultLockRegistry=VaultLockRegistry()
    private let secure: Bool
    private let vaultLockFile: URL
    private let vaultProcessLock: NSLock
    private let directory: URL
    private let lock = NSLock()
    private var owner: SQLite?
    private var failed = false
    fileprivate var active: OpaquePointer?
    init(directory: URL, secure: Bool = false) { self.directory=directory;self.secure=secure;vaultLockFile=directory.appendingPathComponent("vault.lock");vaultProcessLock=Self.vaultLockRegistry.lock(for:vaultLockFile.standardizedFileURL.path) }
    func config() -> citizensdk_store_v1_t {
        var value = citizensdk_store_v1_t()
        value.struct_size = UInt32(MemoryLayout<citizensdk_store_v1_t>.size)
        value.abi_version = CITIZENSDK_ABI_VERSION; value.context = Unmanaged.passUnretained(self).toOpaque()
        value.run = databaseRun; value.execute = databaseExecute; value.query = databaseQuery
        value.begin = databaseBegin; value.end = databaseEnd; value.wal = databaseWal
        return value
    }
    fileprivate func run(_ job: citizensdk_store_job_t?, _ context: UnsafeMutableRawPointer?) throws -> Int32 {
        lock.lock(); defer { lock.unlock() }
        guard !failed else { throw databaseError() }
        guard let job else { throw CitizenSDKError(.invalidArgument, "SQLite job is missing") }
        if owner == nil { owner = try SQLite(directory: directory, fileName: secure ? "secure-state.sqlite3" : "public-state.sqlite3", secure: secure) }
        return try owner!.read { connection in
            active = connection; defer { active = nil }
            let code = job(context)
            if sqlite3_get_autocommit(connection) == 0 {
                failed = true; owner!.close()
                throw databaseError()
            }
            return code
        }
    }
    func withVaultLock<T>(_ body: () throws -> T) throws -> T {
        _ = try run({ _ in 0 },nil)
        vaultProcessLock.lock()
        defer { vaultProcessLock.unlock() }

        let descriptor = Darwin.open(vaultLockFile.path, O_CREAT | O_RDWR | O_NOFOLLOW,
                                     mode_t(S_IRUSR | S_IWUSR))
        guard descriptor >= 0 else {
            throw CitizenSDKError(.storage, "vault lock could not be opened")
        }
        defer { _ = Darwin.close(descriptor) }

        var status = stat()
        guard fstat(descriptor, &status) == 0,
              (status.st_mode & mode_t(S_IFMT)) == mode_t(S_IFREG),
              status.st_nlink == 1 else {
            throw CitizenSDKError(.storage, "vault lock is not a private regular file")
        }
        while flock(descriptor, LOCK_EX) != 0 {
            if errno == EINTR { continue }
            throw CitizenSDKError(.storage, "vault lock could not be acquired")
        }
        defer { _ = flock(descriptor, LOCK_UN) }
        return try body()
    }

    func close() {lock.lock();defer{lock.unlock()};owner?.close();failed=true}
    private func key(_ index: UInt32,_ generation: Data) throws -> citizensdk_host_wallet_key_ref_v1_t {
        guard generation.count==16 else{throw CitizenSDKError(.invalidArgument,"vault generation length differs")}
        var value=citizensdk_host_wallet_key_ref_v1_t();value.struct_size=UInt32(MemoryLayout<citizensdk_host_wallet_key_ref_v1_t>.size);value.abi_version = CITIZENSDK_ABI_VERSION;value.wallet_index=index
        _ = withUnsafeMutableBytes(of:&value.generation.bytes){generation.copyBytes(to:$0)};return value
    }
    private func generation(_ action:UInt32,_ index:UInt32,_ generation:Data,_ operation:Data=Data(repeating:0,count:16)) throws -> Bool {
        guard operation.count==16 else{throw CitizenSDKError(.invalidArgument,"vault operation length differs")}
        var ref=try key(index,generation), op=citizensdk_host_id128_t(),resource=config();var result:UInt8=0
        _ = withUnsafeMutableBytes(of:&op.bytes){operation.copyBytes(to:$0)}
        try Checks.requireOK(citizensdk_store_generation(&resource,action,&ref,&op,&result),"Rust vault state failed");return result != 0
    }
    func ensureGeneration(walletIndex:UInt32,generation:Data,operationID:Data)throws->Bool {try self.generation(1,walletIndex,generation,operationID)}
    func isGenerationActive(walletIndex:UInt32,generation:Data)throws->Bool {try self.generation(2,walletIndex,generation)}
    func retireGeneration(walletIndex:UInt32,generation:Data,operationID:Data)throws {_ = try self.generation(4,walletIndex,generation,operationID)}
    func vaultGenerations()throws->[(UInt32,Data)] {
        var resource=config(),values=[citizensdk_host_wallet_key_ref_v1_t](repeating:citizensdk_host_wallet_key_ref_v1_t(),count:65536);var count:UInt64=0
        let code=values.withUnsafeMutableBufferPointer{citizensdk_store_generations(&resource,$0.baseAddress,UInt64($0.count),&count)}
        try Checks.requireOK(code,"Rust vault generation query failed");guard count<=65536 else{throw CitizenSDKError(.integrity,"vault generation count differs")}
        return values.prefix(Int(count)).map{value in let bytes=value.generation.bytes;return(value.wallet_index,withUnsafeBytes(of:bytes){Data($0)})}
    }

    fileprivate func prepare(_ sql: citizensdk_bytes_view_t, _ values: UnsafePointer<citizensdk_sql_value_t>?, _ count: UInt64) throws -> OpaquePointer {
        guard let active, let bytes=sql.data, sql.len > 0, sql.len <= 65536, count <= 16, count == 0 || values != nil else { throw databaseError() }
        let text=Data(bytes: bytes, count: Int(sql.len))
        guard !text.contains(0), let string=String(data: text, encoding: .utf8) else { throw databaseError() }
        var statement: OpaquePointer?
        let valid=string.withCString { pointer -> Bool in
            var tail: UnsafePointer<CChar>?
            return sqlite3_prepare_v2(active,pointer,-1,&statement,&tail) == SQLITE_OK && tail?.pointee == 0
        }
        guard valid, let statement else { if let statement { sqlite3_finalize(statement) }; throw databaseError() }
        do {
            guard sqlite3_bind_parameter_count(statement) == Int32(count) else { throw databaseError() }
            for i in 0..<Int(count) {
                let value=values![i]; guard value.reserved == 0 else { throw databaseError() }
                let index=Int32(i+1); let code: Int32
                switch value.kind {
                case 0: code=sqlite3_bind_null(statement,index)
                case 1: code=sqlite3_bind_int64(statement,index,value.integer)
                case 2,3:
                    guard value.bytes.len <= 33554432, value.bytes.len == 0 || value.bytes.data != nil else { throw databaseError() }
                    if value.kind == 2 {
                        if value.bytes.len == 0 { code="".withCString { sqlite3_bind_text(statement,index,$0,0,databaseTransient) } }
                        else { code=sqlite3_bind_text(statement,index,UnsafeRawPointer(value.bytes.data!).assumingMemoryBound(to: CChar.self),Int32(value.bytes.len),databaseTransient) }
                    } else if value.bytes.len == 0 { code=sqlite3_bind_zeroblob(statement,index,0) }
                    else { code=sqlite3_bind_blob(statement,index,value.bytes.data,Int32(value.bytes.len),databaseTransient) }
                default: throw databaseError()
                }
                guard code == SQLITE_OK else { throw databaseError() }
            }
            return statement
        } catch { sqlite3_finalize(statement); throw error }
    }
}
private let databaseTransient=unsafeBitCast(-1,to:sqlite3_destructor_type.self)
private func databaseError() -> CitizenSDKError { CitizenSDKError(.storage,"SQLite resource operation failed") }
private func database(_ context: UnsafeMutableRawPointer?) throws -> Database {
    guard let context else { throw databaseError() }; return Unmanaged<Database>.fromOpaque(context).takeUnretainedValue()
}
private func databaseProtect(_ body: () throws -> Int32) -> Int32 {
    do { return try body() } catch let error as CitizenSDKError { return error.code.rawValue } catch { return CitizenSDKErrorCode.internalFailure.rawValue }
}
private func databaseRun(_ context: UnsafeMutableRawPointer?, _ job: citizensdk_store_job_t?, _ jobContext: UnsafeMutableRawPointer?) -> Int32 {
    databaseProtect { try database(context).run(job,jobContext) }
}
private func databaseExecute(_ context: UnsafeMutableRawPointer?, _ sql: citizensdk_bytes_view_t, _ values: UnsafePointer<citizensdk_sql_value_t>?, _ count: UInt64, _ changes: UnsafeMutablePointer<UInt64>?) -> Int32 {
    databaseProtect {
        let db=try database(context); guard let changes else { throw databaseError() }
        let statement=try db.prepare(sql,values,count); defer { sqlite3_finalize(statement) }
        var code=sqlite3_step(statement); while code == SQLITE_ROW { code=sqlite3_step(statement) }
        guard code == SQLITE_DONE else { throw databaseError() }
        changes.pointee=UInt64(sqlite3_changes64(db.active)); return 0
    }
}
private func databaseQuery(_ context: UnsafeMutableRawPointer?, _ sql: citizensdk_bytes_view_t, _ values: UnsafePointer<citizensdk_sql_value_t>?, _ count: UInt64, _ maximum: UInt64, _ budget: UInt64, _ row: citizensdk_store_row_t?, _ rowContext: UnsafeMutableRawPointer?) -> Int32 {
    databaseProtect {
        let db=try database(context); guard let row, maximum <= 65537, budget <= 33554432 else { throw databaseError() }
        let statement=try db.prepare(sql,values,count); defer { sqlite3_finalize(statement) }
        var rows: UInt64=0
        while true {
            let code=sqlite3_step(statement); if try !SQLite.classifyStepCode(code,statement:statement) { return 0 }
            guard rows < maximum else { throw databaseError() }; rows += 1
            var remaining=budget
            let columns=Int(sqlite3_column_count(statement)); guard columns <= 64 else { throw databaseError() }
            var cells=[citizensdk_sql_value_t](repeating: citizensdk_sql_value_t(), count: columns)
            for i in 0..<columns {
                let column=Int32(i)
                switch sqlite3_column_type(statement,column) {
                case SQLITE_NULL: cells[i].kind=0
                case SQLITE_INTEGER: cells[i].kind=1; cells[i].integer=sqlite3_column_int64(statement,column)
                case SQLITE_TEXT,SQLITE_BLOB:
                    cells[i].kind=sqlite3_column_type(statement,column) == SQLITE_TEXT ? 2 : 3
                    let size=sqlite3_column_bytes(statement,column); guard size >= 0, UInt64(size) <= remaining else { throw databaseError() }
                    remaining -= UInt64(size); cells[i].bytes.len=UInt64(size)
                    cells[i].bytes.data=sqlite3_column_blob(statement,column)?.assumingMemoryBound(to: UInt8.self)
                    guard size == 0 || cells[i].bytes.data != nil else { throw databaseError() }
                default: throw databaseError()
                }
            }
            let result=cells.withUnsafeBufferPointer { row(rowContext,$0.baseAddress,UInt64($0.count)) }
            if result != 0 { return result }
        }
    }
}
private func databaseCommand(_ context: UnsafeMutableRawPointer?, _ sql: String) -> Int32 {
    databaseProtect { let db=try database(context); guard let active=db.active else { throw databaseError() }; try SQLite.execute(active,sql); return 0 }
}
private func databaseBegin(_ context: UnsafeMutableRawPointer?) -> Int32 { databaseCommand(context,"BEGIN IMMEDIATE") }
private func databaseEnd(_ context: UnsafeMutableRawPointer?, _ commit: UInt8) -> Int32 {
    guard commit <= 1 else { return CitizenSDKErrorCode.invalidArgument.rawValue }
    return databaseCommand(context,commit == 1 ? "COMMIT" : "ROLLBACK")
}
private func databaseWal(_ context: UnsafeMutableRawPointer?) -> Int32 {
    databaseProtect {
        let db=try database(context); guard let active=db.active else { throw databaseError() }
        try SQLite.wal(active)
        return 0
    }
}

// 提供Apple SQLite连接及文件保护，将耐久和CAS规则交由Rust。 / Provide Apple SQLite connection and file protection, and hand over durability and CAS rules to Rust.


/// SQLite连接和Apple文件保护；耐久策略与CAS由Rust Store执行。 / SQLite connection and Apple file protection; durability policy and CAS are executed by Rust Store.
internal class SQLite {
    static func wal(_ active:OpaquePointer) throws {
        let setting=try SQLite.prepare(active,"PRAGMA busy_timeout")
        guard sqlite3_step(setting) == SQLITE_ROW else { sqlite3_finalize(setting); throw databaseError() }
        let budget=sqlite3_column_int(setting,0)
        let settingResult=sqlite3_step(setting); sqlite3_finalize(setting)
        guard budget >= 0, settingResult == SQLITE_DONE else { throw databaseError() }
        defer { sqlite3_busy_timeout(active,budget) }
        let deadline=DispatchTime.now().uptimeNanoseconds + UInt64(budget)*1_000_000
        while true {
            let now=DispatchTime.now().uptimeNanoseconds
            let remaining=Int32(min(UInt64(Int32.max),(deadline > now ? deadline-now : 0)/1_000_000))
            guard sqlite3_busy_timeout(active,remaining) == SQLITE_OK else { throw databaseError() }
            var statement:OpaquePointer?
            var code=sqlite3_prepare_v2(active,"PRAGMA journal_mode=WAL",-1,&statement,nil)
            if code == SQLITE_OK {
                code=sqlite3_step(statement)
                if code == SQLITE_DONE { sqlite3_finalize(statement); throw databaseError() }
                if code == SQLITE_ROW {
                    guard let text=sqlite3_column_text(statement,0),String(cString:text) == "wal" else {
                        sqlite3_finalize(statement); throw databaseError()
                    }
                    code=sqlite3_step(statement)
                }
            }
            sqlite3_finalize(statement)
            if code == SQLITE_DONE { return }
            guard code & 0xff == SQLITE_BUSY,sqlite3_get_autocommit(active) != 0,
                  DispatchTime.now().uptimeNanoseconds < deadline else { throw databaseError() }
            Thread.sleep(forTimeInterval:0.001)
        }
    }

    private let lock = NSRecursiveLock()
    private var database: OpaquePointer?

    init(directory:URL,fileName:String,secure:Bool) throws {
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        var mutableDirectory = directory
        try? mutableDirectory.setResourceValues(values)

#if os(iOS)
        try ApplePlatform.protectStore(at: directory, secure: secure)
#endif

        let file = directory.appendingPathComponent(fileName, isDirectory: false)
        var opened: OpaquePointer?
        guard sqlite3_open_v2(file.path, &opened,
                              SQLITE_OPEN_CREATE | SQLITE_OPEN_READWRITE | SQLITE_OPEN_FULLMUTEX,
                              nil) == SQLITE_OK, let opened else {
            if let opened { sqlite3_close_v2(opened) }
            throw CitizenSDKError(.storage, "CitizenSDK could not open its state store")
        }
        database = opened
#if os(iOS)
        do {
            try ApplePlatform.protectStore(at: file, secure: secure)
        } catch {sqlite3_close_v2(opened);database=nil;throw error}
#endif
    }

    deinit { close() }

    func close() {
        lock.lock(); defer { lock.unlock() }
        if let database { sqlite3_close_v2(database); self.database = nil }
    }

    func read<T>(_ body: (OpaquePointer) throws -> T) throws -> T {
        lock.lock(); defer { lock.unlock() }
        guard let database else { throw CitizenSDKError(.storage, "CitizenSDK state store is closed") }
        return try body(database)
    }

    static func execute(_ database: OpaquePointer, _ sql: String) throws {
        guard sqlite3_exec(database, sql, nil, nil, nil) == SQLITE_OK else {
            throw storageError(database)
        }
    }

    static func prepare(_ database: OpaquePointer, _ sql: String) throws -> OpaquePointer {
        var statement: OpaquePointer?
        guard sqlite3_prepare_v2(database, sql, -1, &statement, nil) == SQLITE_OK, let statement else {
            throw storageError(database)
        }
        return statement
    }

    /// 区分合法的结果结束与 BUSY/IO/CORRUPT。若把所有非 ROW 都视为不存在，失败读取就可能变成破坏性的首次写入 CAS。
    /// Distinguishes a legitimate end-of-result from BUSY/IO/CORRUPT. Treating
    /// every non-ROW as absence would let a failed read become a destructive
    /// first-write CAS.
    static func stepRowOrDone(_ statement: OpaquePointer) throws -> Bool {
        try classifyStepCode(sqlite3_step(statement), statement: statement)
    }

    /// 保留为一个共享分类器，因此每家商店及其阴性测试都使用 完全相同的ROW/DONE/错误合同。 声明提供在 生产以保留SQLite的诊断；当测试可能会省略它 证明BUSY、ERROR和CORRUPT永远不会“不在”。
    /// Kept as one shared classifier so every store and its negative tests use
    /// exactly the same ROW/DONE/error contract. A statement is supplied in
    /// production to preserve SQLite's diagnostic; tests may omit it when
    /// proving that BUSY, ERROR and CORRUPT can never become “absent”.
    static func classifyStepCode(_ code: Int32, statement: OpaquePointer? = nil) throws -> Bool {
        switch code {
        case SQLITE_ROW: return true
        case SQLITE_DONE: return false
        default:
            if let statement { throw bindError(statement) }
            throw CitizenSDKError(.storage, "CitizenSDK SQLite step failed")
        }
    }

    private static func storageError(_ database: OpaquePointer) -> CitizenSDKError {
        CitizenSDKError(.storage, String(cString: sqlite3_errmsg(database)))
    }

    private static func bindError(_ statement: OpaquePointer) -> CitizenSDKError {
        guard let database = sqlite3_db_handle(statement) else {
            return CitizenSDKError(.storage, "CitizenSDK SQLite bind failed")
        }
        return storageError(database)
    }
}
// 归并同功能Apple SDK声明与实现，保持原接口、访问边界和资源生命周期。 / The declaration and implementation of Apple SDK with the same function, maintaining the original interface, access boundary and resource lifecycle.

// 按实例模块装配Apple数据库和系统金库回调，管理资源借用生命周期。 / Assemble Apple database and system vault callback by instance module, and manage resources to borrow lifecycle.


/// 按模块拥有公共SQLite资源、安全存储与 KEK/DEK 金库，不创建未选择的系统资源。 / Have public SQLite resources, secure storage and KEK/DEK vaults by module, and do not create unselected system resources.
/// 核心在创建时复制回调表；上下文借用和已打开资源一直存活到核心成功销毁。 / The kernel copies the callback table when it is created; context borrowing and open resources survive until the kernel is successfully destroyed.
internal final class Host {
    private let modules: CitizenSDKModules
    private let base: URL
    private let storageLease:UInt64
    let scope:String
    let keyNamespace:String
    private let applicationID: String
    private let resourceLock = NSRecursiveLock()
    private let database: Database
    private let secureDatabase: Database
    private var vaultValue: Vault?
    private var walletPrompt = Vault.defaultPrompt

    func setWalletPrompt(_ value: Vault.Prompt) {
        resourceLock.lock(); defer { resourceLock.unlock() }
        walletPrompt = value
        vaultValue?.setPrompt(value)
    }
    private var privateKeyAuthentications: [UInt64: Bool] = [:]
    private var vaultVTable = citizensdk_host_secret_vault_v1_t()

    init(root: URL? = nil, applicationID: String? = Bundle.main.bundleIdentifier,
         modules: CitizenSDKModules = .full,network:CitizenNetwork? = nil) throws {
        // 构造仅保存身份和路径，不创建文件、不探测硬件；核心先校验模块，再调用所需资源。 / The construction only saves the identity and path, does not create files and does not detect the hardware; the core first checks the module, and then calls the required resources.
        self.applicationID = try RecordKey.applicationID(applicationID)
        let original=try root ?? Self.defaultRoot(applicationID:self.applicationID)
        var lease:UInt64=0
        if let network {
        try Core.withViews([Data(network.countryCode.utf8),network.data,Data(original.resolvingSymlinksInPath().path.utf8)]) { views in
            try Checks.requireOK(citizensdk_storage_open(views[0],views[1],views[2],root == nil ? 0:1,modules.rawValue,&lease),"SDK空间认领失败")
        }
        do {
            let value=try networkOutput { citizensdk_storage_info(lease,$0,$1,$2) }
            guard let info=try JSONSerialization.jsonObject(with:value) as? [String:Any],let path=info["path"] as? String,
                  let scope=info["scope"] as? String,let legacy=info["legacy"] as? Bool else {throw CitizenSDKError(.integrity,"空间信息无效")}
            self.base=URL(fileURLWithPath:path,isDirectory:true);self.scope=scope
            self.keyNamespace=legacy ? "":scope.replacingOccurrences(of:"/",with:"_")
            self.storageLease=lease
        } catch { _=citizensdk_storage_close(lease);throw error }
        } else {
            guard !modules.contains(.chain) && !modules.usesSecrets else {throw CitizenSDKError(.invalidArgument,"网络快照缺失")}
            self.base=original;self.scope="";self.keyNamespace="";self.storageLease=0
        }
        self.modules = modules
        database = Database(directory: base.appendingPathComponent("public", isDirectory: true))
        secureDatabase = Database(directory: base.appendingPathComponent("secure", isDirectory: true),secure:true)
        configureVTables()
    }

    deinit {
        database.close();secureDatabase.close();if storageLease != 0 {_=citizensdk_storage_close(storageLease)}
    }

    private func vault() throws -> Vault {
        resourceLock.lock(); defer { resourceLock.unlock() }
        if let value = vaultValue { return value }
        let value = try Vault(secureStore: secureDatabase, applicationID: applicationID,namespace:keyNamespace, prompt: walletPrompt)
        vaultValue = value
        return value
    }

    func isAuthenticationActive(_ operationID: UInt64) -> Bool {
        resourceLock.lock()
        let allowed = privateKeyAuthentications[operationID] == false
        let value = vaultValue
        resourceLock.unlock()
        return allowed && (value?.isAuthenticationActive(operationID) ?? false)
    }
    func cancelAuthentication(_ operationID: UInt64) {
        resourceLock.lock()
        guard privateKeyAuthentications[operationID] != nil else { resourceLock.unlock(); return }
        privateKeyAuthentications[operationID] = true
        let value = vaultValue
        resourceLock.unlock()
        value?.cancelAuthentication(operationID)
    }
    func registerPrivateKeyAuthentication(_ operationID: UInt64) -> Int32 {
        resourceLock.lock(); defer { resourceLock.unlock() }
        guard operationID != 0, privateKeyAuthentications[operationID] == nil else { return CitizenSDKErrorCode.integrity.rawValue }
        privateKeyAuthentications[operationID] = false
        return 0
    }
    func releasePrivateKeyAuthentication(_ operationID: UInt64) {
        resourceLock.lock()
        privateKeyAuthentications.removeValue(forKey: operationID)
        let value = vaultValue
        resourceLock.unlock()
        value?.releasePrivateKeyAuthentication(operationID)
    }

    func withStores<T>(_ body:(UnsafePointer<citizensdk_stores_v1_t>)->T)->T {
      return Core.withViews([Data(scope.utf8)]) { views in
      var publicConfig=database.config(),secureConfig=secureDatabase.config()
      return withUnsafePointer(to:&publicConfig){publicPointer in withUnsafePointer(to:&secureConfig){securePointer in withUnsafePointer(to:&vaultVTable){vaultPointer in
        var stores=citizensdk_stores_v1_t();stores.struct_size=UInt32(MemoryLayout<citizensdk_stores_v1_t>.size);stores.abi_version = CITIZENSDK_ABI_VERSION;stores.scope=views[0]
        stores.public_store=modules.contains(.chain) ? publicPointer : nil;stores.secure_store=modules.usesSecrets ? securePointer : nil;stores.secret_vault=modules.usesSecrets ? vaultPointer : nil
        return withUnsafePointer(to:&stores,body)
      }}}
      }
    }



    func hasAnyWalletKey(_ walletIndex: UInt32) throws -> Bool { try vault().hasAnyWalletKey(walletIndex: walletIndex) }

    private func configureVTables() {
        let context = Unmanaged.passUnretained(self).toOpaque()
        vaultVTable.struct_size = UInt32(MemoryLayout<citizensdk_host_secret_vault_v1_t>.size)
        vaultVTable.abi_version = CITIZENSDK_ABI_VERSION
        vaultVTable.context = context
        vaultVTable.availability = CitizenSDK.vaultAvailability
        vaultVTable.ensure_wallet_kek = CitizenSDK.vaultEnsure
        vaultVTable.has_wallet_kek = CitizenSDK.vaultHas
        vaultVTable.wrap_dek = CitizenSDK.vaultWrap
        vaultVTable.unwrap_dek = CitizenSDK.vaultUnwrap
        vaultVTable.retire_wallet_kek = CitizenSDK.vaultRetire
        vaultVTable.authorize_add_accounts = vaultAuthorize
        vaultVTable.has_any_wallet_key = walletKeyPresence
    }

    static func storageRoot(applicationSupport: URL, applicationID: String?) throws -> URL {
        let applicationID = try RecordKey.applicationID(applicationID)
        return applicationSupport.appendingPathComponent(applicationID, isDirectory: true)
            .appendingPathComponent("citizensdk", isDirectory: true)
    }

    private static func defaultRoot(applicationID: String) throws -> URL {
        guard let applicationSupport = FileManager.default.urls(for: .applicationSupportDirectory,
                                                                 in: .userDomainMask).first else {
            throw CitizenSDKError(.storage, "Apple application-support directory is unavailable")
        }
        // 沙盒外的 macOS Application Support 由同用户共享，必须先按宿主分区。 / macOS Application Support outside the sandbox is shared with the same user and must be partitioned by host first.
        let root = try storageRoot(applicationSupport: applicationSupport, applicationID: applicationID)
        return root
    }

    fileprivate func vaultAvailability() -> VaultAvailability { (try? vault().availability()) ?? .unavailable }
    fileprivate func vaultEnsure(_ key: WalletKey, operationID: Data) throws {
        try vault().ensureWalletKEK(walletIndex: key.walletIndex, generation: key.generation,
                                  provisioningOperationID: operationID)
    }
    fileprivate func vaultHas(_ key: WalletKey) throws -> Bool {
        try vault().hasWalletKEK(walletIndex: key.walletIndex, generation: key.generation)
    }
    fileprivate func vaultWrap(_ key: WalletKey, operationID: Data,
                               plaintext: UnsafeRawBufferPointer) throws -> Data {
        try vault().wrapDEK(walletIndex: key.walletIndex, generation: key.generation,
                          provisioningOperationID: operationID, plaintext: plaintext)
    }
    fileprivate func vaultAuthorizeAddAccounts(hostOperationID: UInt64, key: WalletKey,
        operationID: Data, completion: @escaping (CitizenSDKErrorCode) -> Void) throws {
        try vault().authorizeAddAccounts(operationID: hostOperationID, walletIndex: key.walletIndex,
            generation: key.generation, provisioningOperationID: operationID, completion: completion)
    }
    fileprivate func vaultUnwrap(hostOperationID: UInt64, key: WalletKey,
                                 wrapped: Data, output: UnsafeMutableRawBufferPointer,
                                 completion: @escaping (CitizenSDKErrorCode) -> Void) throws {
        // 持有短资源锁完成实际 Vault 的登记，防止取消落在“已通知但尚未派发”的窗口。 / Hold the short resource lock to complete the registration of the actual Vault to prevent the cancellation from falling into the window of "notified but not yet distributed".
        resourceLock.lock(); defer { resourceLock.unlock() }
        guard privateKeyAuthentications[hostOperationID] != true else {
            throw CitizenSDKError(.authenticationCancelled, "private key authentication was cancelled")
        }
        try vault().unwrapDEK(operationID: hostOperationID, walletIndex: key.walletIndex,
                            generation: key.generation, wrapped: wrapped, output: output,
                            completion: completion)
    }
    fileprivate func vaultRetire(_ key: WalletKey, operationID: Data) throws {
        try vault().retireWalletKEK(walletIndex: key.walletIndex, generation: key.generation,
                                  cleanupOperationID: operationID)
    }
}

fileprivate struct WalletKey {
    let walletIndex: UInt32
    let generation: Data
}



private func getHost(_ context: UnsafeMutableRawPointer?) -> Host? {
    context.map { Unmanaged<Host>.fromOpaque($0).takeUnretainedValue() }
}

private func getData(_ view: citizensdk_bytes_view_t) throws -> Data {
    if view.len == 0 { return Data() }
    guard let data = view.data, view.len <= UInt64(Int.max) else {
        throw CitizenSDKError(.invalidArgument, "host byte view is malformed")
    }
    return Data(bytes: data, count: Int(view.len))
}

private func fixedData<T>(_ value: T, count: Int) -> Data {
    withUnsafeBytes(of: value) { Data($0.prefix(count)) }
}

private func getWalletKey(_ value: citizensdk_host_wallet_key_ref_v1_t) throws -> WalletKey {
    try Checks.require(value.struct_size >= UInt32(MemoryLayout<citizensdk_host_wallet_key_ref_v1_t>.size) && value.abi_version == CITIZENSDK_ABI_VERSION,
                                 "wallet key reference ABI is invalid")
    return WalletKey(walletIndex: value.wallet_index,
                                   generation: fixedData(value.generation.bytes, count: 16))
}




private func completeStatus(_ operationID: UInt64, _ sdkContext: UnsafeMutableRawPointer?,
                                      _ completion: citizensdk_host_status_completion_v1_t?,
                                      _ code: CitizenSDKErrorCode) {
    var result = citizensdk_host_status_result_v1_t()
    result.struct_size = UInt32(MemoryLayout<citizensdk_host_status_result_v1_t>.size)
    result.abi_version = CITIZENSDK_ABI_VERSION
    result.host_operation_id = operationID
    result.error_code = code.rawValue
    completion?(sdkContext, &result)
}

private func errorCode(_ error: Error) -> Int32 {
    (error as? CitizenSDKError)?.code.rawValue ?? CitizenSDKErrorCode.storage.rawValue
}


private func walletKeyPresence(_ context: UnsafeMutableRawPointer?, _ operationID: UInt64,
    _ walletIndex: UInt32, _ sdkContext: UnsafeMutableRawPointer?,
    _ completion: citizensdk_host_bool_completion_v1_t?) -> Int32 {
    guard let host = getHost(context), completion != nil else { return CitizenSDKErrorCode.invalidArgument.rawValue }
    do {
        var result = citizensdk_host_bool_result_v1_t()
        result.struct_size = UInt32(MemoryLayout<citizensdk_host_bool_result_v1_t>.size)
        result.abi_version = CITIZENSDK_ABI_VERSION; result.host_operation_id = operationID; result.error_code = 0
        result.value = try host.hasAnyWalletKey(walletIndex) ? 1 : 0
        completion?(sdkContext, &result); return 0
    } catch { return errorCode(error) }
}

private func vaultAvailability(_ context: UnsafeMutableRawPointer?, _ operationID: UInt64,
                                         _ sdkContext: UnsafeMutableRawPointer?,
                                         _ completion: citizensdk_host_vault_availability_completion_v1_t?) -> Int32 {
    guard let host = getHost(context), completion != nil else { return CitizenSDKErrorCode.invalidArgument.rawValue }
    var result = citizensdk_host_vault_availability_result_v1_t()
    result.struct_size = UInt32(MemoryLayout<citizensdk_host_vault_availability_result_v1_t>.size)
    result.abi_version = CITIZENSDK_ABI_VERSION
    result.host_operation_id = operationID
    result.error_code = 0
    result.availability = host.vaultAvailability().rawValue
    completion?(sdkContext, &result)
    return 0
}

private func vaultEnsure(_ context: UnsafeMutableRawPointer?, _ operationID: UInt64,
                                   _ wallet: citizensdk_host_wallet_key_ref_v1_t,
                                   _ provisioning: citizensdk_host_id128_t,
                                   _ sdkContext: UnsafeMutableRawPointer?,
                                   _ completion: citizensdk_host_status_completion_v1_t?) -> Int32 {
    guard let host = getHost(context), completion != nil else { return CitizenSDKErrorCode.invalidArgument.rawValue }
    do { try host.vaultEnsure(getWalletKey(wallet), operationID: fixedData(provisioning.bytes, count: 16)); completeStatus(operationID, sdkContext, completion, .ok); return 0 }
    catch { return errorCode(error) }
}

private func vaultHas(_ context: UnsafeMutableRawPointer?, _ operationID: UInt64,
                                _ wallet: citizensdk_host_wallet_key_ref_v1_t,
                                _ sdkContext: UnsafeMutableRawPointer?,
                                _ completion: citizensdk_host_bool_completion_v1_t?) -> Int32 {
    guard let host = getHost(context), completion != nil else { return CitizenSDKErrorCode.invalidArgument.rawValue }
    do {
        var result = citizensdk_host_bool_result_v1_t()
        result.struct_size = UInt32(MemoryLayout<citizensdk_host_bool_result_v1_t>.size)
        result.abi_version = CITIZENSDK_ABI_VERSION
        result.host_operation_id = operationID
        result.error_code = 0
        result.value = try host.vaultHas(getWalletKey(wallet)) ? 1 : 0
        completion?(sdkContext, &result); return 0
    } catch { return errorCode(error) }
}

private func vaultWrap(_ context: UnsafeMutableRawPointer?, _ operationID: UInt64,
                                 _ wallet: citizensdk_host_wallet_key_ref_v1_t,
                                 _ provisioning: citizensdk_host_id128_t,
                                 _ plaintext: citizensdk_bytes_view_t,
                                 _ sdkContext: UnsafeMutableRawPointer?,
                                 _ completion: citizensdk_host_bytes_completion_v1_t?) -> Int32 {
    guard let host = getHost(context), let pointer = plaintext.data,
          plaintext.len == 32, completion != nil else { return CitizenSDKErrorCode.invalidArgument.rawValue }
    do {
        let wrapped = try host.vaultWrap(getWalletKey(wallet),
                                         operationID: fixedData(provisioning.bytes, count: 16),
                                         plaintext: UnsafeRawBufferPointer(start: pointer, count: 32))
        var result = citizensdk_host_bytes_result_v1_t()
        result.struct_size = UInt32(MemoryLayout<citizensdk_host_bytes_result_v1_t>.size)
        result.abi_version = CITIZENSDK_ABI_VERSION
        result.host_operation_id = operationID
        result.error_code = 0
        result.kind = CITIZENSDK_HOST_BYTES_WRAPPED_DEK
        wrapped.withUnsafeBytes { bytes in
            result.bytes.data = bytes.bindMemory(to: UInt8.self).baseAddress
            result.bytes.len = UInt64(bytes.count)
            completion?(sdkContext, &result)
        }
        return 0
    } catch { return errorCode(error) }
}

private func vaultUnwrap(_ context: UnsafeMutableRawPointer?, _ operationID: UInt64,
                                   _ wallet: citizensdk_host_wallet_key_ref_v1_t,
                                   _ wrapped: citizensdk_bytes_view_t,
                                   _ output: citizensdk_mutable_bytes_view_t,
                                   _ sdkContext: UnsafeMutableRawPointer?,
                                   _ completion: citizensdk_host_status_completion_v1_t?) -> Int32 {
    guard let host = getHost(context), let outputPointer = output.data,
          output.len == 32, completion != nil else { return CitizenSDKErrorCode.invalidArgument.rawValue }
    do {
        try host.vaultUnwrap(
            hostOperationID: operationID,
            key: getWalletKey(wallet),
            wrapped: getData(wrapped),
            output: UnsafeMutableRawBufferPointer(start: outputPointer, count: 32)
        ) { code in
            TransferDiagnostics.event("apple_vault_complete", "host_operation_id=\(operationID) code=\(code.rawValue)")
            completeStatus(operationID, sdkContext, completion, code)
        }
        return 0
    } catch { return errorCode(error) }
}

private func vaultAuthorize(_ context: UnsafeMutableRawPointer?, _ operationID: UInt64,
    _ wallet: citizensdk_host_wallet_key_ref_v1_t, _ provisioning: citizensdk_host_id128_t,
    _ sdkContext: UnsafeMutableRawPointer?, _ completion: citizensdk_host_status_completion_v1_t?) -> Int32 {
    guard let host = getHost(context), completion != nil else { return CitizenSDKErrorCode.invalidArgument.rawValue }
    do {
        try host.vaultAuthorizeAddAccounts(hostOperationID: operationID, key: getWalletKey(wallet),
            operationID: fixedData(provisioning.bytes, count: 16)) {
                code in completeStatus(operationID, sdkContext, completion, code)
            }
        return 0
    } catch { return errorCode(error) }
}

private func vaultRetire(_ context: UnsafeMutableRawPointer?, _ operationID: UInt64,
                                   _ wallet: citizensdk_host_wallet_key_ref_v1_t,
                                   _ cleanup: citizensdk_host_id128_t,
                                   _ sdkContext: UnsafeMutableRawPointer?,
                                   _ completion: citizensdk_host_status_completion_v1_t?) -> Int32 {
    guard let host = getHost(context), completion != nil else { return CitizenSDKErrorCode.invalidArgument.rawValue }
    do { try host.vaultRetire(getWalletKey(wallet), operationID: fixedData(cleanup.bytes, count: 16)); completeStatus(operationID, sdkContext, completion, .ok); return 0 }
    catch { return errorCode(error) }
}

// 从正式Apple框架Bundle定位唯一链信任资产。 / Position the unique chain of trust assets from the official Apple framework Bundle.


internal enum Assets {
    static func load(countryCode:String,bundle:Bundle=Bundle(for:BundleMarker.self)) throws -> Data {
        guard countryCode.range(of:"^[A-Z]{2}$",options:.regularExpression) != nil else {
            throw CitizenSDKError(.invalidArgument,"国家代码无效")
        }
        let name="citizenchain-\(countryCode.lowercased()).json"
        let roots=[bundle.resourceURL?.appendingPathComponent("chains",isDirectory:true),
                   bundle.resourceURL?.appendingPathComponent("Resources/chains",isDirectory:true),
                   bundle.resourceURL?.appendingPathComponent("CitizenSDKResources.bundle/chains",isDirectory:true)].compactMap{$0}
        guard let path=roots.map({$0.appendingPathComponent(name)}).first(where:{FileManager.default.fileExists(atPath:$0.path)}) else {
            throw CitizenSDKError(.integrity,"国家文件缺失")
        }
        let bytes=try Data(contentsOf:path,options:.mappedIfSafe)
        guard !bytes.isEmpty,bytes.count<=16*1024*1024 else {throw CitizenSDKError(.integrity,"国家文件大小无效")}
        return bytes
    }
}

private final class BundleMarker: NSObject {}

/// 将系统屏幕状态通知转给宿主，统一管理观察者的生命周期。
@MainActor
internal final class ScreenSecurity {
    enum Change: Sendable { case inactive, active, background, capture }
    private var tokens: [NSObjectProtocol] = []

    var allowsDelivery: Bool { ApplePlatform.allowsScreenDelivery }
    var canWaitForDelivery: Bool {
        #if os(iOS)
        ApplePlatform.canWaitForScreenDelivery
        #else
        false
        #endif
    }

    init(changed: @escaping @MainActor @Sendable (Change) -> Void) {
        for (name, value) in ApplePlatform.screenChanges {
            tokens.append(NotificationCenter.default.addObserver(forName: name, object: nil, queue: .main) { _ in
                #if os(iOS)
                // 通知已在主队列。立即核对本次认证，避免异步等待时认证上下文已释放。
                MainActor.assumeIsolated { changed(value) }
                #else
                Task { @MainActor in changed(value) }
                #endif
            })
        }
    }

    func finish() {
        tokens.forEach(NotificationCenter.default.removeObserver)
        tokens.removeAll()
    }
}

// 定义Apple绑定的公开钱包、账户、模块和链状态模型。 / Define the public wallet, account, module and chain status model bound by Apple.


/// 与Core同一原因闭集；界面文字由宿主按自己的原交互呈现。 / Closed set for the same reason as Core; the interface text is presented by the host according to its own original interaction.
public enum CitizenWalletInputReason: UInt32, Sendable {
    case valid = 0, inputTooLong = 1, wordCount = 2, unknownWord = 3, checksum = 4
    case passwordFormat = 5, mnemonicFormat = 6, passwordLength = 7, passwordNormalization = 8
}
public struct CitizenWalletInputValidation: Sendable, Equatable {
    public let reason: CitizenWalletInputReason
    public let position: UInt32?
    public var isValid: Bool { reason == .valid }
}

/// 同一 Rust 核心的模块集合；这里只投影位值，组合合法性由核心统一校验。 / Module collection of the same Rust core; only the bit value is projected here, and the legality of the combination is verified by the core.
public struct CitizenSDKModules: OptionSet, Sendable {
    public let rawValue: UInt32
    public init(rawValue: UInt32) { self.rawValue = rawValue }
    public static let wallet = Self(rawValue: 1)
    public static let signing = Self(rawValue: 2)
    public static let chain = Self(rawValue: 4)
    public static let transactions = Self(rawValue: 8)
    public static let history = Self(rawValue: 16)
    public static let qr = Self(rawValue: 32)
    public static let full: Self = [.wallet, .signing, .chain, .transactions, .history, .qr]

    internal var usesSecrets: Bool { !intersection([.wallet, .signing]).isEmpty }
}

public enum CitizenSDKLifecycle: UInt32, Sendable {
    case created = 1
    case importingState = 2
    case starting = 3
    case running = 4
    case startFailed = 5
    case stopped = 6
    case disposed = 7
}

public enum CitizenFinality: UInt32, Sendable { case best = 1, finalized = 2 }
public enum CitizenWalletOrigin: UInt32, Sendable { case created = 1, imported = 2 }
public enum CitizenWalletSignMode: UInt32, Sendable { case hot = 1, cold = 2 }
public enum CitizenSigningTransform: UInt32, Sendable {
    case raw = 1
    case substrateSigningPayload = 2
    case blake2Domain = 3
}
public enum CitizenExternalSignerTransport: UInt32, Sendable { case qrV1 = 1 }
@frozen public enum CitizenTransactionResolution: UInt32, Sendable {
    case finalizedSuccess = 1, finalizedFailed = 2, poolRejected = 3
}
public enum CitizenTransactionHistoryStatus: UInt32, Sendable {
    case pending = 1, inBlock = 2, poolRejected = 3, finalizedSuccess = 4, finalizedFailed = 5
}
public enum CitizenExecutionStatus: UInt32, Sendable { case success = 1, failed = 2, unverified = 3 }

public enum CitizenCapabilityName: UInt32, CaseIterable, Sendable {
    case chainRead = 1
    case transactionBuild = 2
    case transactionSubmit = 3
    case transactionVerify = 4
    case walletProfile = 5
    case localSigning = 6
    case hardwareVault = 7
    case userAuthentication = 8
    case history = 9
    case backgroundSync = 10
}

public enum CitizenCapabilityReason: UInt32, Sendable {
    case none = 0
    case buildUnsupported = 1
    case deviceUnavailable = 2
    case hostDisabled = 3
    case engineNotRunning = 4
    case dependencyNotReady = 5
    case userAuthenticationRequired = 6
    case vaultLocked = 7
    case chainStarting = 8
    case chainUnsynced = 9
    case storageUnavailable = 10
}

/// 精确的无符号128位整数以十进制表示。 / Exact unsigned 128-bit integer represented canonically in decimal.
public struct CitizenU128: Equatable, Hashable, Sendable, CustomStringConvertible {
    public let decimal: String
    internal let low: UInt64
    internal let high: UInt64

    public init(_ decimal: String) throws {
        try Checks.require(!decimal.isEmpty && decimal.count <= 39, "u128 is out of range")
        try Checks.require(decimal == "0" || (decimal.first != "0" && decimal.allSatisfy(\.isNumber)),
                                     "u128 must be canonical unsigned decimal")
        var high: UInt64 = 0
        var low: UInt64 = 0
        for scalar in decimal.unicodeScalars {
            guard scalar.value >= 48 && scalar.value <= 57 else {
                throw CitizenSDKError(.invalidArgument, "u128 must be canonical unsigned decimal")
            }
            let digit = UInt64(scalar.value - 48)
            let lowProduct = low.multipliedFullWidth(by: 10)
            let highProduct = high.multipliedReportingOverflow(by: 10)
            let highSum = highProduct.partialValue.addingReportingOverflow(lowProduct.high)
            let lowSum = lowProduct.low.addingReportingOverflow(digit)
            let highCarry = highSum.partialValue.addingReportingOverflow(lowSum.overflow ? 1 : 0)
            guard !highProduct.overflow && !highSum.overflow && !highCarry.overflow else {
                throw CitizenSDKError(.invalidArgument, "u128 is out of range")
            }
            high = highCarry.partialValue
            low = lowSum.partialValue
        }
        self.high = high
        self.low = low
        self.decimal = decimal
    }

    internal init(low: UInt64, high: UInt64) {
        self.low = low
        self.high = high
        self.decimal = CitizenU128.decimal(low: low, high: high)
    }

    public var description: String { decimal }

    private static func decimal(low: UInt64, high: UInt64) -> String {
        if high == 0 { return String(low) }
        var highPart = high
        var lowPart = low
        var digits: [UInt8] = []
        repeat {
            let highDivision = highPart.quotientAndRemainder(dividingBy: 10)
            let lowDivision = UInt64(10).dividingFullWidth((high: highDivision.remainder, low: lowPart))
            digits.append(UInt8(lowDivision.remainder) + 48)
            highPart = highDivision.quotient
            lowPart = lowDivision.quotient
        } while highPart != 0 || lowPart != 0
        return String(bytes: digits.reversed(), encoding: .ascii)!
    }
}

public struct CitizenBlockRef: Equatable, Sendable {
    public let hash: Data
    public let number: UInt64
    public let finality: CitizenFinality

    public init(hash: Data, number: UInt64, finality: CitizenFinality) throws {
        try Checks.require(hash.count == 32, "block hash must contain exactly 32 bytes")
        self.hash = hash
        self.number = number
        self.finality = finality
    }
}

public struct CitizenChainSyncStatus: Equatable, Sendable {
    public let peerCount: UInt64
    public let isSyncing: Bool
    public let isUsable: Bool
    public let best: CitizenBlockRef
    public let finalized: CitizenBlockRef
}

public struct CitizenBlockHeader: Equatable, Sendable {
    public let block: CitizenBlockRef
    public let parentHash: Data
    public let stateRoot: Data
    public let extrinsicsRoot: Data
    public let digest: Data
}

public struct CitizenBlockBody: Equatable, Sendable {
    public let block: CitizenBlockRef
    public let extrinsics: [Data]
}

public struct CitizenRuntimeContext: Equatable, Sendable {
    public let block: CitizenBlockRef
    public let specVersion: UInt32
    public let transactionVersion: UInt32
    public let metadata: Data
}

/// 仅明确的smoldot状态传输；这不是遗留应用程序迁移信封。 / Explicit smoldot state transport only; this is not a legacy-app migration envelope.
public struct CitizenChainState: Equatable, Sendable {
    public let formatVersion: UInt32
    public let finalized: CitizenBlockRef
    public let database: Data

    public init(formatVersion: UInt32, finalized: CitizenBlockRef, database: Data) throws {
        try Checks.require(formatVersion > 0, "chain state format version must be nonzero")
        try Checks.require(finalized.finality == .finalized,
                                     "chain state anchor must be finalized")
        try Checks.require((1...256 * 1_024).contains(database.count),
                                     "chain state database is invalid")
        self.formatVersion = formatVersion
        self.finalized = finalized
        self.database = database
    }
}

public struct CitizenCapabilityStatus: Equatable, Sendable {
    public let name: CitizenCapabilityName
    public let reason: CitizenCapabilityReason
    public let supported: Bool
    public let available: Bool
    public let enabled: Bool
    public let ready: Bool
}

public struct CitizenSDKCapabilities: Equatable, Sendable {
    public let revision: UInt64
    public let statuses: [CitizenCapabilityStatus]
}

public struct CitizenAccountBalance: Equatable, Sendable {
    public let block: CitizenBlockRef
    public let accountID: Data
    public let freeFen: CitizenU128
    public let reservedFen: CitizenU128
    public let totalFen: CitizenU128
}

public struct CitizenAccountNonce: Equatable, Sendable {
    public let bestBlock: CitizenBlockRef
    public let accountID: Data
    public let nonce: UInt64
}

public struct CitizenFeeSnapshot: Equatable, Sendable {
    public let bestBlock: CitizenBlockRef
    public let feeRateParts: UInt32
    public let minimumFeeFen: CitizenU128
    public let existentialDepositFen: CitizenU128
    public let FLAT_FEE: CitizenU128
}

#if os(iOS)
/// 同一份Core费用快照的估算结果；不在Swift复制收费算法。
public struct CitizenFeeEstimate: Equatable, Sendable {
    public let snapshot: CitizenFeeSnapshot
    public let feeFen: CitizenU128
    public let minimumSelfPayFen: CitizenU128
}
#endif

public struct CitizenWalletAccount: Equatable, Sendable {
    public let index: UInt32
    public let accountID: Data
    public let cc58Address: String
    public let name: String?
    public let createdAtMillis: UInt64
    public let active: Bool
}

public struct CitizenWalletProfile: Equatable, Sendable {
    /// 独立钱包级标签，不复用账户0名称。 / Independent wallet-level label, do not reuse the account 0 name.
    public let walletName: String
    public let origin: CitizenWalletOrigin
    public let walletIndex: UInt32
    public let createdAtMillis: UInt64
    public let masterAccountID: Data
    public let activeAccountID: Data
    public let accounts: [CitizenWalletAccount]
}

/// 全局排序的冷热钱包目录中一条不含秘密的条目。 / One secret-free entry in the globally ordered hot/cold wallet catalog.
public struct CitizenWalletStateAccount: Equatable, Sendable {
    public let signMode: CitizenWalletSignMode
    public let walletIndex: UInt32
    public let accountIndex: UInt32?
    public let accountID: Data
    public let cc58Address: String
    public let name: String
    public let createdAtMillis: UInt64
    public let isDefault: Bool
}

/// 同一Core精确校验输出的公开清理目标；不含秘密引用，不授予删除权限。 / The public cleaning target of the same Core accurately checks the output; does not include secret references and does not grant deletion permissions.
public struct CitizenWalletCleanupTargets: Equatable, Sendable {
    public let accountIDs: [Data]
    public let deleteWalletWideKey: Bool
}

/// 只读异常事实，不是可签名账户；缺失地址不伪造为空地址。 / Only read abnormal facts, not a signable account; the missing address is not forged as an empty address.
public struct CitizenWalletDiagnostic: Equatable, Sendable {
    public let walletIndex: UInt32
    public let walletName: String
    public let accountID: Data
    public let cc58Address: String?
    public let diagnosticReason: UInt32
    public let signMode: CitizenWalletSignMode?
    public let cleanupTargets: CitizenWalletCleanupTargets?
}

/// 稳定的公开钱包快照；第一个账户是唯一的默认账户投影。 / Stable public wallet snapshot. The first account is the only default projection.
public struct CitizenWalletState: Equatable, Sendable {
    public let revision: UInt64
    public let hotProfile: CitizenWalletProfile?
    public let accounts: [CitizenWalletStateAccount]
    public let initializationState: UInt32
    public let cleanupPending: Bool
    /// 独立付款钱包，不改变默认账户或热钱包activeAccountID。 / Independent payment wallet, do not change the default account or hot wallet activeAccountID.
    public let activeWalletIndex: UInt32?
    public let removedAccountIDs: [Data]
    public let diagnostics: [CitizenWalletDiagnostic]

    internal init(revision: UInt64, hotProfile: CitizenWalletProfile?, accounts: [CitizenWalletStateAccount],
                  initializationState: UInt32, cleanupPending: Bool, activeWalletIndex: UInt32?,
                  removedAccountIDs: [Data] = [], diagnostics: [CitizenWalletDiagnostic] = []) {
        self.revision = revision; self.hotProfile = hotProfile; self.accounts = accounts
        self.initializationState = initializationState; self.cleanupPending = cleanupPending
        self.activeWalletIndex = activeWalletIndex; self.diagnostics = diagnostics
        self.removedAccountIDs = removedAccountIDs
    }

    public var defaultAccount: CitizenWalletStateAccount? { accounts.first }
}

public struct CitizenSignature: Equatable, Sendable {
    public let bytes: Data
    internal init(_ bytes: Data) throws {
        try Checks.require((bytes.count == 64 || bytes.count == 5261), "账户签名信封必须为 sr 的 64 字节或 PQ 的 5261 字节")
        self.bytes = bytes
    }
}

/// 独立于产品的签名输入。 有效载荷、域和QR操作是不透明的 集成应用程序拥有的协议字节。
/// Product-independent signing input. Payload, domain and QR action are opaque
/// protocol bytes owned by the integrating application.
public struct CitizenSigningIntent: Equatable, Sendable {
    public let accountID: Data
    public let payload: Data
    public let transform: CitizenSigningTransform
    public let domain: Data
    public let externalSignerTransport: CitizenExternalSignerTransport?
    public let opaqueAction: UInt16
    public let ttlSeconds: UInt64

    public init(accountID: Data, payload: Data, transform: CitizenSigningTransform,
                domain: Data = Data(),
                externalSignerTransport: CitizenExternalSignerTransport? = nil,
                opaqueAction: UInt16 = 0, ttlSeconds: UInt64 = 120) throws {
        try Checks.require(accountID.count == 32, "accountID must contain 32 bytes")
        try Checks.require((1...16 * 1_024 * 1_024).contains(payload.count),
                                     "payload must contain 1...16 MiB bytes")
        try Checks.require((1...300).contains(ttlSeconds), "ttlSeconds must be 1...300")
        try Checks.require(
            (transform == .blake2Domain && (1...32).contains(domain.count)) ||
            (transform != .blake2Domain && domain.isEmpty),
            "signing transform/domain combination is invalid"
        )
        self.accountID = accountID
        self.payload = payload
        self.transform = transform
        self.domain = domain
        self.externalSignerTransport = externalSignerTransport
        self.opaqueAction = opaqueAction
        self.ttlSeconds = ttlSeconds
    }
}

@frozen public enum CitizenSigningOutcome: Equatable, Sendable {
    case completed(accountID: Data, payloadHash: Data, signature: CitizenSignature)
    case externalPending(accountID: Data, payloadHash: Data,
                         transport: CitizenExternalSignerTransport,
                         expiresAt: UInt64, sessionID: String, transportRequest: String)
}

@frozen public enum CitizenDefaultAccountChangeOutcome: Equatable, Sendable {
    case completed(currentDefaultAccountID: Data, payloadHash: Data, committedRevision: UInt64)
    case externalPending(currentDefaultAccountID: Data, payloadHash: Data,
                         transport: CitizenExternalSignerTransport,
                         expiresAt: UInt64, sessionID: String, transportRequest: String)
}

public struct CitizenExecution: Equatable, Sendable {
    public let status: CitizenExecutionStatus
    public let reasonOrDispatchVariant: UInt32
    public let block: CitizenBlockRef?
    public let extrinsicIndex: UInt32?
    public let palletIndex: UInt8?
    public let errorIndex: UInt8?
}

/// Core 拥有的一项非持久交易准备资源的不含秘密摘要。 / Secret-free summary for one non-persistent Core-owned transaction preparation.
public struct CitizenPreparedTransaction: Equatable, Sendable {
    public let preparationID: String
    public let sourceAccountID: Data
    public let callDataHash: Data
    public let bestBlock: CitizenBlockRef
    public let runtimeSpecNumber: UInt32
    public let transactionFormatNumber: UInt32
    public let nonce: UInt64
}

public struct CitizenTransactionExternalSigningPending: Equatable, Sendable {
    public let executionID: String
    public let sourceAccountID: Data
    public let callDataHash: Data
    public let expiresAt: UInt64
    public let qrRequest: String
}

public struct CitizenTransactionExecutionCompleted: Equatable, Sendable {
    public let executionID: String
    public let sourceAccountID: Data
    public let callDataHash: Data
    public let transactionHash: Data
    public let resolution: CitizenTransactionResolution
    public let execution: CitizenExecution?
    public let poolRejectionReason: String?
    public let replacementHash: Data?
}

@frozen public enum CitizenTransactionExecution: Equatable, Sendable {
    case externalSigningPending(CitizenTransactionExternalSigningPending)
    case completed(CitizenTransactionExecutionCompleted)
}

/// 一个SDK提交的交易的独立于产品的公开投影。 / Product-independent public projection of one SDK-submitted transaction.
public struct CitizenTransactionHistoryRecord: Equatable, Sendable {
    public let executionID: String
    public let sourceAccountID: Data
    public let callDataHash: Data
    public let transactionHash: Data
    public let status: CitizenTransactionHistoryStatus
    public let block: CitizenBlockRef?
    public let execution: CitizenExecution?
    public let replacementHash: Data?
    public let createdAtMillis: UInt64
    public let updatedAtMillis: UInt64
    public let poolRejectionReason: String?
}

/// 来自SDK的仅执行存储的最新优先确定性页面。 / Newest-first deterministic page from the SDK's execution-only store.
public struct CitizenTransactionHistoryPage: Equatable, Sendable {
    public let revision: UInt64
    public let records: [CitizenTransactionHistoryRecord]
    public let nextBeforeExecutionID: String?
}

public enum CitizenAccountDerivation: UInt32, Sendable { case automatic = 0, sr25519 = 1, mldsa65 = 2 }

// 定义Apple公开错误类别、失败阶段和跨界结果检查。 / Define Apple's public error categories, failure stages, and cross-border result checks.


/// 与`citizensdk_error_code_t`逐字共享的稳定错误词汇。 / Stable error vocabulary shared verbatim with `citizensdk_error_code_t`.
public enum CitizenSDKErrorCode: Int32, CaseIterable, Sendable {
    case ok = 0
    case invalidArgument = 1
    case invalidHandle = 2
    case invalidState = 3
    case unsupported = 4
    case unavailable = 5
    case notReady = 6
    case notFound = 7
    case conflict = 8
    case integrity = 9
    case authenticationCancelled = 10
    case authenticationRequired = 11
    case keyInvalidated = 12
    case permissionDenied = 13
    case storage = 14
    case network = 15
    case decode = 16
    case timeout = 17
    case busy = 18
    case queueFull = 19
    case internalFailure = 20
    case panic = 21
    case cancelled = 22

    internal static func checked(_ rawValue: Int32) -> CitizenSDKErrorCode {
        CitizenSDKErrorCode(rawValue: rawValue) ?? .integrity
    }
}

/// 与产品无关的故障阶段与`citizensdk_failure_stage_t`逐字共享。 / Product-independent failure phase shared verbatim with `citizensdk_failure_stage_t`.
public enum CitizenSDKFailureStage: UInt32, CaseIterable, Sendable {
    case admission = 1
    case validation = 2
    case authentication = 3
    case persistence = 4
    case provider = 5
    case verification = 6
    case cancellation = 7
    case teardown = 8

    public static func defaultStage(for code: CitizenSDKErrorCode) -> Self {
        switch code {
        case .invalidArgument, .decode: return .validation
        case .authenticationCancelled, .authenticationRequired, .keyInvalidated, .permissionDenied:
            return .authentication
        case .storage: return .persistence
        case .unavailable, .network, .timeout: return .provider
        case .integrity: return .verification
        case .cancelled: return .cancellation
        case .internalFailure, .panic: return .teardown
        default: return .admission
        }
    }
}

/// 公开失败信息既不包含秘密，也不包含 Core 请求或结果身份。 / Public failures contain neither secrets nor Core request/result identities.
public struct CitizenSDKError: LocalizedError, Sendable, Equatable {
    public let code: CitizenSDKErrorCode
    public let stage: CitizenSDKFailureStage
    public let message: String

    public init(_ code: CitizenSDKErrorCode, _ message: String,
                stage: CitizenSDKFailureStage? = nil) {
        self.code = code
        self.stage = stage ?? .defaultStage(for: code)
        self.message = message
    }

    public var errorDescription: String? { message }
}

internal enum Checks {
    static func requireOK(_ rawCode: Int32, _ fallback: String) throws {
        guard rawCode == CitizenSDKErrorCode.ok.rawValue else {
            throw CitizenSDKError(.checked(rawCode), Core.lastError(fallback: fallback))
        }
    }

    static func require(_ condition: @autoclosure () -> Bool, _ message: String) throws {
        guard condition() else { throw CitizenSDKError(.invalidArgument, message) }
    }
}

// 定义带单调序号的Apple公开生命周期、请求和状态事件。 / Define Apple public lifecycle, request and status events with monotonous serial numbers.


/// Apple 平台公开的无秘密事件闭集；每项携带单调序列号供调用方保持一致观察顺序。 / Closed set without secret events published on the Apple platform; each item carries a monotonous serial number for the caller to maintain a consistent observation order.
public enum CitizenSDKEvent: Equatable, Sendable {
    /// 仅无效；使用现有历史记录API读取最新状态。 / Invalidation only; read the latest state with the existing history API.
    case historyChanged(sequence: UInt64)
    /// 只使宿主回读真实钱包目录，不携带秘密或成功假设。 / Only let the host read back the real wallet directory without carrying secrets or success assumptions.
    case walletChanged(sequence: UInt64)
    case finalizedBlockChanged(sequence: UInt64, finalized: CitizenBlockRef)
    case lifecycleChanged(sequence: UInt64, lifecycle: CitizenSDKLifecycle)
    case capabilitiesChanged(sequence: UInt64, capabilities: CitizenSDKCapabilities)
}

// 校验Apple公开接口的批量大小、派生序号和输入容量边界。 / Check the batch size, derived serial number and input capacity boundary of Apple's public interface.


internal enum InputLimits {
    static let maximumBalanceAccounts = 1_990
    static let maximumSigningPayloadBytes = 16 * 1_024 * 1_024
    static let maximumWalletSecretBytes = 1_024
    static let maximumAdditionalAccounts = 1_989
    // 热序号范围与冷容量、追加批次独立；不按范围预分配账户。 / The range of the hot serial number is independent of the cold capacity and the additional batch; the account is not pre-allocated according to the scope.
    static let maximumAccountIndex: UInt32 = 19_890_604
    static let maximumWalletAccounts = 19_890_605
    static let maximumColdAccounts = 1_990
    static let maximumCatalogAccounts = maximumWalletAccounts + maximumColdAccounts
    static let maximumAccountNameUTF16Units = 128
    static let maximumStorageKeyBytes = 4 * 1_024
    static let maximumStorageBatchKeys = 1_024
    static let maximumStorageBatchKeyBytes = 1_024 * 1_024

    static func accountID(_ value: Data, label: String = "accountID") throws -> Data {
        try Checks.require(value.count == 32, "\(label) must contain exactly 32 bytes")
        return value
    }

    /// 批量余额不是历史订阅：允许空列表与重复账户，不排序或去重。 / The bulk balance is not a historical subscription: empty lists and duplicate accounts are allowed, without sorting or de-weighting.
    static func balanceAccountIDs(_ values: [Data]) throws -> [Data] {
        try Checks.require(values.count <= maximumBalanceAccounts,
                                     "accountIDs must contain 0...\(maximumBalanceAccounts) entries")
        return try values.map { try accountID($0) }
    }

    static func signingPayload(_ value: Data) throws -> Data {
        try Checks.require(value.count <= maximumSigningPayloadBytes,
                                     "sign payload exceeds \(maximumSigningPayloadBytes) bytes")
        return value
    }

    static func storageKey(_ value: Data) throws -> Data {
        try Checks.require((1...maximumStorageKeyBytes).contains(value.count),
                                     "storage key must contain 1...4 KiB")
        return value
    }

    static func storageKeys(_ values: [Data]) throws -> [Data] {
        try Checks.require((1...maximumStorageBatchKeys).contains(values.count),
                                     "storage batch must contain 1...1024 keys")
        let checked = try values.map(storageKey)
        try Checks.require(
            checked.reduce(0) { $0 + $1.count } <= maximumStorageBatchKeyBytes,
            "storage batch keys exceed 1 MiB")
        return checked
    }

    static func accountName(_ value: String) throws -> String {
        try Checks.require((1...maximumAccountNameUTF16Units).contains(value.utf16.count),
                                     "wallet account name input is too long")
        let normalized = value.trimmingCharacters(in: .whitespacesAndNewlines)
        try Checks.require(normalized == value && (1...30).contains(normalized.unicodeScalars.count),
                                     "wallet account name must contain 1...30 trimmed Unicode scalars")
        try Checks.require(!normalized.unicodeScalars.contains(where: {
            $0.value <= 0x1f || (0x7f...0x9f).contains($0.value)
        }), "wallet account name must not contain control characters")
        return normalized
    }

    static func additionalIndices(_ values: [UInt32]) throws -> [UInt32] {
        try Checks.require((1...maximumAdditionalAccounts).contains(values.count),
                                     "wallet index list must contain 1...1989 items")
        try Checks.require(Set(values).count == values.count && values.allSatisfy { (1...maximumAccountIndex).contains($0) },
                                     "wallet indices must be unique values in 1...19890604")
        return values
    }
}

// 只读C结果复制；不分配SDK实例或探测设备。 / Copy read-only C results without allocating an SDK instance or probing the device.
internal func networkOutput(_ copy:(UnsafeMutablePointer<UInt8>?,UInt64,UnsafeMutablePointer<UInt64>?)->Int32) throws -> Data {
    var count:UInt64=0
    try Checks.requireOK(copy(nil,0,&count),"网络结果查询失败")
    guard count<=16*1024*1024 else {throw CitizenSDKError(.integrity,"网络结果超限")}
    var result=Data(count:Int(count))
    try result.withUnsafeMutableBytes { raw in
        try Checks.requireOK(copy(raw.bindMemory(to:UInt8.self).baseAddress,count,&count),"网络结果复制失败")
    }
    return result
}
/// 已校验国家单文件的值快照，不暴露可变配置。 / A validated value snapshot of the single country file, exposing no mutable configuration.
public final class CitizenNetwork: @unchecked Sendable {
    public let countryCode:String
    /// 本国语言、中文、英文的全称及简称；只读自已验证的国家文件。 / Six names from the validated country file.
    public let countryName:[String:String]
    internal let data:Data
    public var configurationData:Data { data }
    public let chainID:String
    public let protocolID:String
    public let genesisHash:String
    public let cc58Prefix:UInt16
    public let tokenSymbol:String
    public let tokenDecimals:UInt8
    public init(countryCode:String,data:Data,modules:CitizenSDKModules) throws {
        try Core.validateModules(modules)
        let metadata=try Core.withViews([Data(countryCode.utf8),data]) { views in
            try networkOutput { citizensdk_validate_network(views[0],views[1],modules.rawValue,$0,$1,$2) }
        }
        guard let info=try JSONSerialization.jsonObject(with:metadata) as? [String:Any],
              let countryName=info["countryName"] as? [String:String],
              let chain=info["chainId"] as? String,let protocolID=info["protocolId"] as? String,
              let hash=info["genesisHash"] as? String,let prefix=info["cc58Format"] as? UInt16,
              let symbol=info["tokenSymbol"] as? String,let decimals=info["tokenDecimals"] as? UInt8 else {
            throw CitizenSDKError(.integrity,"国家信息格式无效")
        }
        self.countryCode=countryCode;self.data=data;self.chainID=chain;self.protocolID=protocolID
        self.countryName=countryName
        self.genesisHash=hash;self.cc58Prefix=prefix;self.tokenSymbol=symbol;self.tokenDecimals=decimals
    }
}
// 归并同功能Apple SDK声明与实现，保持原接口、访问边界和资源生命周期。 / The declaration and implementation of Apple SDK with the same function, maintaining the original interface, access boundary and resource lifecycle.

// 投影Core二维码文档、审阅和签名结果，管理公开受控资源。 / Project Core QR code documents, review and signature results, and manage public and controlled resources.



private func codecHex(_ value: Data) -> String {
    "0x" + value.map { String(format: "%02x", $0) }.joined()
}
private func codecJSON(_ fields: [String: Any]) throws -> String {
    let data = try JSONSerialization.data(withJSONObject: fields, options: [.sortedKeys])
    guard let json = String(data: data, encoding: .utf8) else { throw CitizenSDKError(.invalidArgument, "Encoding fields are not UTF8") }
    return json
}

/// 只投影规范输入字段；不在Swift实现QR短键、Base64、SCALE或密码学计算。 / Only project the input field of the specification; do not realize QR short key, Base64, SCALE or cryptographic calculation in Swift.
public struct CitizenQRContent: Sendable, CustomStringConvertible {
    internal let inputJSON: String
    internal init(fields: [String: Any]) throws { inputJSON = try codecJSON(fields) }
    public var description: String { "CitizenQRContent" }
    public static func signRequest(action: UInt16, signerAccountID: String?, reviewPayload: Data, expiresAt: UInt64,
                                   requestID: String? = nil, requestIDPrefix: String = "") throws -> Self {
        try Self(fields: ["kind": 1, "request_id": requestID as Any? ?? NSNull(), "request_id_prefix": requestIDPrefix,
            "expires_at": String(expiresAt), "action": action, "signer_account_id": signerAccountID as Any? ?? NSNull(),
            "review_payload": codecHex(reviewPayload)])
    }
    public static func signResponse(requestID: String, expiresAt: UInt64, signerAccountID: String, signature: Data,
                                    currentAccountID: String? = nil, currentAccountSignature: Data? = nil) throws -> Self {
        try Self(fields: ["kind": 2, "request_id": requestID, "expires_at": String(expiresAt),
            "signer_account_id": signerAccountID, "signature": codecHex(signature),
            "current_account_id": currentAccountID as Any? ?? NSNull(),
            "current_account_signature": currentAccountSignature.map(codecHex) as Any? ?? NSNull()])
    }
    public static func userContact(cidNumber: String, chainID: String, genesisHash: String) throws -> Self {
        try Self(fields: ["kind": 3, "cid_number": cidNumber, "chain_id": chainID, "genesis_hash": genesisHash])
    }
    public static func userTransfer(requestID: String, expiresAt: UInt64, accountID: String,
                                    amount: String, symbol: String, memo: String, bankCIDNumber: String) throws -> Self {
        try Self(fields: ["kind": 4, "request_id": requestID, "expires_at": String(expiresAt),
            "account_id": accountID, "amount": amount, "symbol": symbol, "memo": memo, "bank_cid_number": bankCIDNumber])
    }
}

public enum CitizenQRAuthorizationReason: UInt8, Sendable {
    case valid = 0, invalidTemplate = 1, invalidAccountID = 2, sameAccount = 3
}
public struct CitizenQRAuthorization: Sendable {
    public let reason: CitizenQRAuthorizationReason
    public let genesisHash: String?
    public let cidNumber: String?
    public let slot: UInt8?
    public let walletAccounts: [String?]?
    public let newAccountID: String?
    public var currentAccountID: String? {
        guard let slot, let walletAccounts else { return nil }
        return walletAccounts[Int(slot)]
    }
    public let expiresAt: UInt64?
    public let materializedPayload: Data?
    internal init(coreJSON: String) throws {
        struct Fields: Decodable {
            let reason: UInt8
            let genesis_hash: String?, cid_number: String?, new_account_id: String?
            let slot: UInt8?, wallet_accounts: [String?]?
            let expires_at: String?, materialized_payload: String?
        }
        guard coreJSON.utf8.count <= 6 * 1024 * 1024,
              let object = try? JSONSerialization.jsonObject(with: Data(coreJSON.utf8)) as? [String: Any],
              Set(object.keys) == Set(["reason", "genesis_hash", "cid_number", "slot", "wallet_accounts",
                                      "new_account_id", "expires_at", "materialized_payload"]),
              let reasonValue = try? JSONDecoder().decode(Fields.self, from: Data(coreJSON.utf8)),
              let reason = CitizenQRAuthorizationReason(rawValue: reasonValue.reason) else {
            throw CitizenSDKError(.integrity, "Authorization projection is invalid")
        }
        self.reason = reason
        func hex(_ text: String?, count: Int? = nil) throws -> String {
            guard let text, text.hasPrefix("0x"), text.utf8.count % 2 == 0,
                  count.map({ text.utf8.count == 2 + 2 * $0 }) ?? true,
                  text.utf8.dropFirst(2).allSatisfy({ (48...57).contains($0) || (97...102).contains($0) }) else {
                throw CitizenSDKError(.integrity, "Authorization byte field is invalid")
            }
            return text
        }
        if reason == .valid {
            genesisHash = try hex(reasonValue.genesis_hash, count: 32)
            guard let cid = reasonValue.cid_number, !cid.isEmpty,
                  let accounts = reasonValue.wallet_accounts, accounts.count == 3, accounts[0] != nil,
                  (accounts[1] == nil) == (accounts[2] == nil),
                  let expiryText = reasonValue.expires_at, let expiry = UInt64(expiryText),
                  expiry > 0, String(expiry) == expiryText else {
                throw CitizenSDKError(.integrity, "Authorization facts are missing")
            }
            let checkedAccounts = try accounts.map { account in try account.map { try hex($0, count: 32) } }
            let bound = checkedAccounts.compactMap { $0 }
            guard Set(bound).count == bound.count else {
                throw CitizenSDKError(.integrity, "Authorization wallet accounts must be distinct")
            }
            if let slot = reasonValue.slot {
                guard slot <= 2, checkedAccounts[Int(slot)] != nil else {
                    throw CitizenSDKError(.integrity, "Authorization wallet slot is invalid")
                }
                let target = try hex(reasonValue.new_account_id, count: 32)
                guard !bound.contains(target) else {
                    throw CitizenSDKError(.integrity, "Authorization target is already bound")
                }
                newAccountID = target
            } else {
                guard bound.count == 3, reasonValue.new_account_id == nil else {
                    throw CitizenSDKError(.integrity, "Authorization wallet accounts are incomplete")
                }
                newAccountID = nil
            }
            cidNumber = cid; slot = reasonValue.slot; walletAccounts = checkedAccounts; expiresAt = expiry
            let text = try hex(reasonValue.materialized_payload)
            guard text.count > 2, text.count <= 3842 else { throw CitizenSDKError(.integrity, "Authorization payload length is invalid") }
            let digits = Array(text.dropFirst(2)); var bytes = Data()
            for i in stride(from: 0, to: digits.count, by: 2) {
                guard let byte = UInt8(String(digits[i...i + 1]), radix: 16) else { throw CitizenSDKError(.integrity, "Authorization payload is invalid") }
                bytes.append(byte)
            }
            materializedPayload = bytes
        } else {
            guard reasonValue.genesis_hash == nil, reasonValue.cid_number == nil, reasonValue.slot == nil,
                  reasonValue.wallet_accounts == nil, reasonValue.new_account_id == nil,
                  reasonValue.expires_at == nil, reasonValue.materialized_payload == nil else {
                throw CitizenSDKError(.integrity, "Rejected authorization contains success facts")
            }
            genesisHash = nil; cidNumber = nil; slot = nil; walletAccounts = nil
            newAccountID = nil; expiresAt = nil; materializedPayload = nil
        }
    }
}

public struct CitizenSigningPayload: Sendable, CustomStringConvertible {
    internal let kind: UInt32
    internal let fieldsJSON: String
    internal let payloadBytes: Data
    private init(_ kind: UInt32, _ fields: [String: Any], _ bytes: Data = Data()) throws {
        self.kind = kind; fieldsJSON = try codecJSON(fields); payloadBytes = bytes
    }
    public var description: String { "CitizenSigningPayload" }
    public static func message(opTag: UInt8, scalePayload: Data) throws -> Self { try Self(1, ["op_tag": opTag], scalePayload) }
    public static func binaryPrefix(opTag: UInt8) throws -> Self { try Self(2, ["op_tag": opTag]) }
    public static func roleAccess(cidNumber: String, institutionCode: Data, kind: UInt8, signerPublicKey: Data, timestamp: UInt64, nonce: Data) throws -> Self {
        try Self(3, ["cid_number": cidNumber, "institution_code": codecHex(institutionCode), "kind": kind,
            "signer_public_key": codecHex(signerPublicKey), "timestamp": String(timestamp), "nonce": codecHex(nonce)])
    }
    public static func clearingDecrypt(cidNumber: String, signerPublicKey: Data, timestamp: UInt64, nonce: Data) throws -> Self {
        try Self(4, ["cid_number": cidNumber, "signer_public_key": codecHex(signerPublicKey),
            "timestamp": String(timestamp), "nonce": codecHex(nonce)])
    }
    public static func scaleString(_ value: String) throws -> Self { try Self(5, [:], Data(value.utf8)) }
    public static func u64Le(_ value: UInt64) throws -> Self { try Self(6, ["value": String(value)]) }
}

public enum CitizenQRScanPurpose: UInt8, Sendable {
    case coldAccountImport = 1, transferRecipient = 2, contact = 3, externalSignature = 4
    case signingRequest = 5, generalScan = 7, accountTarget = 8
}

public struct CitizenQRScanResult: Sendable, Equatable {
    public let purpose: CitizenQRScanPurpose
    public let document: CitizenQRDocument
    internal init(document: CitizenQRDocument, purpose: CitizenQRScanPurpose) throws {
        guard document.scanPurposeMask & (1 << (purpose.rawValue - 1)) != 0 else {
            throw CitizenSDKError(.invalidArgument, "QR code does not match scan purpose")
        }
        self.document = document; self.purpose = purpose
    }
}

/// 每个播放器或扫码窗口持有自己的UR会话；所有参数及恢复算法来自公共Rust核心。 / Each player or scanning window has its own UR session; all parameters and recovery algorithms come from the public Rust core.
public final class CitizenQRTransport: @unchecked Sendable {
    public struct Profile:Decodable,Sendable {
        public let fragmentBytes:Int,intervalMs:Int,foreground:String,background:String,quietZone:Int,maxVersion:Int
        enum CodingKeys:String,CodingKey{case fragmentBytes="fragment_bytes",intervalMs="interval_ms",foreground,background,quietZone="quiet_zone",maxVersion="max_version"}
    }
    public struct Frame:Sendable {public let text:String;public let progress:Int;public let animated:Bool;public let complete:Bool}
    public let profile:Profile
    private var handle:UInt32=0
    private let lock=NSLock()
    private let released:@Sendable(CitizenQRTransport)->Void
    internal init(text:String?=nil,released:@escaping @Sendable(CitizenQRTransport)->Void={_ in}) throws {
        self.released=released
        profile=try JSONDecoder().decode(Profile.self,from:Self.packet(0,raw:"").dropFirst(2))
        let input=Data((text ?? "").utf8)
        handle=input.withUnsafeBytes{citizensdk_qr_transport_open(text == nil ? 2:1,$0.bindMemory(to:UInt8.self).baseAddress,$0.count)}
        guard handle != 0 else {throw CitizenSDKError(.invalidArgument,"QR transport creation failed")}
    }
    private static func packet(_ handle:UInt32,raw:String) throws -> Data {
        let input=Data(raw.utf8)
        func call(_ output:inout Data)->Int {input.withUnsafeBytes{source in output.withUnsafeMutableBytes{target in
            citizensdk_qr_transport_step(handle,source.bindMemory(to:UInt8.self).baseAddress,source.count,target.bindMemory(to:UInt8.self).baseAddress,target.count)
        }}}
        var output=Data(count:2048),count=call(&output)
        if count < -1 {
            guard -count<=2*1024*1024+2048 else {throw CitizenSDKError(.invalidArgument,"QR message exceeds bound")}
            output=Data(count:-count);count=call(&output)
        }
        guard count>=2,count<=output.count else {throw CitizenSDKError(.integrity,"QR transport packet is invalid")}
        output=output.prefix(count)
        guard output[0] != 255 else {throw CitizenSDKError(.decode,String(decoding:output.dropFirst(2),as:UTF8.self))}
        return output
    }
    public func next(_ raw:String="") throws -> Frame {
        try lock.withLock {
            guard handle != 0 else {throw CitizenSDKError(.cancelled,"QR transport is closed")}
            let packet=try Self.packet(handle,raw:raw),status=packet[0]
            return Frame(text:String(decoding:packet.dropFirst(2),as:UTF8.self),progress:Int(packet[1]),animated:status==1 && packet[1] != 0,complete:status==2)
        }
    }
    public func close(){
        let current=lock.withLock{let value=handle;handle=0;return value}
        if current != 0 {citizensdk_qr_transport_close(current);released(self)}
    }
    deinit{close()}
}

/// 安全签名只交付完整响应文档；显示方通过qrEncoder创建独立播放会话。 / The security signature only delivers the complete response document; the display party creates an independent playback session through qrEncoder.
public struct CitizenQRSigned: Sendable, Equatable {
    public let document: CitizenQRDocument
}

/// 字段只来自 Rust 展开结果，不解析 QR_V1 短键，也不在平台复算签名载荷。 / The field only comes from the Rust expansion result, does not parse the QR_V1 short key, and does not reproduce the signature load on the platform.
public struct CitizenQRDocument: Sendable, Equatable {
    public enum Content: Sendable, Equatable {
        case signRequest(requestID: String, expiresAt: UInt64, action: UInt16,
                         signerAccountID: String?, reviewPayload: String)
        case signResponse(requestID: String, expiresAt: UInt64, signerAccountID: String, signature: String)
        case accountID(String)
        case userContact(cidNumber: String, chainID: String, genesisHash: String)
        case userTransfer(requestID: String, expiresAt: UInt64, accountID: String,
                          amount: String, symbol: String, memo: String, bankCIDNumber: String)
    }
    public let kind: UInt32
    public let canonicalText: String
    public let content: Content
    public let algorithmHint: UInt8?
    public let currentAccountID: String?
    public let currentAccountSignature: String?
    /// 仅签名成功结果携带原规范请求；普通解析结果不伪造关联信息。 / Only the signature success result carries the original specification request; the ordinary analysis result does not forge the related information.
    public let signRequest: String?
    internal let scanPurposeMask: UInt8

    internal init(coreJSON: String) throws {
        let value = try QrProjection.decode(coreJSON)
        kind = value.kind
        if value.kind == 1 {
            guard let hint=value.algorithm_hint,hint<=2 else {throw CitizenSDKError(.integrity,"Core algorithm hint is missing or invalid")}
            algorithmHint=hint
        } else {algorithmHint=nil}; canonicalText = value.canonical_text
        signRequest = value.sign_request
        guard (value.current_account_id == nil) == (value.current_account_signature == nil) else {
            throw CitizenSDKError(.integrity, "Current account proof is incomplete")
        }
        currentAccountID = try value.current_account_id.map { try value.hex($0, count: 32) }
        currentAccountSignature = try value.current_account_signature.map { try value.hex($0, count: 64) }
        guard value.scan_purpose_mask != 0 else { throw CitizenSDKError(.integrity, "Core QR scan purpose mask is empty") }
        scanPurposeMask = value.scan_purpose_mask
        if let expiration = value.expires_at {
            guard expiration > 0, expiration <= UInt64(Int64.max) else {
                throw CitizenSDKError(.integrity, "Core QR 时间不在统一正 i64 域内")
            }
        }
        switch kind {
        case 1:
            content = .signRequest(requestID: try value.required(value.request_id),
                expiresAt: try value.required(value.expires_at), action: try value.required(value.action),
                signerAccountID: try value.signer_account_id.map { try value.hex($0, count: 32) },
                reviewPayload: try value.hex(value.review_payload))
        case 2:
            content = .signResponse(requestID: try value.required(value.request_id),
                expiresAt: try value.required(value.expires_at),
                signerAccountID: try value.hex(value.signer_account_id, count: 32),
                signature: try value.signatureHex(value.signature))
        case 5: content = .accountID(try value.hex(value.account_id, count: 32))
        case 3: content = .userContact(cidNumber: try value.required(value.cid_number), chainID: try value.required(value.chain_id), genesisHash: try value.hex(value.genesis_hash, count: 32))
        case 4: content = .userTransfer(requestID: try value.required(value.request_id), expiresAt: try value.required(value.expires_at),
            accountID: try value.hex(value.account_id, count: 32), amount: try value.required(value.amount),
            symbol: try value.required(value.symbol), memo: try value.required(value.memo), bankCIDNumber: try value.required(value.bank_cid_number))
        default: throw CitizenSDKError(.integrity, "Core QR kind is invalid")
        }
    }
}

/// 此模型只解码 Core 的可信输出结构，不是第二个二维码协议解析器。 / This model only decodes the trusted output structure of Core, not the second QR code protocol parser.
internal struct QrProjection: Decodable {
    let kind: UInt32
    let canonical_text: String
    let scan_purpose_mask: UInt8
    let cid_number: String?
    let chain_id: String?
    let genesis_hash: String?
    let amount: String?
    let symbol: String?
    let memo: String?
    let bank_cid_number: String?
    let request_id: String?
    let expires_at: UInt64?
    let action: UInt16?
    let algorithm_hint: UInt8?
    let signer_account_id: String?
    let current_account_id: String?
    let current_account_signature: String?
    let review_payload: String?
    let signature: String?
    let account_id: String?
    let sign_request: String?
    let pallet_name: String?
    let call_name: String?
    let call_arguments: String?
    let genesis_hash: String?
    let spec_version: UInt32?
    let transaction_version: UInt32?
    let era: String?
    let nonce: String?
    let tip: String?
    let block_hash: String?

    static func decode(_ json: String) throws -> Self {
        let data = Data(json.utf8)
        guard !data.isEmpty, data.count <= 6 * 1024 * 1024 else { throw CitizenSDKError(.integrity, "Core QR JSON length is invalid") }
        do {
            let value = try JSONDecoder().decode(Self.self, from: data)
            guard !value.canonical_text.isEmpty, value.canonical_text.utf8.count <= 2 * 1024 * 1024 else {
                throw CitizenSDKError(.integrity, "Core QR canonical text is invalid")
            }
            return value
        } catch { throw CitizenSDKError(.integrity, "Core QR JSON is invalid") }
    }

    func required<T>(_ value: T?) throws -> T {
        guard let value else { throw CitizenSDKError(.integrity, "Core QR field is missing") }
        return value
    }

    func signatureHex(_ value: String?) throws -> String {
        let text = try hex(value)
        guard text.utf8.count == 130 || text.utf8.count == 10524 else { throw CitizenSDKError(.integrity, "invalid signature envelope") }
        return text
    }
    func hex(_ value: String?, count: Int? = nil) throws -> String {
        let value = try required(value)
        let bytes = Array(value.utf8)
        guard bytes.count >= 2, bytes[0] == 48, bytes[1] == 120, bytes.count % 2 == 0,
              count.map({ bytes.count == 2 + $0 * 2 }) ?? true,
              bytes.dropFirst(2).allSatisfy({ (48...57).contains($0) || (97...102).contains($0) }) else {
            throw CitizenSDKError(.integrity, "Core QR byte field is invalid")
        }
        return value
    }

}

/// 同实例的不可变审阅事实；不生成标题、确认文字或显示排版。 / Immurable review facts of the same instance; do not generate titles, confirm text or display typesetting.
public final class CitizenQRReview: @unchecked Sendable {
    public let document: CitizenQRDocument
    public let requestID: String
    public let signerAccountID: String
    public let expiresAt: UInt64
    public let palletName: String
    public let callName: String
    public let callArguments: String
    private let lock = NSLock()
    private let owner: Core
    private var result: UInt64
    private var released: ((CitizenQRReview) -> Void)?
    internal init(owner: Core, result: UInt64, json: String) throws {
        let projection = try QrProjection.decode(json)
        guard projection.kind == 1 else { throw CitizenSDKError(.integrity, "QR review is not a request") }
        document = try CitizenQRDocument(coreJSON: json)
        requestID = try projection.required(projection.request_id)
        signerAccountID = try projection.hex(projection.signer_account_id, count: 32)
        expiresAt = try projection.required(projection.expires_at)
        palletName = try projection.required(projection.pallet_name)
        callName = try projection.required(projection.call_name)
        callArguments = try projection.required(projection.call_arguments)
        _ = try projection.hex(projection.genesis_hash, count: 32)
        _ = try projection.hex(projection.block_hash, count: 32)
        _ = try projection.required(projection.spec_version)
        _ = try projection.required(projection.transaction_version)
        _ = try projection.required(projection.era)
        _ = try projection.required(projection.nonce)
        _ = try projection.required(projection.tip)
        self.owner = owner
        self.result = result
    }
    internal func withResult<T>(owner: Core, _ body: (UInt64) throws -> T) throws -> T {
        lock.lock(); defer { lock.unlock() }
        guard self.owner === owner, result != 0 else { throw CitizenSDKError(.invalidState, "QR review is released or belongs to another SDK") }
        return try body(result)
    }
    internal func onRelease(_ handler: @escaping (CitizenQRReview) -> Void) {
        lock.lock(); defer { lock.unlock() }
        released = handler
    }
    public func release() throws {
        lock.lock()
        if result != 0 {
            do { try Checks.requireOK(citizensdk_result_release(result), "QR review release failed") }
            catch { lock.unlock(); throw error }
            result = 0
        }
        let handler = released; released = nil; lock.unlock()
        handler?(self)
    }
    deinit { try? release() }
}

public struct CitizenQRImage: Sendable, Equatable {
    public let width: UInt32
    public let height: UInt32
    public let luminance: Data
}

// 以串行相机采集提供二维码捕获和不可变预览帧，管理停止与撤销。 / Provide QR code capture and unchangeable preview frames with serial camera capture, and manage stop and undo.

@preconcurrency import AVFoundation
import CoreVideo

public struct CitizenQRPreview: Sendable, Equatable {
    public let width: UInt32
    public let height: UInt32
    public let rotationDegrees: UInt32
}

/// 无窗口采集资源。相机、借用帧和停止都在同一串行队列；UI只接纹理及公开事实。 / No window to collect resources. Camera, borrowed frame and stop are all in the same serial queue; UI only connects textures and public facts.
public final class CitizenSDKQrCapture: NSObject, AVCaptureVideoDataOutputSampleBufferDelegate, @unchecked Sendable {
    public struct Listener: Sendable {
        public let result: @Sendable (CitizenQRScanResult) -> Void
        public let error: @Sendable (CitizenSDKError) -> Void
        public let frame: @Sendable (CitizenQRPreview) -> Void
        public let closed: @Sendable () -> Void
        public let progress: @Sendable (Int) -> Void
        public init(result: @escaping @Sendable (CitizenQRScanResult) -> Void,
                    error: @escaping @Sendable (CitizenSDKError) -> Void,
                    frame: @escaping @Sendable (CitizenQRPreview) -> Void,
                    closed: @escaping @Sendable () -> Void,
                    progress: @escaping @Sendable (Int) -> Void = {_ in}) {
            self.result = result; self.error = error; self.frame = frame; self.closed = closed; self.progress = progress
        }
    }
    public let purpose: CitizenQRScanPurpose
    private let core: Core
    private let listener: Listener
    private let ended: @Sendable (CitizenSDKQrCapture) -> Void
    private let queue = DispatchQueue(label: "org.citizen.sdk.qr-camera")
    private let gate = NSLock()
    private let session = AVCaptureSession()
    private let output = AVCaptureVideoDataOutput()
    private let ready = CitizenSDKOperation<Void>(cancel: { false })
    private let drained = CitizenSDKOperation<Void>(cancel: { false })
    private var revoked = false
    private var paused = false
    private var started = false
    private var generation: UInt64 = 0
    private var lastFrame: UInt64 = 0
    private var transport:CitizenQRTransport?
    private var device: AVCaptureDevice?
    private var notifications: [NSObjectProtocol] = []
    private var pixel: CVPixelBuffer?
    private var previewValue: CitizenQRPreview?

    internal init(core: Core, purpose: CitizenQRScanPurpose, listener: Listener,
                  ended: @escaping @Sendable (CitizenSDKQrCapture) -> Void) {
        self.core = core; self.purpose = purpose; self.listener = listener; self.ended = ended
        super.init()
    }

    public var preview: CitizenQRPreview? {
        gate.lock(); defer { gate.unlock() }
        return previewValue
    }

    /// 返回CF拥有的不可变帧引用；宿主纹理系统保留它直到渲染结束，不借用相机裸指针。 / Return the immutable frame reference owned by CF; the host texture system keeps it until the end of rendering without borrowing the camera's bare pointer.
    public func copyPixelBuffer() -> CVPixelBuffer? {
        gate.lock(); defer { gate.unlock() }
        return revoked ? nil : pixel
    }

    internal func start() async throws {
        startPermission()
        try await ready.value()
    }

    private func startPermission() {
        guard isActive else { return }
        guard let usage = Bundle.main.object(forInfoDictionaryKey: "NSCameraUsageDescription") as? String,
              !usage.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            fail(CitizenSDKError(.permissionDenied, "camera usage declaration is missing")); return
        }
        switch AVCaptureDevice.authorizationStatus(for: .video) {
        case .authorized: queue.async { [self] in configure() }
        case .notDetermined:
            AVCaptureDevice.requestAccess(for: .video) { [weak self] granted in
                guard let self, self.isActive else { return }
                if granted { self.queue.async { [self] in self.configure() } }
                else { self.fail(CitizenSDKError(.permissionDenied, "camera permission was denied")) }
            }
        case .denied, .restricted: fail(CitizenSDKError(.permissionDenied, "camera permission is unavailable"))
        @unknown default: fail(CitizenSDKError(.unavailable, "camera authorization state is unavailable"))
        }
    }

    public func pause() async throws {
        try await control { [self] in
            gate.lock(); paused = true; generation &+= 1; gate.unlock()
            if session.isRunning { session.stopRunning() }
        }
    }
    public func resume() async throws {
        try await control { [self] in
            gate.lock(); paused = false; generation &+= 1; gate.unlock()
            if started && !session.isRunning { session.startRunning() }
        }
    }
    public func setTorch(_ enabled: Bool) async throws {
        try await control { [self] in
            guard let device, device.hasTorch, device.isTorchAvailable else { throw CitizenSDKError(.unavailable, "camera torch is unavailable") }
            try device.lockForConfiguration(); defer { device.unlockForConfiguration() }
            if enabled { try device.setTorchModeOn(level: 1) } else { device.torchMode = .off }
        }
    }

    public func close() async throws {
        requestClose()
        try await drained.value()
    }
    internal func requestClose() {
        gate.lock()
        let first = !revoked
        revoked = true; paused = true; generation &+= 1; pixel = nil
        gate.unlock()
        guard first else { return }
        ready.complete(.failure(CitizenSDKError(.cancelled, "camera capture is closed")))
        queue.async { [self] in
            stopDevice()
            // 同队列之前的帧/ZXing借用已结束；晚到权限回调只能看到revoked。 / The frame/ZXing borrowing before the same queue has ended; only revoked can be seen when the permission callback is late.
            transport?.close();transport=nil
            drained.complete(.success(()))
            ended(self)
            listener.closed()
        }
    }

    private var isActive: Bool { gate.lock(); defer { gate.unlock() }; return !revoked }
    private func control(_ action: @escaping @Sendable () throws -> Void) async throws {
        let result = CitizenSDKOperation<Void>(cancel: { false })
        queue.async { [self] in
            guard isActive else { result.complete(.failure(CitizenSDKError(.cancelled, "camera capture is closed"))); return }
            result.complete(Result { try action() })
        }
        try await result.value()
    }

    private func configure() {
        guard isActive, !started else { return }
        guard let device = AVCaptureDevice.default(for: .video) else { fail(CitizenSDKError(.unavailable, "camera is unavailable")); return }
        do {
            let input = try AVCaptureDeviceInput(device: device)
            session.beginConfiguration()
            guard session.canAddInput(input), session.canAddOutput(output), session.canSetSessionPreset(.hd1280x720) else {
                session.commitConfiguration(); fail(CitizenSDKError(.unavailable, "camera configuration is unavailable")); return
            }
            session.sessionPreset = .hd1280x720
            session.addInput(input)
            output.alwaysDiscardsLateVideoFrames = true

            output.videoSettings = [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA]
            output.setSampleBufferDelegate(self, queue: queue)
            session.addOutput(output)
#if os(iOS)
            ApplePlatform.orientCapture(output)
#endif
            session.commitConfiguration()
            self.device = device
            let center = NotificationCenter.default
            for name in [AVCaptureSession.runtimeErrorNotification, AVCaptureSession.wasInterruptedNotification] {
                notifications.append(center.addObserver(forName: name, object: session, queue: nil) { [weak self] _ in
                    self?.fail(CitizenSDKError(.unavailable, "camera capture was interrupted"))
                })
            }
            notifications.append(center.addObserver(forName: AVCaptureDevice.wasDisconnectedNotification, object: device, queue: nil) { [weak self] _ in
                self?.fail(CitizenSDKError(.unavailable, "camera was disconnected"))
            })
            guard isActive else { stopDevice(); return }
            session.startRunning(); started = true
            if !session.isRunning { fail(CitizenSDKError(.unavailable, "camera could not start")) }
        } catch { fail(CitizenSDKError(.unavailable, "camera input could not be configured")) }
    }

    private func stopDevice() {
        notifications.forEach(NotificationCenter.default.removeObserver); notifications.removeAll()
        output.setSampleBufferDelegate(nil, queue: nil)
        if session.isRunning { session.stopRunning() }
        session.beginConfiguration()
        session.inputs.forEach(session.removeInput); session.outputs.forEach(session.removeOutput)
        session.commitConfiguration()
        device = nil; started = false
    }
    private func fail(_ error: CitizenSDKError) {
        guard isActive else { return }
        ready.complete(.failure(error)); listener.error(error); requestClose()
    }

    public func captureOutput(_ output: AVCaptureOutput, didOutput sampleBuffer: CMSampleBuffer, from connection: AVCaptureConnection) {
        guard isActive, let frame = CMSampleBufferGetImageBuffer(sampleBuffer),
              CVPixelBufferGetPixelFormatType(frame) == kCVPixelFormatType_32BGRA else { return }
        let width = CVPixelBufferGetWidth(frame), height = CVPixelBufferGetHeight(frame), stride = CVPixelBufferGetBytesPerRow(frame)
        guard width > 0, height > 0, width <= 4096, height <= 4096, stride >= width * 4 else { return }
        let preview = CitizenQRPreview(width: UInt32(width), height: UInt32(height), rotationDegrees: 0)
        gate.lock()
        let accepting = !revoked
        if accepting { pixel = frame; previewValue = preview }
        let snapshot = generation; let decoding = accepting && !paused
        gate.unlock()
        guard accepting else { return }
        listener.frame(preview); ready.complete(.success(()))
        let now = DispatchTime.now().uptimeNanoseconds
        guard decoding, now >= lastFrame, now - lastFrame >= 100_000_000 else { return }
        lastFrame = now
        CVPixelBufferLockBaseAddress(frame, .readOnly)
        defer { CVPixelBufferUnlockBaseAddress(frame, .readOnly) }
        guard let base = CVPixelBufferGetBaseAddress(frame)?.assumingMemoryBound(to: UInt8.self) else { return }
        var luminance = Data(count: width * height)
        defer { luminance.resetBytes(in: 0..<luminance.count) }
        luminance.withUnsafeMutableBytes { pixels in
            let destination = pixels.bindMemory(to: UInt8.self)
            for y in 0..<height { for x in 0..<width {
                let source = base.advanced(by: y * stride + x * 4)
                destination[y * width + x] = UInt8((Int(source[2]) * 77 + Int(source[1]) * 150 + Int(source[0]) * 29) >> 8)
            } }
        }
        do {
            if transport == nil {transport=try CitizenQRTransport()}
            guard let document = try core.qrDecodeLuminanceAll(luminance, width: UInt32(width), height: UInt32(height), rowStride: UInt32(width), firstOnly: true, transport:transport, progress:listener.progress).first else { throw CitizenSDKError(.notFound,"image contains no QR code") }
            let result = try CitizenQRScanResult(document: document, purpose: purpose)
            transport?.close();transport=nil
            gate.lock(); let current = !revoked && !paused && generation == snapshot; gate.unlock()
            if current { listener.result(result) }
        } catch let error as CitizenSDKError {
            gate.lock(); let current = !revoked && !paused && generation == snapshot; gate.unlock()
            // 帧错误与结果使用同一采集代次；暂停、恢复或关闭后的旧帧不得上报。 / Frame errors and results use the same collection times; old frames after suspension, resumption or closure shall not be escalated.
            if error.code != .notFound && error.code != .busy && current { listener.error(error) }
        } catch {
            gate.lock(); let current = !revoked && !paused && generation == snapshot; gate.unlock()
            if current { listener.error(CitizenSDKError(.decode, "QR frame could not be decoded")) }
        }
    }
}
// 归并同功能Apple SDK声明与实现，保持原接口、访问边界和资源生命周期。 / The declaration and implementation of Apple SDK with the same function, maintaining the original interface, access boundary and resource lifecycle.

// 复制并校验Core公开读取结果，构造Apple模型。 / Copy and verify the Core public reading results to construct the Apple model.


/// 将保留的 Core 结果句柄解码为不含秘密的 Swift 值类型。 / Decodes retained Core result handles into secret-free Swift value types.
internal enum Read {
    static func qr(_ result: UInt64, kind: UInt32) throws -> String {
        try inspect(result, kind: kind) {
            var required: UInt64 = 0
            try Checks.requireOK(citizensdk_result_copy_qr(result, nil, 0, &required), "Core QR result length is invalid")
            guard required > 0, required <= 65_536 else { throw CitizenSDKError(.integrity, "Core QR result exceeds its limit") }
            var output = Data(count: Int(required))
            let capacity = required
            let status = output.withUnsafeMutableBytes {
                citizensdk_result_copy_qr(result, $0.bindMemory(to: UInt8.self).baseAddress, capacity, &required)
            }
            try Checks.requireOK(status, "Core QR result copy failed")
            guard required == capacity, let json = String(data: output, encoding: .utf8) else {
                throw CitizenSDKError(.integrity, "Core QR result is not exact UTF-8")
            }
            return json
        }
    }

    static func empty(_ result: UInt64) throws {
        try inspect(result, kind: 0) { () }
    }

    static func block(_ result: UInt64) throws -> CitizenBlockRef {
        try inspect(result, kind: 1) {
            var value = citizensdk_block_ref_t()
            prepare(&value.struct_size, &value.abi_version, citizensdk_block_ref_t.self)
            try Checks.requireOK(citizensdk_result_get_block_ref(result, &value), "Core block result is invalid")
            return try block(value)
        }
    }

    static func syncStatus(_ result: UInt64) throws -> CitizenChainSyncStatus {
        try inspect(result, kind: 24) {
            var value = citizensdk_chain_sync_status_info_t()
            prepare(&value.struct_size, &value.abi_version, citizensdk_chain_sync_status_info_t.self)
            try Checks.requireOK(citizensdk_result_get_sync_status(result, &value),
                                           "Core sync status is invalid")
            let best = try block(value.best), finalized = try block(value.finalized)
            guard best.finality == .best, finalized.finality == .finalized,
                  finalized.number <= best.number else {
                throw CitizenSDKError(.integrity, "Core sync anchors are inconsistent")
            }
            return CitizenChainSyncStatus(peerCount: value.peer_count,
                                          isSyncing: try boolean(value.is_syncing),
                                          isUsable: try boolean(value.is_usable),
                                          best: best, finalized: finalized)
        }
    }

    static func storage(_ result: UInt64) throws -> Data? {
        try inspect(result, kind: 2) {
            var present: UInt8 = 0, required: UInt64 = 0
            try Checks.requireOK(
                citizensdk_result_copy_storage(result, &present, nil, 0, &required),
                "Core storage result size is invalid")
            guard required <= 64 * 1_024 * 1_024 else {
                throw CitizenSDKError(.integrity, "Core storage result exceeds 64 MiB")
            }
            let output = try copy(required) { pointer, capacity, confirmed in
                citizensdk_result_copy_storage(result, &present, pointer, capacity, confirmed)
            }
            return try boolean(present) ? output : nil
        }
    }

    static func storageBatch(_ result: UInt64) throws -> [Data?] {
        try inspect(result, kind: 3) {
            var count: UInt32 = 0
            try Checks.requireOK(citizensdk_result_get_storage_batch_count(result, &count),
                                           "Core storage batch count is invalid")
            guard count <= 1_024 else { throw CitizenSDKError(.integrity, "Core storage batch is too large") }
            var total: UInt64 = 0
            return try (0..<count).map { index in
                var present: UInt8 = 0, required: UInt64 = 0
                try Checks.requireOK(
                    citizensdk_result_copy_storage_batch_item(result, index, &present, nil, 0, &required),
                    "Core storage batch item size is invalid")
                guard required <= 64 * 1_024 * 1_024 - total else {
                    throw CitizenSDKError(.integrity, "Core storage batch exceeds 64 MiB")
                }
                total += required
                let output = try copy(required) { pointer, capacity, confirmed in
                    citizensdk_result_copy_storage_batch_item(
                        result, index, &present, pointer, capacity, confirmed)
                }
                return try boolean(present) ? output : nil
            }
        }
    }

    static func runtimeContext(_ result: UInt64) throws -> CitizenRuntimeContext {
        try inspect(result, kind: 4) {
            var value = citizensdk_runtime_context_info_t(), required: UInt64 = 0
            prepare(&value.struct_size, &value.abi_version, citizensdk_runtime_context_info_t.self)
            try Checks.requireOK(
                citizensdk_result_get_runtime_context(result, &value, nil, 0, &required),
                "Core runtime context size is invalid")
            guard required > 0, required <= 64 * 1_024 * 1_024 else {
                throw CitizenSDKError(.integrity, "Core runtime metadata is invalid")
            }
            let metadata = try copy(required) { pointer, capacity, confirmed in
                citizensdk_result_get_runtime_context(result, &value, pointer, capacity, confirmed)
            }
            return CitizenRuntimeContext(block: try block(value.block), specVersion: value.spec_version,
                                         transactionVersion: value.transaction_version, metadata: metadata)
        }
    }

    static func chainState(_ result: UInt64) throws -> CitizenChainState {
        try inspect(result, kind: 8) {
            var value = citizensdk_exported_state_info_t(), required: UInt64 = 0
            prepare(&value.struct_size, &value.abi_version, citizensdk_exported_state_info_t.self)
            try Checks.requireOK(
                citizensdk_result_get_exported_state(result, &value, nil, 0, &required),
                "Core chain state size is invalid")
            guard required > 0, required <= 256 * 1_024 else {
                throw CitizenSDKError(.integrity, "Core chain state database is invalid")
            }
            let database = try copy(required) { pointer, capacity, confirmed in
                citizensdk_result_get_exported_state(result, &value, pointer, capacity, confirmed)
            }
            return try CitizenChainState(formatVersion: value.format_version,
                                         finalized: block(value.finalized), database: database)
        }
    }

    static func blockHeader(_ result: UInt64) throws -> CitizenBlockHeader {
        try inspect(result, kind: 25) {
            var value = citizensdk_block_header_info_t(), required: UInt64 = 0
            prepare(&value.struct_size, &value.abi_version, citizensdk_block_header_info_t.self)
            try Checks.requireOK(
                citizensdk_result_get_block_header(result, &value, nil, 0, &required),
                "Core block header size is invalid")
            guard required <= 1_024 * 1_024 else {
                throw CitizenSDKError(.integrity, "Core block digest exceeds 1 MiB")
            }
            let digest = try copy(required) { pointer, capacity, confirmed in
                citizensdk_result_get_block_header(result, &value, pointer, capacity, confirmed)
            }
            return CitizenBlockHeader(block: try block(value.block), parentHash: fixed(value.parent_hash, 32),
                                      stateRoot: fixed(value.state_root, 32),
                                      extrinsicsRoot: fixed(value.extrinsics_root, 32), digest: digest)
        }
    }

    static func blockBody(_ result: UInt64) throws -> CitizenBlockBody {
        try inspect(result, kind: 26) {
            var value = citizensdk_block_body_info_t()
            prepare(&value.struct_size, &value.abi_version, citizensdk_block_body_info_t.self)
            try Checks.requireOK(citizensdk_result_get_block_body_info(result, &value),
                                           "Core block body info is invalid")
            guard value.extrinsic_count <= 16_384, value.total_bytes <= 64 * 1_024 * 1_024 else {
                throw CitizenSDKError(.integrity, "Core block body exceeds its limit")
            }
            var total: UInt64 = 0
            let extrinsics = try (0..<value.extrinsic_count).map { index -> Data in
                var required: UInt64 = 0
                try Checks.requireOK(
                    citizensdk_result_copy_block_body_extrinsic(result, index, nil, 0, &required),
                    "Core block extrinsic size is invalid")
                guard required > 0, required <= value.total_bytes - total else {
                    throw CitizenSDKError(.integrity, "Core block extrinsic length is invalid")
                }
                total += required
                return try copy(required) { pointer, capacity, confirmed in
                    citizensdk_result_copy_block_body_extrinsic(result, index, pointer, capacity, confirmed)
                }
            }
            guard total == value.total_bytes else {
                throw CitizenSDKError(.integrity, "Core block body length is inconsistent")
            }
            return CitizenBlockBody(block: try block(value.block), extrinsics: extrinsics)
        }
    }

    static func balance(_ result: UInt64) throws -> CitizenAccountBalance {
        try inspect(result, kind: 9) {
            var value = citizensdk_account_balance_info_t()
            prepare(&value.struct_size, &value.abi_version, citizensdk_account_balance_info_t.self)
            try Checks.requireOK(citizensdk_result_get_account_balance(result, &value), "Core balance result is invalid")
            return try balance(value)
        }
    }

    static func balances(_ result: UInt64, accountIDs: [Data]) throws -> [CitizenAccountBalance] {
        try inspect(result, kind: 18) {
            var count: UInt32 = 0
            try Checks.requireOK(citizensdk_result_get_account_balance_count(result, &count),
                                           "Core balance count is invalid")
            guard count <= 1_990, Int(count) == accountIDs.count else {
                throw CitizenSDKError(.integrity, "Core balance result count differs from the request")
            }
            let values = try (0..<count).map { index in
                var value = citizensdk_account_balance_info_t()
                prepare(&value.struct_size, &value.abi_version, citizensdk_account_balance_info_t.self)
                try Checks.requireOK(citizensdk_result_get_account_balance_at(result, index, &value),
                                               "Core balance result is invalid")
                return try balance(value)
            }
            return try validateBalances(values, accountIDs: accountIDs)
        }
    }

    /// 只校验跨边界的结果完整性；账户解码、同块查询与余额计算仍唯一归 Rust。 / Only check the integrity of cross-border results; account decoding, same-block query and balance calculation are still unique to Rust.
    static func validateBalances(_ values: [CitizenAccountBalance], accountIDs: [Data]) throws -> [CitizenAccountBalance] {
        guard values.count == accountIDs.count, values.count <= 1_990,
              zip(values, accountIDs).allSatisfy({ $0.0.accountID == $0.1 }),
              values.allSatisfy({ $0.block.finality == .finalized && $0.block == values.first?.block }) else {
            throw CitizenSDKError(.integrity, "Core balance results do not match one finalized request")
        }
        return values
    }

    private static func balance(_ value: citizensdk_account_balance_info_t) throws -> CitizenAccountBalance {
        CitizenAccountBalance(block: try block(value.block), accountID: fixed(value.account_id.bytes, 32),
                              freeFen: u128(value.free_fen), reservedFen: u128(value.reserved_fen),
                              totalFen: u128(value.total_fen))
    }

    static func nonce(_ result: UInt64) throws -> CitizenAccountNonce {
        try inspect(result, kind: 10) {
            var value = citizensdk_account_nonce_info_t()
            prepare(&value.struct_size, &value.abi_version, citizensdk_account_nonce_info_t.self)
            try Checks.requireOK(citizensdk_result_get_account_nonce(result, &value), "Core nonce result is invalid")
            return CitizenAccountNonce(bestBlock: try block(value.best_block),
                                       accountID: fixed(value.account_id.bytes, 32), nonce: value.nonce)
        }
    }

    static func fee(_ result: UInt64) throws -> CitizenFeeSnapshot {
        try inspect(result, kind: 11) {
            var value = citizensdk_fee_snapshot_info_t()
            prepare(&value.struct_size, &value.abi_version, citizensdk_fee_snapshot_info_t.self)
            try Checks.requireOK(citizensdk_result_get_fee_snapshot(result, &value), "Core fee result is invalid")
            return CitizenFeeSnapshot(bestBlock: try block(value.best_block), feeRateParts: value.fee_rate_parts,
                                      minimumFeeFen: u128(value.minimum_fee_fen),
                                      existentialDepositFen: u128(value.existential_deposit_fen),
                                      FLAT_FEE: u128(value.FLAT_FEE))
        }
    }

    static func profile(_ result: UInt64) throws -> CitizenWalletProfile? {
        try inspect(result, kind: 12) { try walletProfile(result) }
    }

    static func walletState(_ result: UInt64) throws -> CitizenWalletState {
        try inspect(result, kind: 21) {
            var stateInfo = citizensdk_wallet_state_info_t()
            prepare(&stateInfo.struct_size, &stateInfo.abi_version, citizensdk_wallet_state_info_t.self)
            try Checks.requireOK(citizensdk_result_get_wallet_state(result, &stateInfo),
                                           "Core wallet state is invalid")
            guard stateInfo.account_count <= UInt32(InputLimits.maximumCatalogAccounts),
                  stateInfo.has_default_account == 0 || stateInfo.has_default_account == 1,
                  (stateInfo.account_count == 0) == (stateInfo.has_default_account == 0) else {
                throw CitizenSDKError(.integrity, "Core wallet state descriptor is inconsistent")
            }
            let accounts = try (0..<stateInfo.account_count).map { index -> CitizenWalletStateAccount in
                var info = citizensdk_wallet_state_account_info_t()
                prepare(&info.struct_size, &info.abi_version, citizensdk_wallet_state_account_info_t.self)
                var cc58Required: UInt64 = 0, nameRequired: UInt64 = 0
                try Checks.requireOK(
                    citizensdk_result_get_wallet_state_account(result, index, &info, nil, 0,
                                                               &cc58Required, nil, 0, &nameRequired),
                    "Core wallet state account size query failed"
                )
                let pair = try copyPair(cc58Required, nameRequired) { cc58, cc58Capacity, cc58Out,
                                                                       name, nameCapacity, nameOut in
                    citizensdk_result_get_wallet_state_account(result, index, &info, cc58, cc58Capacity,
                                                               cc58Out, name, nameCapacity, nameOut)
                }
                guard let mode = CitizenWalletSignMode(rawValue: info.sign_mode),
                      info.has_account_index == 0 || info.has_account_index == 1,
                      info.is_default == (index == 0 ? 1 : 0),
                      (mode == .hot) == (info.wallet_index == 0 && info.has_account_index == 1),
                      (mode == .cold) == (info.wallet_index != 0 && info.has_account_index == 0) else {
                    throw CitizenSDKError(.integrity, "Core wallet state account is inconsistent")
                }
                return CitizenWalletStateAccount(
                    signMode: mode, walletIndex: info.wallet_index,
                    accountIndex: info.has_account_index == 1 ? info.account_index : nil,
                    accountID: fixed(info.account_id.bytes, 32), cc58Address: try text(pair.0),
                    name: try text(pair.1), createdAtMillis: info.created_at_millis,
                    isDefault: info.is_default == 1
                )
            }
            let coldWalletIndices = accounts.filter { $0.signMode == .cold }.map(\.walletIndex)
            let hotAccountIndices = accounts.filter { $0.signMode == .hot }.compactMap(\.accountIndex)
            guard accounts.allSatisfy({ $0.signMode == .cold || ($0.accountIndex ?? UInt32.max) <= InputLimits.maximumAccountIndex }) else {
                throw CitizenSDKError(.integrity, "Core wallet state account index exceeds the limit")
            }
            guard Set(accounts.map(\.accountID)).count == accounts.count else {
                throw CitizenSDKError(.integrity, "Core wallet state account ID is duplicated")
            }
            guard Set(coldWalletIndices).count == coldWalletIndices.count else {
                throw CitizenSDKError(.integrity, "Core wallet state cold wallet index is duplicated")
            }
            // Core 允许同一热钱包的经典和抗量子账户共享派生序号。
            let hotIndexCounts = Dictionary(hotAccountIndices.map { ($0, 1) }, uniquingKeysWith: +)
            guard hotIndexCounts.values.allSatisfy({ $0 <= 2 }) else {
                throw CitizenSDKError(.integrity, "Core wallet state hot account index appears more than twice")
            }
            guard stateInfo.has_default_account == 0 || accounts.first?.accountID == fixed(stateInfo.default_account_id.bytes, 32) else {
                throw CitizenSDKError(.integrity, "Core wallet state default account differs from the first account")
            }
            var profileInfo = citizensdk_wallet_profile_info_t()
            prepare(&profileInfo.struct_size, &profileInfo.abi_version, citizensdk_wallet_profile_info_t.self)
            try Checks.requireOK(citizensdk_result_get_wallet_profile(result, &profileInfo),
                                           "Core wallet state hot profile is invalid")
            let hotProfile: CitizenWalletProfile?
            if profileInfo.present == 0 {
                hotProfile = nil
            } else {
                guard profileInfo.present == 1,
                      let origin = CitizenWalletOrigin(rawValue: profileInfo.origin) else {
                    throw CitizenSDKError(.integrity, "Core wallet state profile descriptor is invalid")
                }
                let hotAccounts = accounts.filter { $0.signMode == .hot }.map {
                    CitizenWalletAccount(index: $0.accountIndex!, accountID: $0.accountID,
                                         cc58Address: $0.cc58Address, name: $0.name,
                                         createdAtMillis: $0.createdAtMillis,
                                         active: $0.accountID == fixed(profileInfo.active_account_id.bytes, 32))
                }
                let master = fixed(profileInfo.master_account_id.bytes, 32)
                let active = fixed(profileInfo.active_account_id.bytes, 32)
                guard profileInfo.wallet_index == 0,
                      !hotAccounts.isEmpty,
                      hotAccounts.count == Int(profileInfo.account_count),
                      hotAccounts.filter(\.active).count == 1,
                      hotAccounts.contains(where: { $0.active && $0.accountID == active }),
                      hotAccounts.contains(where: { $0.index == 0 && $0.accountID == master }) else {
                    throw CitizenSDKError(.integrity, "Core wallet state hot profile closure drifted")
                }
                hotProfile = CitizenWalletProfile(walletName: try walletName(result), origin: origin, walletIndex: profileInfo.wallet_index,
                                                  createdAtMillis: profileInfo.created_at_millis,
                                                  masterAccountID: master,
                                                  activeAccountID: active,
                                                  accounts: hotAccounts)
            }
            guard hotProfile != nil || accounts.allSatisfy({ $0.signMode == .cold }) else {
                throw CitizenSDKError(.integrity, "Core exposes hot wallet accounts without a profile")
            }
            var diagnosticCount: UInt32 = 0
            try Checks.requireOK(citizensdk_wallet_state_get_diagnostic_count(result, &diagnosticCount), "诊断数量读取失败")
            guard diagnosticCount <= 1991 else { throw CitizenSDKError(.integrity, "诊断数量越界") }
            var walletIndices = Set(accounts.map(\.walletIndex))
            var accountIDs = Set(accounts.map(\.accountID))
            let diagnostics = try (0..<diagnosticCount).map { index -> CitizenWalletDiagnostic in
                var info = citizensdk_wallet_diagnostic_info_v1_t()
                prepare(&info.struct_size, &info.abi_version, citizensdk_wallet_diagnostic_info_v1_t.self)
                try Checks.requireOK(citizensdk_wallet_state_get_diagnostic_at(result, index, &info), "诊断读取失败")
                let id = fixed(info.account_id.bytes, 32)
                guard info.has_cc58_address <= 1, info.sign_mode <= 2, (1...3).contains(info.diagnostic_reason),
                      info.cleanup_account_count <= UInt32(InputLimits.maximumWalletAccounts), info.delete_wallet_wide_key <= 1,
                      info.cleanup_account_count > 0 || info.delete_wallet_wide_key == 0,
                      (1...120).contains(info.wallet_name_len), info.cc58_address_len <= 128,
                      info.has_cc58_address != 0 || info.cc58_address_len == 0,
                      walletIndices.insert(info.wallet_index).inserted, accountIDs.insert(id).inserted else {
                    throw CitizenSDKError(.integrity, "诊断事实不一致")
                }
                let name = try text(copy(info.wallet_name_len) {
                    citizensdk_wallet_state_copy_diagnostic_text(result, index, 1, $0, $1, $2)
                })
                guard try InputLimits.accountName(name) == name else { throw CitizenSDKError(.integrity, "诊断名称无效") }
                let address: String? = info.has_cc58_address == 0 ? nil : try text(copy(info.cc58_address_len) {
                    citizensdk_wallet_state_copy_diagnostic_text(result, index, 2, $0, $1, $2)
                })
                let cleanupIDs = try (0..<info.cleanup_account_count).map { accountIndex -> Data in
                    var account = citizensdk_account_id_t()
                    try Checks.requireOK(citizensdk_wallet_state_get_diagnostic_cleanup_account(result, index, accountIndex, &account),
                                                   "清理账户目标复制失败")
                    return fixed(account.bytes, 32)
                }
                guard zip(cleanupIDs, cleanupIDs.dropFirst()).allSatisfy({ $0.0.lexicographicallyPrecedes($0.1) }) else {
                    throw CitizenSDKError(.integrity, "清理账户目标顺序或唯一性无效")
                }
                let targets = cleanupIDs.isEmpty ? nil : CitizenWalletCleanupTargets(accountIDs: cleanupIDs, deleteWalletWideKey: info.delete_wallet_wide_key == 1)
                return CitizenWalletDiagnostic(walletIndex: info.wallet_index, walletName: name, accountID: id,
                    cc58Address: address, diagnosticReason: info.diagnostic_reason,
                    signMode: info.sign_mode == 0 ? nil : CitizenWalletSignMode(rawValue: info.sign_mode), cleanupTargets: targets)
            }
            var initialization: UInt32 = 0
            var cleanup: UInt8 = 0
            try Checks.requireOK(citizensdk_wallet_state_get_initialization(result, &initialization, &cleanup), "wallet state flags failed")
            guard initialization <= 2, cleanup <= 1,
                  (initialization == 1) == (!accounts.isEmpty || !diagnostics.isEmpty),
                  !(initialization == 0 && cleanup != 0) else {
                throw CitizenSDKError(.integrity, "wallet initialization facts disagree with the catalog")
            }
            var hasSelection: UInt8 = 0
            var selection: UInt32 = 0
            try Checks.requireOK(citizensdk_wallet_state_get_active_wallet(result, &hasSelection, &selection), "wallet selection failed")
            guard hasSelection <= 1, hasSelection == 1 || selection == 0,
                  hasSelection == 0 || walletIndices.contains(selection) else {
                throw CitizenSDKError(.integrity, "wallet selection is outside the catalog")
            }
            let removed = try (0..<stateInfo.removed_account_count).map { index -> Data in
                var id = citizensdk_account_id_t()
                try Checks.requireOK(citizensdk_wallet_state_get_removed_account(result, index, &id), "删除账户读取失败")
                return fixed(id.bytes, 32)
            }
            let removedSet = Set(removed)
            guard removedSet.count == removed.count, accounts.allSatisfy({ !removedSet.contains($0.accountID) }) else {
                throw CitizenSDKError(.integrity, "删除回执与钱包目录不一致")
            }
            return CitizenWalletState(revision: stateInfo.revision, hotProfile: hotProfile, accounts: accounts,
                                      initializationState: initialization, cleanupPending: cleanup != 0,
                                      activeWalletIndex: hasSelection == 1 ? selection : nil, removedAccountIDs: removed, diagnostics: diagnostics)
        }
    }

    static func accounts(_ result: UInt64) throws -> [CitizenWalletAccount] {
        try inspect(result, kind: 13) { try walletAccounts(result) }
    }

    static func signature(_ result: UInt64) throws -> CitizenSignature {
        try inspect(result, kind: 14) {
            var required: UInt64 = 0
            try Checks.requireOK(citizensdk_result_get_signature_bytes(result, nil, 0, &required), "signature size")
            guard required == 64 || required == 5261 else { throw CitizenSDKError(.integrity, "invalid signature size") }
            var bytes = Data(count: Int(required))
            let code = bytes.withUnsafeMutableBytes { citizensdk_result_get_signature_bytes(result, $0.bindMemory(to: UInt8.self).baseAddress, required, &required) }
            try Checks.requireOK(code, "Core signature result is invalid")
            return try CitizenSignature(bytes)
        }
    }




    static func signingOutcome(_ result: UInt64) throws -> CitizenSigningOutcome {
        try inspect(result, kind: 22) {
            var info = citizensdk_signing_outcome_info_t()
            prepare(&info.struct_size, &info.abi_version, citizensdk_signing_outcome_info_t.self)
            var signatureRequired: UInt64 = 0
            var sessionRequired: UInt64 = 0
            var requestRequired: UInt64 = 0
            try Checks.requireOK(
                citizensdk_result_get_signing_outcome(
                    result, &info, nil, 0, &signatureRequired, nil, 0,
                    &sessionRequired, nil, 0, &requestRequired),
                "Core signing outcome size query failed"
            )
            guard signatureRequired <= 5261, sessionRequired <= 128, requestRequired <= 2_331 else {
                throw CitizenSDKError(.integrity, "Core signing outcome exceeds its limits")
            }
            let values = try copyThree(signatureRequired, sessionRequired, requestRequired) {
                signature, signatureCapacity, signatureOut,
                session, sessionCapacity, sessionOut,
                request, requestCapacity, requestOut in
                citizensdk_result_get_signing_outcome(
                    result, &info, signature, signatureCapacity, signatureOut,
                    session, sessionCapacity, sessionOut,
                    request, requestCapacity, requestOut)
            }
            let accountID = fixed(info.account_id.bytes, 32)
            let payloadHash = fixed(info.payload_hash, 32)
            switch info.status {
            case CITIZENSDK_SIGNING_COMPLETED:
                guard (values.0.count == 64 || values.0.count == 5261), values.1.isEmpty, values.2.isEmpty else {
                    throw CitizenSDKError(.integrity, "Core completed signing outcome is inconsistent")
                }
                return .completed(accountID: accountID, payloadHash: payloadHash,
                                  signature: try CitizenSignature(values.0))
            case CITIZENSDK_SIGNING_EXTERNAL_PENDING:
                guard values.0.isEmpty, (16...128).contains(values.1.count), !values.2.isEmpty,
                      info.transport == CITIZENSDK_EXTERNAL_SIGNER_QR_V1 else {
                    throw CitizenSDKError(.integrity, "Core pending signing outcome is inconsistent")
                }
                return .externalPending(
                    accountID: accountID, payloadHash: payloadHash, transport: .qrV1,
                    expiresAt: info.expires_at, sessionID: try text(values.1),
                    transportRequest: try text(values.2))
            default:
                throw CitizenSDKError(.integrity, "Core returned an unknown signing outcome")
            }
        }
    }

    static func defaultAccountChange(_ result: UInt64) throws -> CitizenDefaultAccountChangeOutcome {
        try inspect(result, kind: 23) {
            var info = citizensdk_default_account_change_info_t()
            prepare(&info.struct_size, &info.abi_version, citizensdk_default_account_change_info_t.self)
            var sessionRequired: UInt64 = 0
            var requestRequired: UInt64 = 0
            try Checks.requireOK(
                citizensdk_result_get_default_account_change(
                    result, &info, nil, 0, &sessionRequired, nil, 0, &requestRequired),
                "Core default-account change size query failed"
            )
            guard sessionRequired <= 128, requestRequired <= 2_331 else {
                throw CitizenSDKError(.integrity, "Core default-account change exceeds its limits")
            }
            let values = try copyPair(sessionRequired, requestRequired) {
                session, sessionCapacity, sessionOut, request, requestCapacity, requestOut in
                citizensdk_result_get_default_account_change(
                    result, &info, session, sessionCapacity, sessionOut,
                    request, requestCapacity, requestOut)
            }
            let current = fixed(info.current_default_account_id.bytes, 32)
            let payloadHash = fixed(info.payload_hash, 32)
            switch info.status {
            case CITIZENSDK_SIGNING_COMPLETED:
                guard values.0.isEmpty, values.1.isEmpty else {
                    throw CitizenSDKError(.integrity, "Core completed default-account change is inconsistent")
                }
                return .completed(currentDefaultAccountID: current, payloadHash: payloadHash,
                                  committedRevision: info.committed_revision)
            case CITIZENSDK_SIGNING_EXTERNAL_PENDING:
                guard (16...128).contains(values.0.count), !values.1.isEmpty,
                      info.transport == CITIZENSDK_EXTERNAL_SIGNER_QR_V1 else {
                    throw CitizenSDKError(.integrity, "Core pending default-account change is inconsistent")
                }
                return .externalPending(
                    currentDefaultAccountID: current, payloadHash: payloadHash, transport: .qrV1,
                    expiresAt: info.expires_at, sessionID: try text(values.0),
                    transportRequest: try text(values.1))
            default:
                throw CitizenSDKError(.integrity, "Core returned an unknown default-account change outcome")
            }
        }
    }

    static func preparedWallet(_ result: UInt64) throws -> UInt64 {
        try inspect(result, kind: 15) {
            var value = citizensdk_prepared_wallet_info_t()
            prepare(&value.struct_size, &value.abi_version, citizensdk_prepared_wallet_info_t.self)
            try Checks.requireOK(citizensdk_result_get_prepared_wallet(result, &value), "Core prepared wallet result is invalid")
            guard value.prepared_wallet != 0 else { throw CitizenSDKError(.integrity, "Core returned an empty prepared wallet") }
            return value.prepared_wallet
        }
    }

    static func preparedTransaction(_ result: UInt64) throws
        -> (UInt64, CitizenPreparedTransaction) {
        try inspect(result, kind: 27) {
            var value = citizensdk_prepared_transaction_info_t()
            prepare(
                &value.struct_size,
                &value.abi_version,
                citizensdk_prepared_transaction_info_t.self
            )
            try Checks.requireOK(
                citizensdk_result_get_prepared_transaction(result, &value),
                "Core prepared transaction result is invalid"
            )
            let identifier = fixed(value.preparation_id, 16)
                .map { String(format: "%02x", $0) }.joined()
            let best = try block(value.best_block)
            guard value.prepared_transaction != 0, best.finality == .best else {
                throw CitizenSDKError(.integrity, "Core prepared transaction ownership is invalid")
            }
            return (
                value.prepared_transaction,
                CitizenPreparedTransaction(
                    preparationID: "0x" + identifier,
                    sourceAccountID: fixed(value.source_account_id.bytes, 32),
                    callDataHash: fixed(value.call_data_hash, 32),
                    bestBlock: best,
                    runtimeSpecNumber: value.runtime_spec_number,
                    transactionFormatNumber: value.transaction_format_number,
                    nonce: value.nonce
                )
            )
        }
    }

    static func transactionExecution(_ result: UInt64) throws -> CitizenTransactionExecution {
        try inspect(result, kind: 28) {
            var info = citizensdk_transaction_execution_info_t()
            prepare(&info.struct_size, &info.abi_version, citizensdk_transaction_execution_info_t.self)
            var sessionRequired: UInt64 = 0, requestRequired: UInt64 = 0, reasonRequired: UInt64 = 0
            try Checks.requireOK(
                citizensdk_result_get_transaction_execution(
                    result, &info, nil, 0, &sessionRequired, nil, 0, &requestRequired,
                    nil, 0, &reasonRequired),
                "Core transaction execution size query failed"
            )
            guard sessionRequired <= 128, requestRequired <= 2_331, reasonRequired <= 4_096 else {
                throw CitizenSDKError(.integrity, "Core transaction execution text exceeds limits")
            }
            let textValues = try copyThree(sessionRequired, requestRequired, reasonRequired) {
                session, sessionCapacity, sessionOut, request, requestCapacity, requestOut,
                reason, reasonCapacity, reasonOut in
                citizensdk_result_get_transaction_execution(
                    result, &info, session, sessionCapacity, sessionOut,
                    request, requestCapacity, requestOut, reason, reasonCapacity, reasonOut)
            }
            let id = "0x" + fixed(info.execution_id, 16).map { String(format: "%02x", $0) }.joined()
            let source = fixed(info.source_account_id.bytes, 32)
            let callHash = fixed(info.call_data_hash, 32)
            switch info.status {
            case CITIZENSDK_TRANSACTION_EXECUTION_EXTERNAL_PENDING:
                guard info.transport == CITIZENSDK_EXTERNAL_SIGNER_QR_V1,
                      info.expires_at > 0, !textValues.1.isEmpty else {
                    throw CitizenSDKError(.integrity, "Core external execution is invalid")
                }
                return .externalSigningPending(CitizenTransactionExternalSigningPending(
                    executionID: id, sourceAccountID: source, callDataHash: callHash,
                    expiresAt: info.expires_at, qrRequest: try text(textValues.1)))
            case CITIZENSDK_TRANSACTION_EXECUTION_FINALIZED_SUCCESS,
                 CITIZENSDK_TRANSACTION_EXECUTION_FINALIZED_FAILED:
                let status: CitizenExecutionStatus = info.status == CITIZENSDK_TRANSACTION_EXECUTION_FINALIZED_SUCCESS ? .success : .failed
                let execution = CitizenExecution(
                    status: status, reasonOrDispatchVariant: info.dispatch_variant,
                    block: info.has_block == 0 ? nil : try block(info.block),
                    extrinsicIndex: info.has_extrinsic_index == 0 ? nil : info.extrinsic_index,
                    palletIndex: info.has_module_failure == 0 ? nil : UInt8(info.pallet_index),
                    errorIndex: info.has_module_failure == 0 ? nil : UInt8(info.error_index))
                return .completed(CitizenTransactionExecutionCompleted(
                    executionID: id, sourceAccountID: source, callDataHash: callHash,
                    transactionHash: fixed(info.transaction_hash, 32),
                    resolution: status == .success ? .finalizedSuccess : .finalizedFailed,
                    execution: execution, poolRejectionReason: nil, replacementHash: nil))
            case CITIZENSDK_TRANSACTION_EXECUTION_POOL_REJECTED:
                guard !textValues.2.isEmpty else {
                    throw CitizenSDKError(.integrity, "Core pool rejection reason is empty")
                }
                return .completed(CitizenTransactionExecutionCompleted(
                    executionID: id, sourceAccountID: source, callDataHash: callHash,
                    transactionHash: fixed(info.transaction_hash, 32), resolution: .poolRejected,
                    execution: nil, poolRejectionReason: try text(textValues.2),
                    replacementHash: info.has_replacement_hash == 0 ? nil : fixed(info.replacement_hash, 32)))
            default:
                throw CitizenSDKError(.integrity, "Core transaction execution status is unknown")
            }
        }
    }

    static func transactionHistoryPage(_ result: UInt64) throws -> CitizenTransactionHistoryPage {
        try inspect(result, kind: 17) {
            var info = citizensdk_transaction_history_page_info_t()
            prepare(&info.struct_size, &info.abi_version,
                    citizensdk_transaction_history_page_info_t.self)
            try Checks.requireOK(
                citizensdk_result_get_transaction_history_page(result, &info),
                "Core transaction history page is invalid")
            guard info.record_count <= 100,
                  info.has_next_before_execution_id == 0 || info.has_next_before_execution_id == 1 else {
                throw CitizenSDKError(.integrity, "Core transaction history page exceeds the public contract")
            }
            let records = try (0..<info.record_count).map { try transactionHistoryRecord(result, $0) }
            let next = info.has_next_before_execution_id == 0 ? nil
                : executionID(info.next_before_execution_id)
            return CitizenTransactionHistoryPage(
                revision: info.revision,
                records: records,
                nextBeforeExecutionID: next)
        }
    }

    static func capabilities(_ snapshot: citizensdk_capability_snapshot_t) throws -> CitizenSDKCapabilities {
        guard snapshot.struct_size >= UInt32(MemoryLayout<citizensdk_capability_snapshot_t>.size),
              snapshot.abi_version == CITIZENSDK_ABI_VERSION, snapshot.count == 10 else {
            throw CitizenSDKError(.integrity, "Core capability snapshot ABI is invalid")
        }
        let statuses: [CitizenCapabilityStatus] = try withUnsafeBytes(of: snapshot.statuses) { bytes in
            let typed = bytes.bindMemory(to: citizensdk_capability_status_t.self)
            guard typed.count >= 10 else { throw CitizenSDKError(.integrity, "Core capability tuple is truncated") }
            return try (0..<10).map { index in
                let value = typed[index]
                guard let name = CitizenCapabilityName(rawValue: value.name),
                      let reason = CitizenCapabilityReason(rawValue: value.reason) else {
                    throw CitizenSDKError(.integrity, "Core returned an unknown capability value")
                }
                return CitizenCapabilityStatus(name: name, reason: reason, supported: try boolean(value.supported),
                                               available: try boolean(value.available), enabled: try boolean(value.enabled),
                                               ready: try boolean(value.ready))
            }
        }
        guard Set(statuses.map(\.name)).count == 10 else {
            throw CitizenSDKError(.integrity, "Core capability snapshot contains duplicate names")
        }
        return CitizenSDKCapabilities(revision: snapshot.revision, statuses: statuses)
    }

    private static func inspect<T>(_ result: UInt64, kind: UInt32, body: () throws -> T) throws -> T {
        var info = citizensdk_result_info_t()
        prepare(&info.struct_size, &info.abi_version, citizensdk_result_info_t.self)
        try Checks.requireOK(citizensdk_result_get_info(result, &info), "Core result identity is invalid")
        if info.error_code != 0 {
            var rawStage: citizensdk_failure_stage_t = 0
            try Checks.requireOK(
                citizensdk_result_get_failure_stage(result, &rawStage),
                "Core failure stage is invalid"
            )
            guard let stage = CitizenSDKFailureStage(rawValue: rawStage) else {
                throw CitizenSDKError(.integrity, "Core returned an unknown failure stage")
            }
            let message = try resultErrorMessage(result)
            throw CitizenSDKError(
                .checked(info.error_code),
                message.isEmpty ? "CitizenSDK operation failed" : message,
                stage: stage
            )
        }
        guard info.kind == kind else {
            throw CitizenSDKError(.integrity, "Core returned result kind \(info.kind), expected \(kind)")
        }
        return try body()
    }

    private static func resultErrorMessage(_ result: UInt64) throws -> String {
        var required: UInt64 = 0
        try Checks.requireOK(citizensdk_result_copy_error_message(result, nil, 0, &required), "Core error text query failed")
        return try text(copy(required) { citizensdk_result_copy_error_message(result, $0, $1, $2) })
    }

    /// 名称必须来自同一结果，复制前按公开名称容量限定，不能二次读取当前目录。 / The name must come from the same result. Before copying, it is limited by the capacity of the public name, and the current directory cannot be read twice.
    private static func walletName(_ result: UInt64) throws -> String {
        var required: UInt64 = 0
        try Checks.requireOK(citizensdk_wallet_profile_copy_name(result, nil, 0, &required), "wallet name size query failed")
        guard (1...120).contains(required) else { throw CitizenSDKError(.integrity, "wallet name size is invalid") }
        return try text(copy(required) { citizensdk_wallet_profile_copy_name(result, $0, $1, $2) })
    }

    private static func walletProfile(_ result: UInt64) throws -> CitizenWalletProfile? {
        var info = citizensdk_wallet_profile_info_t()
        prepare(&info.struct_size, &info.abi_version, citizensdk_wallet_profile_info_t.self)
        try Checks.requireOK(citizensdk_result_get_wallet_profile(result, &info), "Core wallet profile is invalid")
        guard info.present == 0 || info.present == 1 else { throw CitizenSDKError(.integrity, "Core profile presence is invalid") }
        if info.present == 0 { return nil }
        guard info.account_count <= UInt32(InputLimits.maximumWalletAccounts), let origin = CitizenWalletOrigin(rawValue: info.origin) else {
            throw CitizenSDKError(.integrity, "Core wallet profile descriptor is invalid")
        }
        let accounts = try walletAccounts(result)
        guard accounts.count == Int(info.account_count) else { throw CitizenSDKError(.integrity, "Core wallet account count drifted") }
        return CitizenWalletProfile(walletName: try walletName(result), origin: origin, walletIndex: info.wallet_index,
                                    createdAtMillis: info.created_at_millis,
                                    masterAccountID: fixed(info.master_account_id.bytes, 32),
                                    activeAccountID: fixed(info.active_account_id.bytes, 32), accounts: accounts)
    }

    private static func walletAccounts(_ result: UInt64) throws -> [CitizenWalletAccount] {
        var count: UInt32 = 0
        try Checks.requireOK(citizensdk_result_get_wallet_account_count(result, &count), "Core wallet account count is invalid")
        guard count <= UInt32(InputLimits.maximumWalletAccounts) else { throw CitizenSDKError(.integrity, "Core wallet account count exceeds the contract") }
        return try (0..<count).map { index in
            var info = citizensdk_wallet_account_info_t()
            prepare(&info.struct_size, &info.abi_version, citizensdk_wallet_account_info_t.self)
            var cc58Required: UInt64 = 0
            var nameRequired: UInt64 = 0
            try Checks.requireOK(
                citizensdk_result_get_wallet_account(result, index, &info, nil, 0, &cc58Required, nil, 0, &nameRequired),
                "Core wallet account size query failed"
            )
            let pair = try copyPair(cc58Required, nameRequired) { cc58, cc58Capacity, cc58Out, name, nameCapacity, nameOut in
                citizensdk_result_get_wallet_account(result, index, &info, cc58, cc58Capacity, cc58Out,
                                                     name, nameCapacity, nameOut)
            }
            guard (info.is_active == 0 || info.is_active == 1), info.index <= InputLimits.maximumAccountIndex else { throw CitizenSDKError(.integrity, "Core wallet active flag is invalid") }
            return CitizenWalletAccount(index: info.index, accountID: fixed(info.account_id.bytes, 32),
                                        cc58Address: try text(pair.0), name: pair.1.isEmpty ? nil : try text(pair.1),
                                        createdAtMillis: info.created_at_millis, active: info.is_active == 1)
        }
    }

    private static func transactionHistoryRecord(_ result: UInt64, _ index: UInt32) throws
        -> CitizenTransactionHistoryRecord {
        var info = citizensdk_transaction_history_record_info_t()
        prepare(&info.struct_size, &info.abi_version,
                citizensdk_transaction_history_record_info_t.self)
        var reasonRequired: UInt64 = 0
        try Checks.requireOK(
            citizensdk_result_get_transaction_history_record(
                result, index, &info, nil, 0, &reasonRequired),
            "Core transaction history record size query failed"
        )
        guard reasonRequired <= 4_096 else {
            throw CitizenSDKError(.integrity, "Core transaction history reason exceeds the public contract")
        }
        let reason = try copy(reasonRequired) { pointer, capacity, outRequired in
            citizensdk_result_get_transaction_history_record(
                result, index, &info, pointer, capacity, outRequired)
        }
        guard let status = CitizenTransactionHistoryStatus(rawValue: info.status),
              info.has_block == 0 || info.has_block == 1,
              info.has_execution == 0 || info.has_execution == 1,
              info.has_replacement_hash == 0 || info.has_replacement_hash == 1 else {
            throw CitizenSDKError(.integrity, "Core history status is invalid")
        }
        return CitizenTransactionHistoryRecord(
            executionID: executionID(info.execution_id),
            sourceAccountID: fixed(info.source_account_id.bytes, 32),
            callDataHash: fixed(info.call_data_hash, 32),
            transactionHash: fixed(info.transaction_hash, 32), status: status,
            block: info.has_block == 0 ? nil : try block(info.block),
            execution: info.has_execution == 0 ? nil : try execution(info.execution),
            replacementHash: info.has_replacement_hash == 0 ? nil : fixed(info.replacement_hash, 32),
            createdAtMillis: info.created_at_millis, updatedAtMillis: info.updated_at_millis,
            poolRejectionReason: reason.isEmpty ? nil : try text(reason)
        )
    }

    private static func executionID(_ value: citizensdk_transaction_execution_id_t) -> String {
        "0x" + fixed(value.bytes, 16).map { String(format: "%02x", $0) }.joined()
    }

    private static func block(_ value: citizensdk_block_ref_t) throws -> CitizenBlockRef {
        guard value.struct_size >= UInt32(MemoryLayout<citizensdk_block_ref_t>.size), value.abi_version == CITIZENSDK_ABI_VERSION,
              let finality = CitizenFinality(rawValue: value.finality) else {
            throw CitizenSDKError(.integrity, "Core block reference ABI is invalid")
        }
        return try CitizenBlockRef(hash: fixed(value.hash, 32), number: value.number, finality: finality)
    }

    private static func execution(_ value: citizensdk_execution_info_t) throws -> CitizenExecution {
        guard value.struct_size >= UInt32(MemoryLayout<citizensdk_execution_info_t>.size), value.abi_version == CITIZENSDK_ABI_VERSION,
              let status = CitizenExecutionStatus(rawValue: value.status) else {
            throw CitizenSDKError(.integrity, "Core execution descriptor is invalid")
        }
        return CitizenExecution(status: status, reasonOrDispatchVariant: value.reason_or_dispatch_variant,
                                block: value.has_block == 0 ? nil : try block(value.block),
                                extrinsicIndex: value.has_extrinsic_index == 0 ? nil : value.extrinsic_index,
                                palletIndex: value.has_module == 0 ? nil : value.pallet_index,
                                errorIndex: value.has_module == 0 ? nil : value.error_index)
    }

    private static func u128(_ value: citizensdk_u128_t) -> CitizenU128 {
        CitizenU128(low: value.low, high: value.high)
    }

    private static func prepare<T>(_ size: inout UInt32, _ version: inout UInt32, _ type: T.Type) {
        size = UInt32(MemoryLayout<T>.size)
        version = CITIZENSDK_ABI_VERSION
    }

    private static func fixed<T>(_ value: T, _ count: Int) -> Data {
        withUnsafeBytes(of: value) { Data($0.prefix(count)) }
    }

    private static func boolean(_ value: UInt8) throws -> Bool {
        guard value == 0 || value == 1 else { throw CitizenSDKError(.integrity, "Core boolean is invalid") }
        return value == 1
    }

    private static func text(_ data: Data) throws -> String {
        guard let value = String(data: data, encoding: .utf8) else { throw CitizenSDKError(.integrity, "Core UTF-8 text is invalid") }
        return value
    }

    private static func copy(_ required: UInt64,
                             call: (UnsafeMutablePointer<UInt8>?, UInt64, UnsafeMutablePointer<UInt64>) -> Int32) throws -> Data {
        guard required <= UInt64(Int.max) else { throw CitizenSDKError(.integrity, "Core byte result is too large") }
        var output = Data(count: Int(required))
        var confirmed = required
        let code = output.withUnsafeMutableBytes {
            call($0.bindMemory(to: UInt8.self).baseAddress, UInt64($0.count), &confirmed)
        }
        try Checks.requireOK(code, "Core byte result copy failed")
        guard confirmed == required else { throw CitizenSDKError(.integrity, "Core byte result length changed") }
        return output
    }

    private static func copyPair(
        _ first: UInt64, _ second: UInt64,
        call: (UnsafeMutablePointer<UInt8>?, UInt64, UnsafeMutablePointer<UInt64>,
               UnsafeMutablePointer<UInt8>?, UInt64, UnsafeMutablePointer<UInt64>) -> Int32
    ) throws -> (Data, Data) {
        guard first <= UInt64(Int.max), second <= UInt64(Int.max) else { throw CitizenSDKError(.integrity, "Core pair result is too large") }
        var a = Data(count: Int(first)), b = Data(count: Int(second))
        var ac = first, bc = second
        let code = a.withUnsafeMutableBytes { ap in b.withUnsafeMutableBytes { bp in
            call(ap.bindMemory(to: UInt8.self).baseAddress, UInt64(ap.count), &ac,
                 bp.bindMemory(to: UInt8.self).baseAddress, UInt64(bp.count), &bc)
        } }
        try Checks.requireOK(code, "Core pair result copy failed")
        guard ac == first, bc == second else { throw CitizenSDKError(.integrity, "Core pair result length changed") }
        return (a, b)
    }

    private static func copyThree(
        _ first: UInt64, _ second: UInt64, _ third: UInt64,
        call: (UnsafeMutablePointer<UInt8>?, UInt64, UnsafeMutablePointer<UInt64>,
               UnsafeMutablePointer<UInt8>?, UInt64, UnsafeMutablePointer<UInt64>,
               UnsafeMutablePointer<UInt8>?, UInt64, UnsafeMutablePointer<UInt64>) -> Int32
    ) throws -> (Data, Data, Data) {
        guard first <= UInt64(Int.max), second <= UInt64(Int.max), third <= UInt64(Int.max) else {
            throw CitizenSDKError(.integrity, "Core triple result is too large")
        }
        var a = Data(count: Int(first)), b = Data(count: Int(second)), c = Data(count: Int(third))
        var ac = first, bc = second, cc = third
        let code = a.withUnsafeMutableBytes { ap in b.withUnsafeMutableBytes { bp in c.withUnsafeMutableBytes { cp in
            call(ap.bindMemory(to: UInt8.self).baseAddress, UInt64(ap.count), &ac,
                 bp.bindMemory(to: UInt8.self).baseAddress, UInt64(bp.count), &bc,
                 cp.bindMemory(to: UInt8.self).baseAddress, UInt64(cp.count), &cc)
        } } }
        try Checks.requireOK(code, "Core triple result copy failed")
        guard ac == first, bc == second, cc == third else { throw CitizenSDKError(.integrity, "Core triple result length changed") }
        return (a, b, c)
    }
}
// 归并同功能Apple SDK声明与实现，保持原接口、访问边界和资源生命周期。 / The declaration and implementation of Apple SDK with the same function, maintaining the original interface, access boundary and resource lifecycle.

// 关联真实异步操作的公开标识、完成值和取消能力。 / The public identification, completion value and cancellation ability associated with real asynchronous operations.


/// 原生公开操作的非秘密编号；与Core request_id独立，全进程单调且不回绕。 / The non-secret number of the native public operation; independent of Core request_id, the whole process is monotonous and does not go back.
internal final class OperationIdentifiers: @unchecked Sendable {
    static let shared = OperationIdentifiers()
    private let lock = NSLock()
    private var next: UInt64
    internal init(next: UInt64 = 1) { self.next = next }
    internal func allocate() throws -> String {
        lock.lock()
        defer { lock.unlock() }
        guard next != 0 else { throw CitizenSDKError(.unavailable, "operation identity space exhausted") }
        let value = next
        next = value == UInt64.max ? 0 : value + 1
        return String(value)
    }
}

/// 一个真实接纳操作的结果与取消关联；内部就绪锁存器的ID不进入公开通道。 / The result of a real acceptance operation is associated with the cancellation; the ID of the internally ready lock does not enter the public channel.
public final class CitizenSDKOperation<Value: Sendable>: @unchecked Sendable {
    public let operationID: String
    private let lock = NSLock()
    private var outcome: Result<Value, Error>?
    private var waiters: [(Result<Value, Error>) -> Void] = []
    private let cancelAction: () throws -> Bool

    internal init(operationID: String = UUID().uuidString, cancel: @escaping () throws -> Bool) {
        self.operationID = operationID
        self.cancelAction = cancel
    }

    public func value() async throws -> Value {
        try await withCheckedThrowingContinuation { continuation in
            observe { result in
                switch result {
                case let .success(value): continuation.resume(returning: value)
                case let .failure(error): continuation.resume(throwing: error)
                }
            }
        }
    }

    @discardableResult
    public func cancel() throws -> Bool { try cancelAction() }

    /// 只变换完成值，关联标识和取消仍属于同一真实Core操作。 / Only transform the completion value, and the association identification and cancellation are still the same real Core operation.
    internal func map<Output: Sendable>(_ transform: @escaping (Value) throws -> Output) -> CitizenSDKOperation<Output> {
        let output = CitizenSDKOperation<Output>(operationID: operationID, cancel: cancel)
        observe { result in output.complete(result.flatMap { value in Result { try transform(value) } }) }
        return output
    }

    internal func observe(_ observer: @escaping (Result<Value, Error>) -> Void) {
        lock.lock()
        if let outcome {
            lock.unlock()
            observer(outcome)
        } else {
            waiters.append(observer)
            lock.unlock()
        }
    }

    internal func complete(_ result: Result<Value, Error>) {
        lock.lock()
        guard outcome == nil else { lock.unlock(); return }
        outcome = result
        let callbacks = waiters
        waiters.removeAll(keepingCapacity: false)
        lock.unlock()
        callbacks.forEach { $0(result) }
    }
}

// 管理Apple一次性钱包准备资源的提交、消费和释放。 / Manage the submission, consumption and release of Apple disposable wallet preparation resources.


/// 无窗口的一次性准备资源；接纳失败可重试，接纳后的异步失败不恢复提交资格。 / One-time preparation resources without windows; acceptance failure can be retryed, and asynchronous failure after acceptance will not restore the submission qualification.
public final class CitizenSDKPreparedWallet: @unchecked Sendable, CustomStringConvertible {
    public var description: String { "CitizenSDKPreparedWallet(<redacted>)" }
    private enum State { case open, committing, committed, releasing, released }
    private let lock = NSLock()
    private let core: Core
    private let handle: UInt64
    private var state: State = .open
    private var phrases: [CitizenSDKRecoveryPhrase] = []
    private let released: ((CitizenSDKPreparedWallet) -> Void)?

    init(core: Core, handle: UInt64, released: ((CitizenSDKPreparedWallet) -> Void)? = nil) {
        self.core = core
        self.handle = handle
        self.released = released
    }

    public func recoveryPhrase() throws -> CitizenSDKRecoveryPhrase {
        try lock.withLock {
            guard state == .open else { throw CitizenSDKError(.invalidState, "prepared wallet is already consumed") }
            let phrase = CitizenSDKRecoveryPhrase(buffer: try core.copyPreparedMnemonic(handle))
            phrases.append(phrase)
            return phrase
        }
    }

    /// 只同步完成接纳；实际提交结果与取消都沿原Operation路由。 / Only the acceptance is completed synchronously; the actual submission result and cancellation are routed along the original Operation.
    public func commit() throws -> CitizenSDKOperation<CitizenWalletProfile> {
        try lock.withLock {
            guard state == .open else { throw CitizenSDKError(.invalidState, "prepared wallet is already consumed") }
            state = .committing
        }
        do {
            let operation = try core.commitPrepared(handle)
            // 一旦受理即消耗独立的 Core 准备句柄，即使随后持久钱包变更报告错误也不例外。
            // Acceptance consumes the independent Core prepared handle even if
            // its later durable wallet mutation reports an error.
            lock.withLock { state = .committed }
            return operation.map { value in
                guard let value else { throw CitizenSDKError(.integrity, "wallet commit returned no profile") }
                return value
            }
        } catch {
            lock.withLock { if state == .committing { state = .open } }
            throw error
        }
    }

    public func release() throws {
        let shouldRelease = try lock.withLock { () -> Bool in
            switch state {
            case .open: state = .releasing; return true
            case .committing, .releasing:
                throw CitizenSDKError(.busy, "prepared wallet cleanup is already running")
            case .committed, .released: return false
            }
        }
        if shouldRelease {
            do {
                try core.releasePrepared(handle)
                lock.withLock { state = .released }
            } catch {
                lock.withLock { state = .open }
                throw error
            }
        }
        let owned = lock.withLock { let owned = phrases; phrases.removeAll(); return owned }
        owned.forEach { $0.release() }
        released?(self)
    }

    deinit { try? release() }
}

private extension NSLock {
    func withLock<T>(_ body: () throws -> T) rethrows -> T {
        lock(); defer { unlock() }
        return try body()
    }
}

// 管理恢复词备份副本和私钥一次性交付的敏感资源。 / Manage the sensitive resources of recovery word backup copy and private key one-time delivery.


/// SDK控制的短时备份副本；不承诺清零宿主自行创建的Data或String副本。 / Short-term backup copies controlled by SDK; do not promise to clear the Data or String copies created by the host itself.
public final class CitizenSDKRecoveryPhrase: @unchecked Sendable, CustomStringConvertible {
    public var description: String { "CitizenSDKRecoveryPhrase(<redacted>)" }
    private let lock = NSLock()
    private let buffer: SensitiveBytes
    private var closed = false
    init(buffer: SensitiveBytes) { self.buffer = buffer }

    public var bytes: Data {
        get throws {
            lock.lock(); defer { lock.unlock() }
            guard !closed else { throw CitizenSDKError(.invalidState, "recovery phrase is released") }
            return buffer.copyData()
        }
    }

    public func release() {
        lock.lock(); defer { lock.unlock() }
        if !closed { closed = true; buffer.clear() }
    }
    deinit { release() }
}

/// 工作线程只在短锁内复制 32 字节；不等待主线程、不反调 Core，也不构造秘密 String。 / The working thread only copies 32 bytes in the short lock; does not wait for the main thread, does not reverse Core, and does not construct secret String.
internal final class PrivateKeyReceiver: @unchecked Sendable {
    private let lock = NSLock()
    private var value = [UInt8](repeating: 0, count: 32)
    private var viewID: UInt64 = 0
    private var hostOperationID: UInt64?
    private var registerAuthentication: ((UInt64) -> Int32)?
    private var closed = false
    private var populated = false
    private var lastCode: Int32?
    private var listener: (@Sendable (Int32) -> Void)?

    func bind(_ id: UInt64) {
        lock.lock(); defer { lock.unlock() }
        precondition(!closed && id != 0 && (viewID == 0 || viewID == id))
        viewID = id
    }

    func listen(_ value: @escaping @Sendable (Int32) -> Void) {
        lock.lock(); listener = value; let code = lastCode; lock.unlock()
        if let code { value(code) }
    }

    func bindAuthenticationRegistry(_ register: @escaping (UInt64) -> Int32) {
        lock.lock(); defer { lock.unlock() }
        registerAuthentication = register
    }

    /// 只登记本查看真实 unwrap 的身份；其它请求或重复关联不能获得焦点豁免。 / Only register this to view the identity of the real unwrap; other requests or duplicate associations cannot be exempted from focus.
    func authorizing(viewID id: UInt64, hostOperationID operationID: UInt64) -> Int32 {
        lock.lock(); defer { lock.unlock() }
        guard !closed else { return CitizenSDKErrorCode.cancelled.rawValue }
        guard id != 0, id == viewID, operationID != 0, hostOperationID == nil else {
            return CitizenSDKErrorCode.integrity.rawValue
        }
        guard let registerAuthentication else { return CitizenSDKErrorCode.integrity.rawValue }
        let code = registerAuthentication(operationID)
        guard code == 0 else { return code }
        hostOperationID = operationID
        return 0
    }

    var authenticationID: UInt64? {
        lock.lock(); defer { lock.unlock() }
        return hostOperationID
    }

    func receive(viewID id: UInt64, bytes: citizensdk_bytes_view_t) -> Int32 {
        guard bytes.len == 32, let source = bytes.data else { return CitizenSDKErrorCode.integrity.rawValue }
        lock.lock()
        guard !closed, !populated, id != 0, viewID == id else {
            lock.unlock()
            return CitizenSDKErrorCode.cancelled.rawValue
        }
        for index in 0..<32 { value[index] = source[index] }
        populated = true
        lock.unlock()
        return 0
    }

    func settled(viewID id: UInt64, code: Int32) {
        lock.lock()
        guard !closed, id != 0, viewID == 0 || viewID == id else { lock.unlock(); return }
        // 早到通知先绑定同一编号；后续不能把它交给另一资源。 / If the notice arrives early, bind the same number first; it cannot be handed over to another resource in the future.
        if viewID == 0 { viewID = id }
        lastCode = code
        let callback = listener
        lock.unlock()
        callback?(code)
    }

    func copyBytes() throws -> Data {
        lock.lock(); defer { lock.unlock() }
        guard !closed, populated else { throw CitizenSDKError(.invalidState, "private key resource is closed") }
        return Data(value)
    }

    func clear() {
        lock.lock(); defer { lock.unlock() }
        closed = true; populated = false
        for index in value.indices { value[index] = 0 }
    }

    var isClearedForTesting: Bool {
        lock.lock(); defer { lock.unlock() }
        return closed && value.allSatisfy { $0 == 0 }
    }

    deinit { clear() }
}

/// 无窗口私钥资源。阶段通知不结束请求；close必须等待实际认证及Core回调排空。 / Windowless private-key resource. Phase notifications do not finish the request; close must await actual authentication and Core callback draining.
@MainActor
public final class CitizenSDKPrivateKey {
    private static let foregroundLog = Logger(subsystem: "org.citizen.sdk", category: "private-key-view")
    private let owner: Core
    private let receiver = PrivateKeyReceiver()
    private let secretID: UInt64
    private let core: CitizenSDKOperation<Void>
    private let ready = CitizenSDKOperation<Void>(cancel: { false })
    private let revealed = CitizenSDKOperation<Void>(cancel: { false })
    private var stage = 0
    private var ending = false
    private var completed = false
    private var security: ScreenSecurity?
    private var authenticationInactive = false
    private var foregroundWait: Task<Void, Never>?
    private let ended: @Sendable (CitizenSDKPrivateKey) -> Void

    internal init(owner: Core, accountID: Data,
                  ended: @escaping @Sendable (CitizenSDKPrivateKey) -> Void) throws {
        self.owner = owner
        self.ended = ended
        (secretID, core) = try owner.openPrivateKeyView(accountID: accountID, buffer: receiver)
        receiver.bind(secretID)
        receiver.listen { [weak self] code in
            // Core借用回调不执行用户续体或反调Core。 / Core borrows callbacks that do not perform user continuation or reverse Core.
            Task { @MainActor [weak self] in self?.settled(code) }
        }
        core.observe { [self] result in
            // 结果观察者跨执行器后仍明确保有同一资源，终态只在MainActor收口。 / As a result, the observer clearly retains the same resource after crossing the actuator, and the final state is only closed in MainActor.
            Task { @MainActor [self] in self.finalize(result) }
        }
        security = ScreenSecurity { [weak self] change in
            self?.screenChanged(change)
        }
    }

    internal func waitUntilReady() async throws { try await ready.value() }

    public func reveal() async throws -> Data {
        guard !ending, stage == 1 else { throw CitizenSDKError(.invalidState, "private key is not ready or already revealed") }
        stage = 2
        do {
            try owner.revealPrivateKeyView(secretID)
            try await revealed.value()
            guard !ending, security?.allowsDelivery == true else {
                throw CitizenSDKError(.cancelled, "private key delivery was revoked")
            }
            return try receiver.copyBytes()
        } catch {
            revokeDelivery()
            throw error
        }
    }

    public var closed: Void {
        get async throws {
            do { try await core.value(); finalize(.success(())) }
            catch {
                finalize(.failure(error))
                // 打开/查看阶段交付业务错误；此请求已经真实结束，关闭不能重复抛认证错误。 / Open/view stage delivery business error; this request has really ended, and the authentication error cannot be repeated when closed.
            }
        }
    }

    public func close() async throws {
        stopDelivery()
        if let operationID = receiver.authenticationID { owner.cancelPrivateKeyAuthentication(operationID) }
        while !completed {
            do {
                try owner.cancelPrivateKeyView(secretID)
                try owner.finishPrivateKeyView(secretID)
                break
            } catch {
                // 控制失败不伪造终态，保留所有权直到真实请求结束；不丢弃授权Future。 / Control failure does not forge the end state, retains ownership until the end of the real request; does not discard the authorization Future.
                if completed { break }
                try await Task.sleep(nanoseconds: 100_000_000)
            }
        }
        try await closed
    }

    internal nonisolated func requestClose() {
        Task { @MainActor [self] in try? await self.close() }
    }

    private func stopDelivery() {
        ending = true
        foregroundWait?.cancel()
        foregroundWait = nil
        receiver.clear()
    }

    private func revokeDelivery() {
        guard !ending else { return }
        // 先同步撤销交付，随后等待实际授权和 Core 回调排空。
        stopDelivery()
        requestClose()
    }

    private func screenChanged(_ change: ScreenSecurity.Change) {
        guard !ending else { return }
        switch change {
        case .inactive:
            if stage == 2, let id = receiver.authenticationID,
               owner.isPrivateKeyAuthenticationActive(id) {
                authenticationInactive = true
            } else {
                revokeDelivery()
            }
        case .active:
            if security?.allowsDelivery == true {
                authenticationInactive = false
                if foregroundWait != nil { deliver() }
            } else if foregroundWait != nil, security?.canWaitForDelivery != true {
                revokeDelivery()
            }
        case .background, .capture:
            revokeDelivery()
        }
    }

    private func deliver() {
        if foregroundWait != nil { Self.foregroundLog.notice("private_key_foreground_ready") }
        foregroundWait?.cancel()
        foregroundWait = nil
        stage = 3
        revealed.complete(.success(()))
    }

    private func settled(_ code: Int32) {
        guard !ending else { return }
        guard code == 0 else {
            let error = CitizenSDKError(.checked(code), "private key authorization failed")
            ready.complete(.failure(error)); revealed.complete(.failure(error))
            revokeDelivery()
            return
        }
        if stage == 0 { stage = 1; ready.complete(.success(())) }
        else if stage == 2 {
            if security?.allowsDelivery == true {
                deliver()
            } else if authenticationInactive, security?.canWaitForDelivery == true {
                // 同一次 Face ID 已成功。iOS 恢复前台前，秘密仍由 SDK 持有。
                guard foregroundWait == nil else { return }
                Self.foregroundLog.notice("private_key_foreground_wait")
                foregroundWait = Task { @MainActor [weak self] in
                    do { try await Task.sleep(nanoseconds: 5_000_000_000) }
                    catch { return }
                    guard let self, !self.ending, self.foregroundWait != nil else { return }
                    Self.foregroundLog.notice("private_key_foreground_timeout")
                    self.revealed.complete(.failure(CitizenSDKError(
                        .timeout, "Private key view timed out waiting for the app to become active",
                        stage: .authentication
                    )))
                    self.revokeDelivery()
                }
            } else {
                revokeDelivery()
            }
        }
    }

    private func finalize(_ result: Result<Void, Error>) {
        guard !completed else { return }
        completed = true; stopDelivery()
        security?.finish(); security = nil
        let error: Error
        switch result {
        case .success: error = CitizenSDKError(.cancelled, "private key resource is closed")
        case let .failure(value): error = value
        }
        ready.complete(.failure(error)); revealed.complete(.failure(error))
        ended(self)
    }

}

// 分配并管理可清零的Apple敏感字节缓冲区。 / Allocate and manage zeroable Apple sensitive byte buffers.


/// 在解分配前归零的固定终身可变字节。 / Fixed-lifetime mutable bytes that are zeroed before deallocation.
internal final class SensitiveBytes {
    private let pointer: UnsafeMutableRawPointer
    let count: Int
    private var cleared = false

    init(bytes: UnsafeRawBufferPointer) {
        count = bytes.count
        pointer = .allocate(byteCount: max(1, count), alignment: 16)
        if count > 0, let base = bytes.baseAddress { pointer.copyMemory(from: base, byteCount: count) }
    }

    init(data: Data) {
        // 数据支持的指针仅在withUnsafeBytes内有效。 返回 关闭的指针和之后的委托创建了一个 悬空的源窗口，因此在数据仍然拥有它时进行分配和复制。
        // A Data-backed pointer is valid only inside withUnsafeBytes. Returning
        // that pointer from the closure and delegating afterwards creates a
        // dangling source window, so allocate and copy while Data still owns it.
        let byteCount = data.count
        let storage = UnsafeMutableRawPointer.allocate(
            byteCount: max(1, byteCount),
            alignment: 16
        )
        data.withUnsafeBytes { source in
            if byteCount > 0, let base = source.baseAddress {
                storage.copyMemory(from: base, byteCount: byteCount)
            }
        }
        count = byteCount
        pointer = storage
    }

    init(count: Int) {
        self.count = count
        pointer = .allocate(byteCount: max(1, count), alignment: 16)
        pointer.initializeMemory(as: UInt8.self, repeating: 0, count: count)
    }

    func withUnsafeBytes<T>(_ body: (UnsafeRawBufferPointer) throws -> T) rethrows -> T {
        precondition(!cleared)
        return try body(UnsafeRawBufferPointer(start: pointer, count: count))
    }

    func withUnsafeMutableBytes<T>(_ body: (UnsafeMutableRawBufferPointer) throws -> T) rethrows -> T {
        precondition(!cleared)
        return try body(UnsafeMutableRawBufferPointer(start: pointer, count: count))
    }

    func copyData() -> Data { withUnsafeBytes { Data($0) } }

    /// 源内部测试仅使用此来证明终端回调的发生 在被控制的缓冲区被清除后。
    /// Source-internal tests use this only to prove terminal callbacks occur
    /// after controlled buffers have been cleared.
    internal var isClearedForTesting: Bool { cleared }

    func clear() {
        guard !cleared else { return }
        pointer.initializeMemory(as: UInt8.self, repeating: 0, count: count)
        cleared = true
    }

    deinit {
        clear()
        pointer.deallocate()
    }
}
// 归并同功能Apple SDK声明与实现，保持原接口、访问边界和资源生命周期。 / The declaration and implementation of Apple SDK with the same function, maintaining the original interface, access boundary and resource lifecycle.

// 提供Apple公开SDK接口，协调Core实例、请求、回调和销毁排空。 / Provide public Apple SDK interfaces, coordinating Core instances, requests, callbacks, destruction, and draining.


/// 与 `citizensdk.h` 完全一致的单向拆卸合同。回调清除成功后，实例在第一次销毁调用前即进入 `destroyOnly`；此后每次重试只能调用 destroy，不得调用其他控制 API。
/// Monotonic teardown contract matching `citizensdk.h` exactly. Once callback
/// clear succeeds the instance enters `destroyOnly` before its first destroy
/// call; every later retry therefore calls destroy and no other control API.
internal final class Teardown {
    enum Phase: Equatable, Sendable {
        case live
        case monitorStopped
        case destroyOnly
        case closed
    }

    private let lock = NSLock()
    private var phase: Phase = .live
    private var teardownStarted = false

    var snapshot: (phase: Phase, teardownStarted: Bool) {
        lock.lock(); defer { lock.unlock() }
        return (phase, teardownStarted)
    }

    func requireOperational() throws {
        let state = snapshot
        guard state.phase == .live, !state.teardownStarted else {
            throw CitizenSDKError(.invalidState, "CitizenSDK is closing and accepts only teardown retry")
        }
    }

    func perform(
        unsubscribe: () throws -> Void,
        clearCallback: () throws -> Void,
        destroy: () throws -> Void,
        didDestroy: () -> Void
    ) throws {
        lock.lock(); teardownStarted = true; lock.unlock()
        while true {
            switch snapshot.phase {
            case .live:
                // 错误不是没有副作用的。 阶段 只有在后来的等效成功证实了 监视器不在。
                // An error is not guessed to be side-effect-free. The phase
                // advances only after a later idempotent success confirms the
                // monitor is absent.
                try unsubscribe()
                advance(from: .live, to: .monitorStopped)
            case .monitorStopped:
                try clearCallback()
                // 第一次 destroy 调用前持久记录该状态；BUSY 与其他所有销毁失败此时共用同一个直接重试边界。
                // Persist before the first destroy call. BUSY and every other
                // destroy failure now have the same direct-retry boundary.
                advance(from: .monitorStopped, to: .destroyOnly)
            case .destroyOnly:
                try destroy()
                advance(from: .destroyOnly, to: .closed)
                didDestroy()
                return
            case .closed:
                return
            }
        }
    }

    private func advance(from expected: Phase, to next: Phase) {
        lock.lock(); defer { lock.unlock() }
        precondition(phase == expected, "CitizenSDK ABI teardown phase drifted")
        phase = next
    }
}

/// 向 C ABI 显式交付 +1 所有权。此处刻意使用 `Unmanaged`：Core 对回调和宿主 vtable context 的借用超出普通 Swift 对象图，因此 ARC 所有权只在成功销毁后结束。
/// Explicit +1 ownership handed to the C ABI. `Unmanaged` is intentional here:
/// callback and host vtable contexts are borrowed by Core beyond Swift's normal
/// object graph, so ARC ownership ends only after successful destroy.
internal final class RetainLease<Owner: AnyObject> {
    private let lock = NSLock()
    private var retained: Unmanaged<Owner>?

    init(_ owner: Owner) { retained = Unmanaged.passRetained(owner) }

    var isArmed: Bool {
        lock.lock(); defer { lock.unlock() }
        return retained != nil
    }

    func releaseAfterSuccessfulDestroy() {
        lock.lock()
        let owner = retained
        retained = nil
        lock.unlock()
        owner?.release()
    }
}

/// 绑定 Core 借用的两个 Swift 生命周期：Host 与 Core ABI 的 +1 引用。销毁成功先清除 Host 并关闭其 SQLite 存储，再释放自持有引用；因此即使关闭后的外观对象仍存活，也不能在 Core 生命周期结束后继续持有宿主资源。
/// Couples Core's two borrowed Swift lifetimes: Host and Core's ABI
/// +1. Successful destroy clears Host first (closing its SQLite stores),
/// then releases the self-retain. A still-live closed facade therefore cannot
/// extend host resource ownership beyond Core.
internal final class BorrowedResources<Host: AnyObject, Owner: AnyObject> {
    private let lock = NSLock()
    private var host: Host?
    private var ownerLease: RetainLease<Owner>?

    init(host: Host, owner: Owner) {
        self.host = host
        ownerLease = RetainLease(owner)
    }

    var hasHost: Bool {
        lock.lock(); defer { lock.unlock() }
        return host != nil
    }

    var hostSnapshot: Host? {
        lock.lock(); defer { lock.unlock() }
        return host
    }

    var isOwnerLeaseArmed: Bool {
        lock.lock(); defer { lock.unlock() }
        return ownerLease?.isArmed == true
    }

    func releaseAfterSuccessfulDestroy() {
        lock.lock()
        // Core 已保证不再有后续回调或宿主操作。先释放 Host 再释放所有者 +1 引用，使关闭后的外观对象仍存活时，存储也会关闭。
        // Core has promised no later callback/host operation. Drop the host
        // before the owner +1 so stores close even if a closed facade remains.
        host = nil
        let lease = ownerLease
        ownerLease = nil
        lock.unlock()
        lease?.releaseAfterSuccessfulDestroy()
    }
}

/// 生产收割机和确定性XCTest使用的共享重试循环 固定装置。 生产没有尝试限制；回退上限为五秒。
/// Shared retry loop used by the production reaper and deterministic XCTest
/// fixtures. Production has no attempt limit; backoff is capped at five seconds.
internal enum SupervisedRetry {
    static func run(
        maximumAttempts: Int? = nil,
        initialDelayNanoseconds: UInt64 = 250_000_000,
        attempt: @escaping @Sendable () async -> Bool
    ) async -> Bool {
        var attempts = 0
        var delay = initialDelayNanoseconds
        while maximumAttempts == nil || attempts < maximumAttempts! {
            attempts += 1
            if await attempt() { return true }
            if delay != 0 { try? await Task.sleep(nanoseconds: delay) }
            let doubled = delay.multipliedReportingOverflow(by: 2)
            delay = doubled.overflow ? 5_000_000_000 : min(doubled.partialValue, 5_000_000_000)
        }
        return false
    }
}

internal enum SupervisedCloseAction: Equatable, Sendable {
    case stopThenClose
    case close
}

/// 为需要同步查询 Core 的状态通知提供串行交付门。C 回调仅入队并返回；没有活动交付时，close 原子停止受理，已入队工作随后跳过且不再调用 C。存在活动交付则让 close 以 BUSY 重试。
/// Serial delivery gate for state notifications that need a synchronous Core
/// query. C callbacks only enqueue and return. Close atomically stops admission
/// when no delivery is active; already-queued work is then skipped without a C
/// call, while an active delivery makes close retry with BUSY.
internal final class DeferredEventGate: @unchecked Sendable {
    struct Snapshot: Equatable, Sendable {
        let accepting: Bool
        let pending: Int
        let active: Int
    }

    private let lock = NSLock()
    private let queue: DispatchQueue
    private var accepting = true
    /// 计划工作，包括当前活跃的项目。 / Scheduled work, including the currently active item.
    private var pending = 0
    private var active = 0

    init(label: String) { queue = DispatchQueue(label: label) }
    internal init(queue: DispatchQueue) { self.queue = queue }

    var snapshot: Snapshot {
        lock.lock(); defer { lock.unlock() }
        return Snapshot(accepting: accepting, pending: pending, active: active)
    }

    @discardableResult
    func enqueue(_ work: @escaping @Sendable () -> Void) -> Bool {
        lock.lock()
        guard accepting, pending < Int.max else { lock.unlock(); return false }
        pending += 1
        lock.unlock()
        queue.async { [self] in
            guard claim() else { return }
            defer { finishActive() }
            work()
        }
        return true
    }

    /// 用`enqueue`线性化。 返回真实保证没有工作在活动， 以后的工作不能被允许，所有之前排队的工作都将跳过。
    /// Linearizes with `enqueue`. Returning true guarantees no work is active,
    /// no later work can be admitted, and all previously queued work will skip.
    func beginTeardownIfNoActiveDelivery() -> Bool {
        lock.lock(); defer { lock.unlock() }
        if !accepting { return active == 0 }
        guard active == 0 else { return false }
        accepting = false
        return true
    }

    private func claim() -> Bool {
        lock.lock(); defer { lock.unlock() }
        precondition(pending > 0, "CitizenSDK deferred event count underflowed")
        guard accepting else {
            pending -= 1
            return false
        }
        active += 1
        return true
    }

    private func finishActive() {
        lock.lock(); defer { lock.unlock() }
        precondition(active > 0 && pending > 0, "CitizenSDK deferred event count underflowed")
        active -= 1
        pending -= 1
    }
}

/// 持有被遗弃的外观对象或 Core 实例，直到其 Core 句柄成功销毁。Actor 字典是可见的恢复所有者；Core ABI 租约填补 actor 接管前的短暂交接窗口。
/// Owns abandoned facades or core instances until their Core handle reaches
/// successful destruction. Actor dictionaries are the visible recovery owner;
/// Core's ABI lease closes the short handoff interval before actor adoption.
internal actor Supervisor {
    static let shared = Supervisor()
    private var nativeEntries: [ObjectIdentifier: Core] = [:]
    private var facadeEntries: [ObjectIdentifier: CitizenSdk] = [:]

    func adopt(_ core: Core) {
        let identity = ObjectIdentifier(core)
        guard nativeEntries[identity] == nil else { return }
        nativeEntries[identity] = core
        Task { await recoverNative(identity) }
    }

    func adopt(_ facade: CitizenSdk) {
        let identity = ObjectIdentifier(facade)
        guard facadeEntries[identity] == nil else { return }
        facadeEntries[identity] = facade
        Task { await recoverFacade(identity) }
    }

    private func recoverNative(_ identity: ObjectIdentifier) async {
        guard let core = nativeEntries[identity] else { return }
        _ = await SupervisedRetry.run {
            do { try await core.supervisedClose(); return true }
            catch { return false }
        }
        nativeEntries.removeValue(forKey: identity)
    }

    private func recoverFacade(_ identity: ObjectIdentifier) async {
        guard let facade = facadeEntries[identity] else { return }
        _ = await SupervisedRetry.run {
            do { try await facade.supervisedClose(); return true }
            catch { return false }
        }
        facadeEntries.removeValue(forKey: identity)
    }
}

/// 一个 Core 句柄、回调、结果所有权及宿主 context 的唯一所有者。 / Sole owner of one Core handle, callback, result ownership and host context.
internal final class Core: @unchecked Sendable {
    private(set) var network:CitizenNetwork?
    private(set) var storageScope:String=""
    fileprivate enum DeferredStateEvent: Sendable {
        case history(sequence: UInt64)
        case wallet(sequence: UInt64)
        case finalized(sequence: UInt64, block: CitizenBlockRef)
        case capabilities(sequence: UInt64)
        case lifecycle(sequence: UInt64)
    }

    fileprivate final class Pending {
        let decode: (UInt64) throws -> Any
        let complete: (Result<Any, Error>) -> Void
        let retainsResult: Bool

        init(decode: @escaping (UInt64) throws -> Any,
             complete: @escaping (Result<Any, Error>) -> Void,
             retainsResult: Bool) {
            self.decode = decode
            self.complete = complete
            self.retainsResult = retainsResult
        }
    }

    fileprivate final class Cancellation {
        fileprivate let lock = NSLock()
        fileprivate var requestID: UInt64?
        func bind(_ value: UInt64) { lock.lock(); requestID = value; lock.unlock() }
        func value() -> UInt64? { lock.lock(); defer { lock.unlock() }; return requestID }
    }

    fileprivate let callLock = NSRecursiveLock()
    fileprivate let routerLock = NSLock()
    fileprivate let deferredStateEvents = DeferredEventGate(
        label: "org.citizen.sdk.apple.state-events"
    )
    fileprivate let teardown = Teardown()
    fileprivate var handle: UInt64
    fileprivate let selectedModules: CitizenSDKModules
    fileprivate var closed = false
    /// 在绑定回调之前安装，仅在成功销毁时持有 `callLock` 才清除；它拥有 Host 和 Core 的显式 ABI +1 引用。
    /// Installed before callback binding and cleared only under `callLock` at
    /// successful destroy. It owns Host plus Core's explicit ABI +1.
    fileprivate var abiResources: BorrowedResources<Host, Core>?
    fileprivate var pending: [UInt64: Pending] = [:]
    /// 仅在一个串行 C 受理调用尚可能合法地先回调、后让 Swift 观察到 out_request_id 的期间为 true。
    /// True only while one serialized C admission call may legally callback
    /// before its out_request_id has been observed by Swift.
    fileprivate var admissionInProgress = false
    fileprivate var earlyCompletions: [UInt64: UInt64] = [:]
    /// 包括已从映射移除、但尚未完成解码、释放及向外观观察者交付的完成批次。
    /// Includes completion batches removed from maps but not yet fully
    /// decoded, released and delivered to facade observers.
    fileprivate var queuedDeliveries = 0
    fileprivate var preparedHandles: Set<UInt64> = []
    fileprivate var preparedTransactionHandles: [String: UInt64] = [:]
    fileprivate var eventListener: ((CitizenSDKEvent) -> Void)?

    fileprivate init(handle: UInt64, modules: CitizenSDKModules) {
        self.handle = handle
        selectedModules = modules
    }

    static func open(network: CitizenNetwork?, storageRoot: URL? = nil,
                     applicationID: String? = Bundle.main.bundleIdentifier,
                     modules: CitizenSDKModules = .full) throws -> Core {
        try validateModules(modules)
        // QR不依赖存储或金库；统一资源组允许该选择使用空资源，仍由Rust校验模块。 / QR does not depend on storage or vault; the unified resource group allows the selection to use empty resources, and the module is still verified by Rust.
        let requiresNetwork=modules.contains(.chain) || modules.usesSecrets
        guard requiresNetwork == (network != nil) else {throw CitizenSDKError(.invalidArgument,"模块与国家快照不一致")}
        if let network {_ = try CitizenNetwork(countryCode:network.countryCode,data:network.data,modules:modules)}
        let needsHost = modules.contains(.chain) || modules.contains(.history) || modules.usesSecrets
        let host = needsHost
            ? try Host(root: storageRoot, applicationID: applicationID, modules: modules,network:network!)
            : nil
        var handle: UInt64 = 0
        let name = Data("CitizenSDK".utf8)
        let version = Data("1.0.0".utf8)
        let create: (UnsafePointer<citizensdk_stores_v1_t>?) -> Int32 = { stores in
            withViews([Data((network?.countryCode ?? "").utf8), network?.data ?? Data(), name, version]) { views in
                var options = citizensdk_create_options_t()
                options.struct_size = UInt32(MemoryLayout<citizensdk_create_options_t>.size)
                options.abi_version = CITIZENSDK_ABI_VERSION
                options.country_code = views[0]
                options.network_config = views[1]
                options.system_name = views[2]
                options.system_version = views[3]
                return citizensdk_create(&options,modules.rawValue,stores,&handle)
            }
        }
        let code: Int32
        if let host {
            code = host.withStores { create($0) }
        } else {
            var stores=citizensdk_stores_v1_t();stores.struct_size=UInt32(MemoryLayout<citizensdk_stores_v1_t>.size);stores.abi_version = CITIZENSDK_ABI_VERSION
            code = create(&stores)
        }
        try Checks.requireOK(code, "CitizenSDK Core creation failed")
        guard handle != 0 else { throw CitizenSDKError(.integrity, "Core returned an empty instance handle") }
        let core = Core(handle: handle, modules: modules)
        core.network=network;core.storageScope=host?.scope ?? ""
        // 暴露此对象或登记 passUnretained 回调 context 前先激活保活机制；该租约也会保活全部 Host context。
        // Arm before exposing this object or installing a passUnretained
        // callback context. The lease also keeps every Host context live.
        if let host {
            core.abiResources = BorrowedResources(host: host, owner: core)
        }
        try bindOrRecover(
            bind: {

                try core.bindCallback()
            },
            close: core.close,
            supervise: core.enqueueForSupervisedClose
        )
        return core
    }

    /// 回调安装与能力订阅共用一条初始化失败收尾路径。保留原始初始化错误；关闭失败则将仍被保活的 ABI 所有者转交监督恢复。
    /// One setup-failure convergence path for callback installation and
    /// capability subscription. The original setup error is preserved; close
    /// failure transfers the still-retained ABI owner to supervised recovery.
    internal static func bindOrRecover(
        bind: () throws -> Void,
        close: () throws -> Void,
        supervise: () -> Void
    ) throws {
        do { try bind() }
        catch {
            let original = error
            do { try close() }
            catch { supervise() }
            throw original
        }
    }

    func setEventListener(_ listener: ((CitizenSDKEvent) -> Void)?) {
        routerLock.lock(); eventListener = listener; routerLock.unlock()
    }


    func lifecycle() throws -> CitizenSDKLifecycle {
        try callLock.withLock {
            try requireOpen()
            return try readLifecycle()
        }
    }

    func capabilities() throws -> CitizenSDKCapabilities {
        try callLock.withLock {
            try requireOpen()
            var value = citizensdk_capability_snapshot_t()
            value.struct_size = UInt32(MemoryLayout<citizensdk_capability_snapshot_t>.size)
            value.abi_version = CITIZENSDK_ABI_VERSION
            try Checks.requireOK(citizensdk_get_capabilities(handle, &value), "Core capability query failed")
            return try Read.capabilities(value)
        }
    }


    func stop() throws -> CitizenSDKOperation<Void> {
        try begin(accept: { citizensdk_stop(handle, $0) }, decode: Read.empty)
    }









    func storage(_ block: CitizenBlockRef, key: Data) throws -> CitizenSDKOperation<Data?> {
        var value = cBlock(block)
        return try withUnsafePointer(to: &value) { pointer in
            try withView(key) { view in
                try begin(accept: { citizensdk_get_storage_at(handle, pointer, view, $0) },
                          decode: Read.storage)
            }
        }
    }
    func storageBatch(_ block: CitizenBlockRef, keys: [Data]) throws -> CitizenSDKOperation<[Data?]> {
        var value = cBlock(block)
        return try withUnsafePointer(to: &value) { pointer in
            try Core.withViews(keys) { views in
                try views.withUnsafeBufferPointer { buffer in
                    try begin(accept: {
                        citizensdk_get_storage_batch_at(
                            handle, pointer, buffer.baseAddress, UInt32(buffer.count), $0)
                    }, decode: Read.storageBatch)
                }
            }
        }
    }







    func walletProfile() throws -> CitizenSDKOperation<CitizenWalletProfile?> {
        try begin(accept: { citizensdk_get_wallet_profile(handle, $0) }, decode: Read.profile)
    }
    func walletState() throws -> CitizenSDKOperation<CitizenWalletState> {
        try begin(accept: { citizensdk_get_wallet_state(handle, $0) }, decode: Read.walletState)
    }

    func inspectWallets() throws -> CitizenSDKOperation<CitizenWalletInspection> {
        // 使用同一真实结果及原完成所有权转交，不建立第二目录或额外查库。 / Use the same real result and the original transfer of ownership, and do not establish a second directory or check the library.
        try begin(accept: { citizensdk_get_wallet_state(handle, $0) }, decode: {
            CitizenWalletInspection(owner: self, result: $0, state: try Read.walletState($0))
        }, retainsResult: true)
    }

    func releaseWalletInspection(_ result: UInt64) throws {
        try Checks.requireOK(citizensdk_result_release(result), "钱包检查资源释放失败")
    }

    func repairHotWallet(_ inspection: CitizenWalletInspection, walletIndex: UInt32) throws -> CitizenSDKOperation<CitizenWalletState> {
        try inspection.withResult(owner: self) { result in
            try begin(accept: { citizensdk_repair_hot_wallet(handle, result, walletIndex, $0) }, decode: Read.walletState)
        }
    }

    func renameDiagnosticWallet(_ inspection: CitizenWalletInspection, walletIndex: UInt32, name: String) throws -> CitizenSDKOperation<CitizenWalletState> {
        try inspection.withResult(owner: self) { result in
            try withView(Data(name.utf8)) { name in
                try begin(accept: { citizensdk_rename_diagnostic_wallet(handle, result, walletIndex, name, $0) }, decode: Read.walletState)
            }
        }
    }

    func deleteDiagnosticWallet(_ inspection: CitizenWalletInspection, walletIndex: UInt32) throws -> CitizenSDKOperation<CitizenWalletState> {
        try inspection.withResult(owner: self) { result in
            try begin(accept: { citizensdk_delete_diagnostic_wallet(handle, result, walletIndex, $0) }, decode: Read.walletState)
        }
    }

    func importColdAccountID(_ accountID: Data, name: String) throws -> CitizenSDKOperation<CitizenWalletState> {
        var account = try cAccount(accountID)
        let bytes = Data(name.utf8)
        return try withUnsafePointer(to: &account) { pointer in
            try withView(bytes) { view in
                try begin(accept: { citizensdk_import_cold_account_id(handle, pointer, view, $0) },
                          decode: Read.walletState)
            }
        }
    }













    /// 私有回调只借用受控显示缓冲；普通请求只解码 Empty，并持有 context 到真实终态。 / Private callbacks only borrow controlled display buffers; ordinary requests only decode Empty and hold context to the real end state.
    func openPrivateKeyView(accountID: Data, buffer: PrivateKeyReceiver)
        throws -> (UInt64, CitizenSDKOperation<Void>) {
        var account = try cAccount(accountID)
        guard let host = callLock.withLock({ abiResources?.hostSnapshot }) else {
            throw CitizenSDKError(.invalidState, "fileprivate key view host is closed")
        }
        buffer.bindAuthenticationRegistry(host.registerPrivateKeyAuthentication)
        let context = Unmanaged.passRetained(buffer)
        var view = citizensdk_private_key_receiver_v1_t()
        view.struct_size = UInt32(MemoryLayout<citizensdk_private_key_receiver_v1_t>.size)
        view.abi_version = CITIZENSDK_ABI_VERSION
        view.context = context.toOpaque()
        view.receive = { context, viewID, bytes in
            guard let context else { return CitizenSDKErrorCode.invalidArgument.rawValue }
            return Unmanaged<PrivateKeyReceiver>.fromOpaque(context)
                .takeUnretainedValue().receive(viewID: viewID, bytes: bytes)
        }
        view.settled = { context, viewID, code in
            guard let context else { return }
            Unmanaged<PrivateKeyReceiver>.fromOpaque(context)
                .takeUnretainedValue().settled(viewID: viewID, code: code)
        }
        view.authorizing = { context, viewID, operationID in
            guard let context else { return CitizenSDKErrorCode.invalidArgument.rawValue }
            return Unmanaged<PrivateKeyReceiver>.fromOpaque(context)
                .takeUnretainedValue().authorizing(viewID: viewID, hostOperationID: operationID)
        }
        do {
            var viewID: UInt64 = 0
            let operation = try withUnsafePointer(to: &account) { account in
                try begin(accept: {
                    citizensdk_private_key_open(handle, account, &view, &viewID, $0)
                }, decode: Read.empty)
            }
            operation.observe { _ in
                if let id = buffer.authenticationID { host.releasePrivateKeyAuthentication(id) }
                context.release()
            }
            return (viewID, operation)
        } catch {
            context.release()
            throw error
        }
    }

    func revealPrivateKeyView(_ viewID: UInt64) throws {
        try callLock.withLock {
            try requireOpen()
            try Checks.requireOK(citizensdk_private_key_reveal(handle, viewID), "fileprivate key view reveal failed")
        }
    }

    func cancelPrivateKeyView(_ viewID: UInt64) throws {
        try callLock.withLock {
            try requireOpen()
            try Checks.requireOK(citizensdk_private_key_cancel(handle, viewID), "fileprivate key view cancellation failed")
        }
    }

    func finishPrivateKeyView(_ viewID: UInt64) throws {
        try callLock.withLock {
            try requireOpen()
            try Checks.requireOK(citizensdk_private_key_finish(handle, viewID), "fileprivate key view finish failed")
        }
    }

    func isPrivateKeyAuthenticationActive(_ operationID: UInt64) -> Bool {
        callLock.withLock { abiResources?.hostSnapshot?.isAuthenticationActive(operationID) ?? false }
    }
    func setWalletPrompt(_ prompt: Vault.Prompt) throws {
        try callLock.withLock {
            try requireOpen()
            abiResources?.hostSnapshot?.setWalletPrompt(prompt)
        }
    }
    func cancelPrivateKeyAuthentication(_ operationID: UInt64) {
        let host = callLock.withLock { abiResources?.hostSnapshot }
        host?.cancelAuthentication(operationID)
    }









    func renameAccount(_ accountID: Data, name: String) throws -> CitizenSDKOperation<CitizenWalletProfile?> {
        var account = try cAccount(accountID)
        let bytes = Data(name.utf8)
        return try withUnsafePointer(to: &account) { pointer in
            try withView(bytes) { view in
                try begin(accept: { citizensdk_rename_wallet_account(handle, pointer, view, $0) }, decode: Read.profile)
            }
        }
    }

    func deleteAccount(_ accountID: Data) throws -> CitizenSDKOperation<Void> {
        var account = try cAccount(accountID)
        return try withUnsafePointer(to: &account) { pointer in
            try begin(accept: { citizensdk_delete_wallet_account(handle, pointer, $0) }, decode: Read.empty)
        }
    }





    /// 同步借用受控输入，只返回Core校验事实，不带UI文案或规范化后的秘密。 / Synchronously borrow controlled input, only return Core verification facts, without UI copywriting or standardized secrets.
    static func validateWalletInput(_ value: String, kind: UInt32, wordCount: UInt32) throws -> CitizenWalletInputValidation {
        guard (kind == 1 && wordCount == 0) || (kind == 2 && [12, 18, 24].contains(wordCount)) else {
            throw CitizenSDKError(.invalidArgument, "wallet input kind or word count is invalid")
        }
        guard value.utf8.count <= 1_024 else { return CitizenWalletInputValidation(reason: .inputTooLong, position: nil) }
        return try withWalletInput(value) { view in
            var result = citizensdk_wallet_input_validation_v1_t()
            result.struct_size = UInt32(MemoryLayout.size(ofValue: result))
            result.abi_version = CITIZENSDK_ABI_VERSION
            try Checks.requireOK(citizensdk_validate_wallet_input(kind, view, wordCount, &result), "wallet validation failed")
            guard let reason = CitizenWalletInputReason(rawValue: result.reason),
                  (reason == .unknownWord ? result.position < 24 : result.position == UInt32.max) else {
                throw CitizenSDKError(.integrity, "wallet validation result is invalid")
            }
            return CitizenWalletInputValidation(reason: reason, position: result.position == UInt32.max ? nil : result.position)
        }
    }

    static func walletWordSuggestions(_ prefix: String) throws -> [String] {
        try withWalletInput(prefix) { input in
            var required: UInt64 = 0
            try Checks.requireOK(citizensdk_wallet_word_suggestions(input, nil, 0, &required), "word suggestions failed")
            guard required <= 128 else { throw CitizenSDKError(.integrity, "word suggestions exceed limit") }
            var output = Data(count: Int(required))
            defer { output.resetBytes(in: 0..<output.count) }
            let code = output.withUnsafeMutableBytes {
                citizensdk_wallet_word_suggestions(input, $0.bindMemory(to: UInt8.self).baseAddress, UInt64($0.count), &required)
            }
            try Checks.requireOK(code, "word suggestions failed")
            guard let words = String(data: output, encoding: .utf8) else { throw CitizenSDKError(.integrity, "word suggestions are not UTF-8") }
            return words.split(separator: "\n").map(String.init)
        }
    }

    fileprivate static func withWalletInput<T>(_ value: String, _ body: (citizensdk_bytes_view_t) throws -> T) throws -> T {
        guard value.utf8.count <= 1_024 else { throw CitizenSDKError(.invalidArgument, "wallet input exceeds 1024 bytes") }
        var input = Data(value.utf8)
        defer { input.resetBytes(in: 0..<input.count) }
        return try input.withUnsafeBytes { bytes in
            var view = citizensdk_bytes_view_t()
            view.data = bytes.bindMemory(to: UInt8.self).baseAddress
            view.len = UInt64(bytes.count)
            return try body(view)
        }
    }

    func reconcileWalletCleanup() throws -> CitizenSDKOperation<Void> {
        try begin(accept: { citizensdk_reconcile_wallet_cleanup(handle, $0) }, decode: Read.empty)
    }

    /// 资源或资产创建前先由核心拒绝非法组合；平台不复制模块依赖规则。 / Before the creation of resources or assets, the core rejects illegal combination; the platform does not copy the module dependency rules.
    static func validateModules(_ modules: CitizenSDKModules) throws {
        try Checks.requireOK(citizensdk_validate_modules(modules.rawValue), "Invalid CitizenSDK modules")
    }

    /// 无实例、无宿主资源的公开验签，只借用公开输入并调用同一 Rust 实现。 / Public signature verification without instance and host resources only borrows public input and calls the same Rust implementation.
    static func encodePayload(kind: UInt32, fieldsJSON: String, payload: Data) throws -> Data {
        let fields = Data(fieldsJSON.utf8)
        guard (1...6).contains(kind), fields.count <= 4096, payload.count <= 16 * 1024 * 1024 else {
            throw CitizenSDKError(.invalidArgument, "Payload input exceeds boundary")
        }
        return try withViews([fields, payload]) { views in
            try coreOutput(maximum: 16 * 1024 * 1024) { output, capacity, required in
                citizensdk_encode_signing_payload(kind, views[0], views[1], output, capacity, required)
            }
        }
    }



    static func verify(accountID: Data, signature: Data, message: Data) throws -> Bool {
        guard accountID.count == 32, (signature.count == 64 || signature.count == 5261) else {
            throw CitizenSDKError(.invalidArgument, "accountId/signature length is invalid")
        }
        var account = citizensdk_account_id_t()
        _ = withUnsafeMutableBytes(of: &account.bytes) { accountID.copyBytes(to: $0) }
        var valid: UInt8 = 0
        let code = withViews([signature, message]) { views in
            citizensdk_verify_signature(&account, views[0], views[1], &valid)
        }
        try Checks.requireOK(code, "CitizenSDK signature verification failed")
        guard valid <= 1 else { throw CitizenSDKError(.integrity, "Core returned an invalid verification result") }
        return valid == 1
    }






    /// 独立于产品的签名。 核心拥有帐户模式路由和精确 转换应用程序；此绑定仅借用有界的不透明字节。
    /// Product-independent signing. Core owns account-mode routing and exact
    /// transform application; this binding only borrows bounded opaque bytes.













    func qrParse(_ text: String) throws -> CitizenQRDocument {
        let input = Data(text.utf8)
        let canonical = try withView(input) { view in
            try qrOutput(maximum: 65_536) { output, capacity, required in
                citizensdk_qr_parse(handle, view, 0, output, capacity, required)
            }
        }
        return try CitizenQRDocument(coreJSON: qrString(canonical))
    }



    func reviewQrSignRequest(_ text: String) throws -> CitizenSDKOperation<CitizenQRReview> {
        try withView(Data(text.utf8)) { view in
            try begin(accept: { citizensdk_review_qr_sign_request(handle, view, $0) }, decode: {
                try CitizenQRReview(owner: self, result: $0, json: Read.qr($0, kind: 19))
            }, retainsResult: true)
        }
    }

    func signQrRequest(_ review: CitizenQRReview) throws -> CitizenSDKOperation<CitizenQRDocument> {
        let operation = try review.withResult(owner: self) { result in
            try begin(accept: { citizensdk_sign_qr_request(handle, result, $0) }, decode: {
                let value = try CitizenQRDocument(coreJSON: Read.qr($0, kind: 20))
                guard value.kind == 2, let request = value.signRequest, !request.isEmpty, request.utf8.count <= 65_536 else {
                    throw CitizenSDKError(.integrity, "Core QR 签名结果缺少原请求关联")
                }
                return value
            })
        }
        // Core已原子标记领取；显式release单独归还原引用，释放失败不能掩盖已接纳的签名操作。 / Core has been atomically marked for collection; explicit release is returned to the return reference separately, and the failure of release cannot cover up the accepted signature operation.
        return operation
    }











    func qrDecodeLuminanceAll(_ data: Data, width: UInt32, height: UInt32,
                              rowStride: UInt32, firstOnly: Bool = false, transport:CitizenQRTransport?=nil, progress:((Int)->Void)?=nil) throws -> [CitizenQRDocument] {
        try callLock.withLock {
            try requireQRModule()
            var required = 0
            let first = data.withUnsafeBytes { bytes in
                citizensdk_qr_image_decode_luminance_all(bytes.bindMemory(to: UInt8.self).baseAddress,
                    data.count, width, height, rowStride, nil, 0, &required)
            }
            guard first == CITIZENSDK_QR_IMAGE_BUFFER_TOO_SMALL, required >= 4, required <= 4 + 64 * (4 + 2_331) else {
                throw qrImageError(first, "ZXing-C++ QR decode failed")
            }
            var output = Data(count: required)
            defer { output.resetBytes(in: 0..<output.count) }
            let capacity = output.count
            let second = data.withUnsafeBytes { bytes in
                output.withUnsafeMutableBytes { destination in
                    citizensdk_qr_image_decode_luminance_all(bytes.bindMemory(to: UInt8.self).baseAddress,
                        data.count, width, height, rowStride, destination.bindMemory(to: UInt8.self).baseAddress,
                        capacity, &required)
                }
            }
            guard second == CITIZENSDK_QR_IMAGE_OK, required == capacity else { throw qrImageError(second, "ZXing-C++ QR decode failed") }
            var offset = 0
            func integer() throws -> Int {
                guard offset + 4 <= output.count else { throw CitizenSDKError(.integrity, "QR image tuple is truncated") }
                let value = (0..<4).reduce(0) { $0 | Int(output[offset + $1]) << ($1 * 8) }
                offset += 4
                return value
            }
            let count = try integer()
            guard (1...64).contains(count) else { throw CitizenSDKError(.integrity, "QR image count is invalid") }
            var documents: [CitizenQRDocument] = []
            for index in 0..<count {
                let length = try integer()
                guard (1...2_331).contains(length), offset + length <= output.count else { throw CitizenSDKError(.integrity, "QR image text length is invalid") }
                if !firstOnly || index == 0 {
                    var raw=try qrString(Data(output[offset..<offset + length]))
                    if let transport,raw.lowercased().hasPrefix("ur:") {
                        let frame=try transport.next(raw);progress?(frame.progress)
                        guard frame.complete else {throw CitizenSDKError(.busy,"QR frames pending")}
                        raw=frame.text
                    }
                    documents.append(try qrParse(raw))
                }
                offset += length
            }
            guard offset == output.count else { throw CitizenSDKError(.integrity, "QR image tuple has trailing bytes") }
            return documents
        }
    }



    fileprivate func qrOutput(maximum: UInt64,
                          _ call: (UnsafeMutablePointer<UInt8>?, UInt64,
                                   UnsafeMutablePointer<UInt64>) -> Int32) throws -> Data {
        try callLock.withLock {
            try requireOpen()
            return try Self.coreOutput(maximum: maximum, call)
        }
    }

    /// 同一结果复制实现同时服务QR与无实例载荷编码，不复制算法或改变输出上限。 / The same result replication realizes simultaneous service QR and no instance load coding, without copying the algorithm or changing the output upper limit.
    fileprivate static func coreOutput(maximum: UInt64,
                          _ call: (UnsafeMutablePointer<UInt8>?, UInt64,
                                   UnsafeMutablePointer<UInt64>) -> Int32) throws -> Data {
            var required: UInt64 = 0
            try Checks.requireOK(call(nil, 0, &required), "QR output query failed")
            guard required > 0, required <= maximum, required <= UInt64(Int.max) else {
                throw CitizenSDKError(.integrity, "QR output length is invalid")
            }
            var output = Data(count: Int(required))
            let code = output.withUnsafeMutableBytes {
                call($0.bindMemory(to: UInt8.self).baseAddress, UInt64($0.count), &required)
            }
            try Checks.requireOK(code, "QR output copy failed")
            guard required == UInt64(output.count) else { throw CitizenSDKError(.integrity, "QR output length changed") }
            return output
    }

    fileprivate func qrString(_ data: Data) throws -> String {
        guard let value = String(data: data, encoding: .utf8), !value.isEmpty else {
            throw CitizenSDKError(.integrity, "QR output is not UTF-8")
        }
        return value
    }

    func requireQRModule() throws {
        try callLock.withLock {
            try requireOpen()
            guard selectedModules.contains(.qr) else {
                throw CitizenSDKError(.unsupported, "CitizenSDK QR module is not enabled")
            }
        }
    }

    fileprivate func qrImageError(_ status: citizensdk_qr_image_status_t,
                              _ fallback: String) -> CitizenSDKError {
        let code: CitizenSDKErrorCode = switch status {
        case CITIZENSDK_QR_IMAGE_INVALID_ARGUMENT, CITIZENSDK_QR_IMAGE_CAPACITY_EXCEEDED: .invalidArgument
        case CITIZENSDK_QR_IMAGE_NO_CODE: .notFound
        case CITIZENSDK_QR_IMAGE_MULTIPLE_CODES: .conflict
        case CITIZENSDK_QR_IMAGE_INVALID_UTF8: .decode
        default: .internalFailure
        }
        return CitizenSDKError(code, fallback)
    }



    func cancelPreparedTransaction(_ preparationID: String) throws {
        try callLock.withLock {
            try requireOpen()
            routerLock.lock()
            let prepared = preparedTransactionHandles.removeValue(forKey: preparationID)
            routerLock.unlock()
            guard let prepared else {
                throw CitizenSDKError(.notFound, "Transaction preparation was not found")
            }
            let status = citizensdk_prepared_transaction_release(handle, prepared)
            guard status == CITIZENSDK_OK else {
                routerLock.lock()
                preparedTransactionHandles[preparationID] = prepared
                routerLock.unlock()
                try Checks.requireOK(status, "prepared transaction release failed")
                return
            }
        }
    }

    func executePreparedTransaction(_ preparationID: String)
        throws -> CitizenSDKOperation<CitizenTransactionExecution> {
        routerLock.lock()
        let prepared = preparedTransactionHandles.removeValue(forKey: preparationID)
        routerLock.unlock()
        guard let prepared else {
            throw CitizenSDKError(.notFound, "Transaction preparation was not found")
        }
        do {
            return try begin(
                accept: { citizensdk_execute_prepared_transaction(handle, prepared, $0) },
                decode: Read.transactionExecution)
        } catch {
            // 当有界入场同步失败时，Core 会保留准备好的句柄。 / Core retains the prepared handle when bounded admission fails synchronously.
            routerLock.lock()
            preparedTransactionHandles[preparationID] = prepared
            routerLock.unlock()
            throw error
        }
    }

    func consumePreparedTransactionQrResponse(_ executionID: String, response: String)
        throws -> CitizenSDKOperation<CitizenTransactionExecution> {
        var identifier = try cExecutionID(executionID)
        return try withUnsafePointer(to: &identifier) { pointer in
            try withView(Data(response.utf8)) { responseView in
                try begin(
                    accept: {
                        citizensdk_transaction_execution_consume_qr_response(
                            handle, pointer, responseView, $0)
                    },
                    decode: Read.transactionExecution)
            }
        }
    }

    func cancelPreparedTransactionExecution(_ executionID: String) throws {
        var identifier = try cExecutionID(executionID)
        try withUnsafePointer(to: &identifier) { pointer in
            try Checks.requireOK(
                citizensdk_transaction_execution_cancel(handle, pointer),
                "transaction execution cancel failed")
        }
    }

    fileprivate func cExecutionID(_ value: String) throws -> citizensdk_transaction_execution_id_t {
        guard value.range(of: #"^0x[0-9a-f]{32}$"#, options: .regularExpression) != nil else {
            throw CitizenSDKError(.invalidArgument, "executionID is invalid")
        }
        var result = citizensdk_transaction_execution_id_t()
        let bytes = stride(from: 2, to: value.count, by: 2).compactMap { offset -> UInt8? in
            let start = value.index(value.startIndex, offsetBy: offset)
            let end = value.index(start, offsetBy: 2)
            return UInt8(value[start..<end], radix: 16)
        }
        guard bytes.count == 16 else { throw CitizenSDKError(.invalidArgument, "executionID is invalid") }
        withUnsafeMutableBytes(of: &result.bytes) { $0.copyBytes(from: bytes) }
        return result
    }













    func copyPreparedMnemonic(_ prepared: UInt64) throws -> SensitiveBytes {
        try callLock.withLock {
            try requireOpen()
            routerLock.lock(); let owned = preparedHandles.contains(prepared); routerLock.unlock()
            guard owned else { throw CitizenSDKError(.invalidHandle, "prepared wallet is unknown") }
            var required: UInt64 = 0
            try Checks.requireOK(
                citizensdk_prepared_wallet_copy_mnemonic(handle, prepared, nil, 0, &required),
                "prepared wallet mnemonic size query failed"
            )
            guard required <= 1_024 else { throw CitizenSDKError(.integrity, "prepared mnemonic exceeds the wallet contract") }
            let output = SensitiveBytes(count: Int(required))
            var confirmed = required
            let code = output.withUnsafeMutableBytes { bytes in
                citizensdk_prepared_wallet_copy_mnemonic(handle, prepared,
                                                         bytes.bindMemory(to: UInt8.self).baseAddress,
                                                         UInt64(bytes.count), &confirmed)
            }
            do {
                try Checks.requireOK(code, "prepared wallet mnemonic copy failed")
                guard confirmed == required else { throw CitizenSDKError(.integrity, "prepared mnemonic length changed") }
                return output
            } catch {
                output.clear()
                throw error
            }
        }
    }

    func commitPrepared(_ prepared: UInt64) throws -> CitizenSDKOperation<CitizenWalletProfile?> {
        try callLock.withLock {
            try requireOpen()
            routerLock.lock(); let owned = preparedHandles.contains(prepared); routerLock.unlock()
            guard owned else { throw CitizenSDKError(.invalidHandle, "prepared wallet is unknown") }
            let operation = try begin(accept: { citizensdk_commit_wallet_creation(handle, prepared, $0) },
                                      decode: Read.profile)
            routerLock.lock(); preparedHandles.remove(prepared); routerLock.unlock()
            return operation
        }
    }

    func releasePrepared(_ prepared: UInt64) throws {
        try callLock.withLock {
            try requireOpen()
            routerLock.lock(); let owned = preparedHandles.contains(prepared); routerLock.unlock()
            guard owned else { return }
            try Checks.requireOK(citizensdk_prepared_wallet_release(handle, prepared), "prepared wallet release failed")
            routerLock.lock(); preparedHandles.remove(prepared); routerLock.unlock()
        }
    }

    func close() throws {
        var prepared: Set<UInt64> = []
        var preparedTransactions: [String] = []
        try Self.withCheckpointSafeCloseGate(
            lock: callLock,
            checkpointRequired: {
                if closed { return false }
                routerLock.lock()
                let isBusy = !pending.isEmpty || !earlyCompletions.isEmpty || queuedDeliveries != 0
                prepared = preparedHandles
                preparedTransactions = preparedTransactionHandles.keys.sorted()
                routerLock.unlock()
                guard !isBusy else {
                    throw CitizenSDKError(.busy, "CitizenSDK has accepted work that has not completed")
                }
                return !teardown.snapshot.teardownStarted
            },
            lifecycle: readLifecycle
        ) {
            if closed { return }
            for identifier in preparedTransactions {
                try cancelPreparedTransaction(identifier)
                routerLock.lock()
                let removed = preparedTransactionHandles[identifier] == nil
                routerLock.unlock()
                guard removed else {
                    throw CitizenSDKError(.integrity, "prepared transaction release did not commit")
                }
            }
            try Self.releasePreparedBeforeDestroy(
                prepared.sorted(),
                release: { try releasePrepared($0) },
                destroy: {
                    guard deferredStateEvents.beginTeardownIfNoActiveDelivery() else {
                        throw CitizenSDKError(.busy, "CitizenSDK state event delivery is active")
                    }
                    try teardown.perform(
                        unsubscribe: {
                            try Checks.requireOK(
                                citizensdk_unsubscribe_capability_changes(handle),
                                "Core capability monitor could not stop"
                            )
                        },
                        clearCallback: {
                            try Checks.requireOK(
                                citizensdk_set_event_callback(handle, nil, nil),
                                "Core callback could not be cleared"
                            )
                        },
                        destroy: {
                            try Checks.requireOK(
                                citizensdk_destroy(handle),
                                "CitizenSDK Core destruction failed"
                            )
                        },
                        didDestroy: { finishSuccessfulDestroy() }
                    )
                }
            )
        }
    }

    /// 将权威生命周期检查及全部后续关闭工作与每个请求的受理操作串行化。测试注入同一个递归锁，证明并发 start 不能越过此检查点。
    /// Serializes the authoritative lifecycle check and all subsequent close
    /// work with every request admission. Tests inject the same recursive lock
    /// to prove a concurrent start cannot cross this checkpoint.
    internal static func withCheckpointSafeCloseGate<T>(
        lock: NSRecursiveLock,
        checkpointRequired: () throws -> Bool,
        lifecycle: () throws -> CitizenSDKLifecycle,
        body: () throws -> T
    ) throws -> T {
        try lock.withLock {
            if try checkpointRequired() { try requireCheckpointSafeForClose(lifecycle()) }
            return try body()
        }
    }

    /// 对运行中的 provider，Rust shutdown 是破坏性关闭；第一次 ABI 拆卸调用之前必须先正常停止并完成检查点持久化。
    /// Rust shutdown is destructive for a running provider; graceful stop and
    /// checkpoint completion must precede the first ABI teardown call.
    internal static func requireCheckpointSafeForClose(_ lifecycle: CitizenSDKLifecycle) throws {
        switch lifecycle {
        case .created, .stopped, .startFailed:
            return
        case .running:
            throw CitizenSDKError(.invalidState, "A running CitizenSDK must complete stop before close")
        case .starting, .importingState:
            throw CitizenSDKError(.busy, "CitizenSDK lifecycle transition is still running")
        case .disposed:
            throw CitizenSDKError(.invalidState, "Core reported disposed before core destruction")
        }
    }

    /// 恢复没有公共外墙。 实时运行实例首次尝试 正常的检查站停止；部分拆解跳过每个生命周期 查询/控制并直接恢复相位机。
    /// Recovery owns no public facade. A live running instance first attempts
    /// the normal checkpointing stop; partial teardown skips every lifecycle
    /// query/control and resumes the phase machine directly.
    func supervisedClose() async throws {
        switch try Self.supervisedCloseAction(
            teardownStarted: teardown.snapshot.teardownStarted,
            lifecycle: self.lifecycle
        ) {
        case .stopThenClose:
            // 停止或检查点失败可重试，绝不能静默降级为对仍运行实例的破坏性拆卸。
            // Stop/checkpoint failure is retryable and must not silently
            // degrade into destructive teardown of a still-running instance.
            try await stop().value()
        case .close:
            break
        }
        try close()
    }

    /// 依据权威 C 生命周期选择恢复路径，绝不依赖外观层延后收到事件的缓存。查询失败在拆卸开始前传播；已经部分拆卸时，跳过后续全部控制调用。
    /// Chooses recovery from the authoritative C lifecycle, never the facade's
    /// eventually-delivered event cache. Query failure is propagated before
    /// teardown begins; partial teardown bypasses every further control call.
    internal static func supervisedCloseAction(
        teardownStarted: Bool,
        lifecycle: () throws -> CitizenSDKLifecycle
    ) throws -> SupervisedCloseAction {
        if teardownStarted { return .close }
        switch try lifecycle() {
        case .running:
            return .stopThenClose
        case .starting, .importingState:
            throw CitizenSDKError(.busy, "CitizenSDK lifecycle transition is still running")
        case .created, .stopped, .startFailed, .disposed:
            return .close
        }
    }

    func enqueueForSupervisedClose() {
        Task { await Supervisor.shared.adopt(self) }
    }

    var teardownStarted: Bool { teardown.snapshot.teardownStarted }

    /// 只有全部准备资源所有者释放后才能销毁。释放失败立即停止拆卸，保留 Core 的准备资源集合，并允许稍后对同一存活 Core 重试 `close()`。
    /// Destruction is strictly after every prepared owner is released. A
    /// release failure stops teardown, leaves Core's prepared set intact and
    /// permits a later `close()` retry on the same live Core.
    internal static func releasePreparedBeforeDestroy(
        _ prepared: [UInt64],
        release: (UInt64) throws -> Void,
        destroy: () throws -> Void
    ) throws {
        for handle in prepared { try release(handle) }
        try destroy()
    }

    fileprivate func bindCallback() throws {
        try Checks.requireOK(
            citizensdk_set_event_callback(handle, eventCallback,
                                           Unmanaged.passUnretained(self).toOpaque()),
            "Core callback binding failed"
        )
        try Checks.requireOK(
            citizensdk_subscribe_capability_changes(handle),
            "Core capability subscription failed"
        )
    }

    fileprivate func begin<T: Sendable>(accept: (UnsafeMutablePointer<UInt64>) -> Int32,
                                    decode: @escaping (UInt64) throws -> T,
                                    retainsResult: Bool = false,
                                    transferID: String? = nil) throws -> CitizenSDKOperation<T> {
        if let transferID { TransferDiagnostics.event("apple_core_begin", "transfer_id=\(transferID)") }
        return try callLock.withLock {
            if let transferID { TransferDiagnostics.event("apple_core_lock_acquired", "transfer_id=\(transferID)") }
            try requireOpen()
            let cancellation = Cancellation()
            let operationID = try OperationIdentifiers.shared.allocate()
            let operation = CitizenSDKOperation<T>(operationID: operationID) { [weak self, cancellation] in
                guard let self, let request = cancellation.value() else { return false }
                return try self.cancel(request)
            }
            routerLock.lock()
            guard !admissionInProgress, earlyCompletions.isEmpty else {
                routerLock.unlock()
                throw CitizenSDKError(.integrity, "Core admission router is not quiescent")
            }
            admissionInProgress = true
            routerLock.unlock()

            var requestID: UInt64 = 0
            if let transferID {
                TransferDiagnostics.event("apple_abi_start", "transfer_id=\(transferID) swift_operation_id=\(operationID)")
            }
            let code = accept(&requestID)
            let acceptedRequestID = requestID
            if let transferID {
                TransferDiagnostics.event("apple_abi_end",
                    "transfer_id=\(transferID) swift_operation_id=\(operationID) request_id=\(requestID) code=\(code)")
            }
            let pending = Pending(
                decode: { raw in
                    guard let transferID else { return try decode(raw) }
                    return try TransferDiagnostics.measure("apple_completion_decode",
                        "transfer_id=\(transferID) swift_operation_id=\(operationID) request_id=\(acceptedRequestID)"
                    ) { try decode(raw) }
                },
                complete: { result in
                    operation.complete(result.flatMap { value in
                        guard let typed = value as? T else {
                            return .failure(CitizenSDKError(.integrity, "Core result type drifted"))
                        }
                        return .success(typed)
                    })
                },
                retainsResult: retainsResult
            )
            routerLock.lock()
            admissionInProgress = false
            let accepted = code == 0 && requestID != 0 && self.pending[requestID] == nil
            let completion = accepted ? earlyCompletions.removeValue(forKey: requestID) : nil
            let ownsEarlyDelivery = accepted && completion != nil
            if ownsEarlyDelivery { queuedDeliveries += 1 }
            let rejectedCompletions = Array(earlyCompletions.values)
            earlyCompletions.removeAll(keepingCapacity: true)
            if accepted && completion == nil { self.pending[requestID] = pending }
            routerLock.unlock()
            rejectedCompletions.forEach { _ = citizensdk_result_release($0) }

            if code != 0 { try Checks.requireOK(code, "Core request was rejected") }
            guard requestID != 0 else { throw CitizenSDKError(.integrity, "Core returned an empty request identity") }
            guard accepted else { throw CitizenSDKError(.integrity, "Core reused an active request identity") }
            cancellation.bind(requestID)
            defer {
                if ownsEarlyDelivery {
                    routerLock.lock(); queuedDeliveries -= 1; routerLock.unlock()
                }
            }
            if let completion { routeCompletion(result: completion, pending: pending) }
            return operation
        }
    }

    fileprivate func cancel(_ requestID: UInt64) throws -> Bool {
        try callLock.withLock {
            try requireOpen()
            let code = citizensdk_cancel_request(handle, requestID)
            if code == CitizenSDKErrorCode.unsupported.rawValue { return false }
            try Checks.requireOK(code, "Core cancellation was rejected")
            return true
        }
    }

    fileprivate func receive(_ event: citizensdk_event_t) {
        switch event.event_type {
        case 1:
            TransferDiagnostics.event("apple_core_callback", "request_id=\(event.request_id)")
            var release: UInt64?
            routerLock.lock()
            if let pending = pending.removeValue(forKey: event.request_id) {
                // 移除与交付所有权在同一次路由锁提交中完成。因此 close 必定看到 `pending` 或已排队交付，即使完成观察者同步恢复或重入，也不能与回调拆卸重叠。
                // Removal and delivery ownership are one router-lock commit.
                // Close therefore observes either `pending` or queued delivery,
                // so even a synchronously resumed/reentrant completion observer
                // cannot overlap callback teardown.
                queuedDeliveries += 1
                routerLock.unlock(); routeCompletion(result: event.result, pending: pending)
                routerLock.lock(); queuedDeliveries -= 1; routerLock.unlock()
            } else if admissionInProgress {
                if earlyCompletions[event.request_id] == nil {
                    earlyCompletions[event.request_id] = event.result
                } else {
                    release = event.result
                }
                routerLock.unlock()
            } else {
                release = event.result
                routerLock.unlock()
            }
            if let release { _ = citizensdk_result_release(release) }
        case 2:


            // route. Raw Core watch results remain owned and are released here.
            if event.result != 0 { _ = citizensdk_result_release(event.result) }
        case 3:
            enqueueDeferredStateEvent(.capabilities(sequence: event.sequence))
        case 4:
            enqueueDeferredStateEvent(.lifecycle(sequence: event.sequence))
        case 5:
            guard event.request_id == 0, event.result == 0,
                  event.capability_revision == 0, event.reserved == 0 else { return }
            enqueueDeferredStateEvent(.history(sequence: event.sequence))
        case 7:
            guard event.request_id == 0, event.result == 0,
                  event.capability_revision == 0, event.reserved == 0 else { return }
            enqueueDeferredStateEvent(.wallet(sequence: event.sequence))
        case 6:
            guard event.request_id == 0, event.result != 0,
                  event.capability_revision == 0, event.reserved == 0 else {
                if event.result != 0 { _ = citizensdk_result_release(event.result) }
                return
            }
            do {
                let block = try Read.block(event.result)
                guard block.finality == .finalized else {
                    throw CitizenSDKError(.integrity, "Core finalized event carried a best block")
                }
                _ = citizensdk_result_release(event.result)
                enqueueDeferredStateEvent(.finalized(sequence: event.sequence, block: block))
            } catch {
                _ = citizensdk_result_release(event.result)
            }
        default:
            if event.result != 0 { _ = citizensdk_result_release(event.result) }
        }
    }

    fileprivate func routeCompletion(result: UInt64, pending: Pending) {
        let outcome: Result<Any, Error>
        do { outcome = .success(try pending.decode(result)) }
        catch { outcome = .failure(error) }
        if pending.retainsResult, case .success = outcome {
            // 只有 QrReview 转移结果所有权，内部 owner 在确认接纳或取消后释放。 / Only QrReview transfers the ownership of the results, and the internal owner is released after confirming the acceptance or cancellation.
            pending.complete(outcome)
            return
        }
        let release = citizensdk_result_release(result)
        if release != 0, case .success = outcome {
            pending.complete(.failure(CitizenSDKError(.integrity, "Core result ownership could not be released")))
        } else {
            pending.complete(outcome)
        }
    }

    /// 仅在 C 回调返回后运行。交付门和 `callLock` 将其与 close 线性化：要么本次查询拥有活动交付，close 返回 BUSY；要么拆卸先获执行权，本工作被跳过。
    /// Runs only after the C callback has returned. The delivery gate and
    /// `callLock` linearize against close: either this query owns an active
    /// delivery and close returns BUSY, or teardown wins and the work is skipped.
    fileprivate func enqueueDeferredStateEvent(_ event: DeferredStateEvent) {
        deferredStateEvents.enqueue { [self] in
            do {
                switch event {
                case let .history(sequence):
                    publish(.historyChanged(sequence: sequence))
                case let .wallet(sequence):
                    publish(.walletChanged(sequence: sequence))
                case let .finalized(sequence, block):
                    publish(.finalizedBlockChanged(sequence: sequence, finalized: block))
                case let .capabilities(sequence):
                    publish(.capabilitiesChanged(sequence: sequence, capabilities: try capabilities()))
                case let .lifecycle(sequence):
                    publish(.lifecycleChanged(sequence: sequence, lifecycle: try lifecycle()))
                }
            } catch {
                // 生命周期状态可以同步查询。 失败或 拆解式通知是故意不发明的。
                // Lifecycle state is synchronously queryable. A failed or
                // teardown-raced notification is deliberately not invented.
            }
        }
    }

    fileprivate func publish(_ event: CitizenSDKEvent) {
        routerLock.lock(); let listener = eventListener; routerLock.unlock()
        listener?(event)
    }

    fileprivate func requireOpen() throws {
        if closed || handle == 0 { throw CitizenSDKError(.invalidState, "CitizenSDK core bridge is closed") }
        try teardown.requireOperational()
    }

    /// 呼叫者持有`callLock`（直接或递归），因此返回的值 不能竞速申请入场或第一个拆解阶段。
    /// Caller holds `callLock` (directly or recursively), so the returned value
    /// cannot race request admission or the first teardown phase.
    fileprivate func readLifecycle() throws -> CitizenSDKLifecycle {
        var value: UInt32 = 0
        try Checks.requireOK(citizensdk_get_lifecycle(handle, &value), "Core lifecycle query failed")
        guard let lifecycle = CitizenSDKLifecycle(rawValue: value) else {
            throw CitizenSDKError(.integrity, "Core returned an unknown lifecycle")
        }
        return lifecycle
    }

    fileprivate func finishSuccessfulDestroy() {
        handle = 0
        closed = true
        routerLock.lock(); eventListener = nil; routerLock.unlock()
        // 仅在持有 `callLock` 的 `close()` 内调用。即使公开外观对象随后仍有强引用，Host 及其 SQLite 存储也必须恰在 Core 成功销毁时结束。
        // Called only from `close()` while `callLock` is held. Host (and
        // its SQLite stores) ends exactly at successful Core destruction, even
        // when the public facade remains strongly reachable afterward.
        let resources = abiResources
        abiResources = nil
        resources?.releaseAfterSuccessfulDestroy()
    }

    fileprivate func cAccount(_ data: Data) throws -> citizensdk_account_id_t {
        let checked = try InputLimits.accountID(data)
        var output = citizensdk_account_id_t()
        _ = withUnsafeMutableBytes(of: &output.bytes) { checked.copyBytes(to: $0) }
        return output
    }

    fileprivate func cBlock(_ block: CitizenBlockRef) -> citizensdk_block_ref_t {
        var output = citizensdk_block_ref_t()
        output.struct_size = UInt32(MemoryLayout<citizensdk_block_ref_t>.size)
        output.abi_version = CITIZENSDK_ABI_VERSION
        _ = withUnsafeMutableBytes(of: &output.hash) { block.hash.copyBytes(to: $0) }
        output.number = block.number
        output.finality = block.finality.rawValue
        output.reserved = 0
        return output
    }

    fileprivate func withAccounts<T>(_ values: [Data], body: (UnsafePointer<citizensdk_account_id_t>?, UInt32) throws -> T) throws -> T {
        let accounts = try values.map(cAccount)
        return try accounts.withUnsafeBufferPointer { try body($0.baseAddress, UInt32($0.count)) }
    }

    fileprivate func withSensitiveViews<T>(_ first: SensitiveBytes, _ second: SensitiveBytes,
                                       body: (citizensdk_bytes_view_t, citizensdk_bytes_view_t) throws -> T) rethrows -> T {
        try first.withUnsafeBytes { a in try second.withUnsafeBytes { b in
            var av = citizensdk_bytes_view_t(); av.data = a.bindMemory(to: UInt8.self).baseAddress; av.len = UInt64(a.count)
            var bv = citizensdk_bytes_view_t(); bv.data = b.bindMemory(to: UInt8.self).baseAddress; bv.len = UInt64(b.count)
            return try body(av, bv)
        } }
    }

    internal static func withViews<T>(_ values: [Data], body: ([citizensdk_bytes_view_t]) throws -> T) rethrows -> T {
        func descend(_ index: Int, _ collected: [citizensdk_bytes_view_t]) throws -> T {
            if index == values.count { return try body(collected) }
            return try values[index].withUnsafeBytes { bytes in
                var view = citizensdk_bytes_view_t(); view.data = bytes.bindMemory(to: UInt8.self).baseAddress; view.len = UInt64(bytes.count)
                return try descend(index + 1, collected + [view])
            }
        }
        return try descend(0, [])
    }

    fileprivate func withView<T>(_ value: Data, body: (citizensdk_bytes_view_t) throws -> T) rethrows -> T {
        try value.withUnsafeBytes { bytes in
            var view = citizensdk_bytes_view_t(); view.data = bytes.bindMemory(to: UInt8.self).baseAddress; view.len = UInt64(bytes.count)
            return try body(view)
        }
    }

    static func lastError(fallback: String) -> String {
        var required: UInt64 = 0
        guard citizensdk_last_error_copy(nil, 0, &required) == 0, required <= UInt64(Int.max) else { return fallback }
        var bytes = Data(count: Int(required))
        var confirmed = required
        let code = bytes.withUnsafeMutableBytes {
            citizensdk_last_error_copy($0.bindMemory(to: UInt8.self).baseAddress, UInt64($0.count), &confirmed)
        }
        guard code == 0, confirmed == required, let value = String(data: bytes, encoding: .utf8), !value.isEmpty else { return fallback }
        return value
    }
}

private func eventCallback(_ context: UnsafeMutableRawPointer?,
                                     _ event: UnsafePointer<citizensdk_event_t>?) {
    guard let context, let event else { return }
    Unmanaged<Core>.fromOpaque(context).takeUnretainedValue().receive(event.pointee)
}

private extension NSRecursiveLock {
    func withLock<T>(_ body: () throws -> T) rethrows -> T {
        lock(); defer { unlock() }
        return try body()
    }
}

import CoreGraphics
import ImageIO

/// 同实例真实钱包快照的拥有者；释放与接纳共用锁，不暴露Core句柄。 / The owner of the real wallet snapshot of the same instance; release and accept shared locks without exposing the Core handle.
public final class CitizenWalletInspection: @unchecked Sendable {
    public let state: CitizenWalletState
    private let owner: Core
    private let lock = NSLock()
    private var result: UInt64
    private var released: ((CitizenWalletInspection) -> Void)?
    internal init(owner: Core, result: UInt64, state: CitizenWalletState) {
        self.owner = owner; self.result = result; self.state = state
    }
    internal func withResult<T>(owner: Core, _ body: (UInt64) throws -> T) throws -> T {
        lock.lock(); defer { lock.unlock() }
        guard self.owner === owner, result != 0 else { throw CitizenSDKError(.invalidState, "钱包检查资源已释放或跨实例") }
        return try body(result)
    }
    internal func onRelease(_ handler: @escaping (CitizenWalletInspection) -> Void) {
        lock.lock(); defer { lock.unlock() }; released = handler
    }
    public func repairHot(walletIndex: UInt32) throws -> CitizenSDKOperation<CitizenWalletState> {
        try owner.repairHotWallet(self, walletIndex: walletIndex)
    }
    public func rename(walletIndex: UInt32, name: String) throws -> CitizenSDKOperation<CitizenWalletState> {
        try owner.renameDiagnosticWallet(self, walletIndex: walletIndex, name: InputLimits.accountName(name))
    }
    public func delete(walletIndex: UInt32) throws -> CitizenSDKOperation<CitizenWalletState> {
        try owner.deleteDiagnosticWallet(self, walletIndex: walletIndex)
    }
    public func release() throws {
        lock.lock()
        if result != 0 {
            do { try owner.releaseWalletInspection(result) }
            catch { lock.unlock(); throw error }
            result = 0
        }
        let handler = released; released = nil; lock.unlock()
        handler?(self)
    }
    deinit { try? release() }
}

/// 一个CitizenSDK核心实例的原生Swift立面。 / Native Swift facade for one CitizenSDK Core instance.
///
/// 不暴露Core裸句柄，不提供页面或窗口。显式钱包输入和受控备份资源可短时 / Do not expose Core bare handles, and do not provide pages or windows. Emplicit wallet input and controlled backup resources can be short-time
/// 携带敏感内容；普通签名只引用SDK金库，界面与展示文案由宿主负责。 / Carry sensitive content; ordinary signatures only refer to the SDK vault, and the host is responsible for the interface and display copy.
public final class CitizenSdk: @unchecked Sendable {
#if os(iOS)
    /// 派生默认值只读Core编译能力，不在产品重建算法选择策略。
    public static func defaultAccountDerivation() throws -> CitizenAccountDerivation {
        guard let value = CitizenAccountDerivation(rawValue: citizensdk_default_account_algorithm()), value != .automatic else {
            throw CitizenSDKError(.integrity, "Core returned an invalid default derivation")
        }
        return value
    }
#endif

    public func setWalletPrompt(addAccounts: String, authorize: String, cancel: String) throws {
        try core.setWalletPrompt(Vault.Prompt(addAccounts: addAccounts, authorize: authorize, cancel: cancel))
    }
    private let stateLock = NSLock()
    private let core: Core
    private var lifecycleValue: CitizenSDKLifecycle
    private var closed = false
    private var resourcesClosing = false
    private var preparedWallets: [ObjectIdentifier: CitizenSDKPreparedWallet] = [:]
    private var privateKeys: [ObjectIdentifier: CitizenSDKPrivateKey] = [:]
    private var qrReviews: [ObjectIdentifier: CitizenQRReview] = [:]
    private var qrTransports: [ObjectIdentifier: CitizenQRTransport] = [:]
    private var walletInspections: [ObjectIdentifier: CitizenWalletInspection] = [:]
    private var qrCaptures: [ObjectIdentifier: CitizenSDKQrCapture] = [:]
    private var eventHandler: ((CitizenSDKEvent) -> Void)?

    private init(core: Core, lifecycle: CitizenSDKLifecycle) {
        self.core = core
        lifecycleValue = lifecycle
        CloseGate.shared.registerOpen(self)
    }

    /// 钱包、签名和链先校验国家快照；纯QR不读取国家文件。 / Wallet, signing and chain validate the national snapshot first; QR-only reads no national file.
    public var network:CitizenNetwork? {core.network}
    public var storageScope:String {core.storageScope}
    public static func prepareNetwork(countryCode:String,modules:CitizenSDKModules = .full) throws -> CitizenNetwork {
        try Core.validateModules(modules)
        return try CitizenNetwork(countryCode:countryCode,data:Assets.load(countryCode:countryCode),modules:modules)
    }
    public static func open(modules:CitizenSDKModules = .full,network:CitizenNetwork? = nil,storageRoot:URL? = nil) throws -> CitizenSdk {
        try Core.validateModules(modules)
        let selected=modules.contains(.chain) || modules.usesSecrets
            ? try network ?? prepareNetwork(countryCode:"CN",modules:modules):nil
        if selected == nil && network != nil {throw CitizenSDKError(.invalidArgument,"纯QR不接收网络")}
        return try finishOpen(Core.open(network:selected,storageRoot:storageRoot,modules:modules))
    }
    internal static func open(storageRoot:URL,applicationID:String?,network:CitizenNetwork? = nil,modules:CitizenSDKModules = .full) throws -> CitizenSdk {
        let selected=modules.contains(.chain) || modules.usesSecrets
            ? try network ?? prepareNetwork(countryCode:"CN",modules:modules):nil
        return try finishOpen(Core.open(network:selected,storageRoot:storageRoot,applicationID:applicationID,modules:modules))
    }

    private static func finishOpen(_ core: Core) throws -> CitizenSdk {
        return try finalizeOpen(
            lifecycle: core.lifecycle,
            install: { lifecycle in
            let sdk = CitizenSdk(core: core, lifecycle: lifecycle)
            core.setEventListener { [weak sdk] event in sdk?.receive(event) }
            return sdk
            },
            cleanup: {
            // 新创建的实例仍在可销毁的CREATED中 状态。 在关闭 Core 和 所有主机资源尽最大努力。
            // A freshly created instance is still in the destroyable CREATED
            // state. Preserve the initialization error while closing Core and
            // all host resources best-effort.
            core.setEventListener(nil)
            do { try core.close() }
            catch { core.enqueueForSupervisedClose() }
            }
        )
    }

    deinit {
        stateLock.lock()
        let needsRecovery = !closed
        let keys = Array(privateKeys.values)
        let captures = Array(qrCaptures.values)
        stateLock.unlock()
        keys.forEach { $0.requestClose() }
        captures.forEach { $0.requestClose() }
        if needsRecovery { core.enqueueForSupervisedClose() }
        CloseGate.shared.forget(self)
    }

    /// 生产构造函数与源码级故障注入测试共用一条清理门。任一生命周期或监听器安装失败都必须恰好关闭新建 Core 一次，同时保留原始错误。
    /// One cleanup gate shared by the production constructor and source-level
    /// fault-injection tests. Any lifecycle or listener-install failure must
    /// close the freshly-created Core exactly once while preserving the
    /// original error.
    internal static func finalizeOpen<T>(
        lifecycle: () throws -> CitizenSDKLifecycle,
        install: (CitizenSDKLifecycle) throws -> T,
        cleanup: () -> Void
    ) throws -> T {
        do { return try install(lifecycle()) }
        catch { cleanup(); throw error }
    }

    public var lifecycle: CitizenSDKLifecycle {
        stateLock.lock(); defer { stateLock.unlock() }
        return lifecycleValue
    }

    public func setEventHandler(_ handler: ((CitizenSDKEvent) -> Void)?) throws {
        stateLock.lock(); defer { stateLock.unlock() }
        guard !closed else { throw CitizenSDKError(.invalidState, "CitizenSDK is closed") }
        eventHandler = handler
    }

    public func start() async throws {
        let core=self.core

        try await (core.begin(accept: { citizensdk_start(core.handle, $0) }, decode: Read.empty)).value()
    }


    public func stop() async throws {
        let core=self.core

        try await (core.begin(accept: { citizensdk_stop(core.handle, $0) }, decode: Read.empty)).value()
    }

    public func refreshCapabilities() async throws {
        let core=self.core

        try await (core.begin(accept: { citizensdk_refresh_capabilities(core.handle, $0) }, decode: Read.empty)).value()
    }

    public func capabilities() throws -> CitizenSDKCapabilities {
        let core=self.core
 return try (core.callLock.withLock {
            try core.requireOpen()
            var value = citizensdk_capability_snapshot_t()
            value.struct_size = UInt32(MemoryLayout<citizensdk_capability_snapshot_t>.size)
            value.abi_version = CITIZENSDK_ABI_VERSION
            try Checks.requireOK(citizensdk_get_capabilities(core.handle, &value), "Core capability query failed")
            return try Read.capabilities(value)
        }) }
    public func finalizedHead() async throws -> CitizenBlockRef {
        let core=self.core
 return try await (core.begin(accept: { citizensdk_get_finalized_head(core.handle, $0) }, decode: Read.block)).value() }
    public func syncStatus() async throws -> CitizenChainSyncStatus {
        let core=self.core
 return try await (core.begin(accept: { citizensdk_get_sync_status(core.handle, $0) }, decode: Read.syncStatus)).value() }
    public func bestHead() async throws -> CitizenBlockRef {
        let core=self.core
 return try await (core.begin(accept: { citizensdk_get_best_head(core.handle, $0) }, decode: Read.block)).value() }
    public func finalizedBlock(at number: UInt64) async throws -> CitizenBlockRef {
        let core=self.core

        return try await (core.begin(accept: { citizensdk_get_finalized_block_at(core.handle, (number), $0) },
                  decode: Read.block)).value()
    }
    public func resolveFinalizedBlock(hash: Data, number: UInt64) async throws -> CitizenBlockRef {
        let core=self.core

let checked = try InputLimits.accountID((hash), label: "block hash")
        return try await (checked.withUnsafeBytes { bytes in
            try core.begin(accept: {
                citizensdk_resolve_finalized_block(
                    core.handle, bytes.bindMemory(to: UInt8.self).baseAddress, (number), $0)
            }, decode: Read.block)
        }).value()
    }
    public func blockHeader(_ block: CitizenBlockRef) async throws -> CitizenBlockHeader {
        let core=self.core

var value = core.cBlock((block))
        return try await (withUnsafePointer(to: &value) { pointer in
            try core.begin(accept: { citizensdk_get_block_header_at(core.handle, pointer, $0) },
                      decode: Read.blockHeader)
        }).value()
    }
    public func blockBody(_ block: CitizenBlockRef) async throws -> CitizenBlockBody {
        let core=self.core

var value = core.cBlock((block))
        return try await (withUnsafePointer(to: &value) { pointer in
            try core.begin(accept: { citizensdk_get_block_body_at(core.handle, pointer, $0) },
                      decode: Read.blockBody)
        }).value()
    }
    public func runtimeContext(_ block: CitizenBlockRef) async throws -> CitizenRuntimeContext {
        let core=self.core

var value = core.cBlock((block))
        return try await (withUnsafePointer(to: &value) { pointer in
            try core.begin(accept: { citizensdk_get_runtime_context_at(core.handle, pointer, $0) },
                      decode: Read.runtimeContext)
        }).value()
    }
    public func storage(_ block: CitizenBlockRef, key: Data) async throws -> Data? {
        let core=self.core

var value = core.cBlock((block))
        return try await (withUnsafePointer(to: &value) { pointer in
            try core.withView((InputLimits.storageKey(key))) { view in
                try core.begin(accept: { citizensdk_get_storage_at(core.handle, pointer, view, $0) },
                          decode: Read.storage)
            }
        }).value()
    }
    public func storageBatch(_ block: CitizenBlockRef, keys: [Data]) async throws -> [Data?] {
        let core=self.core

var value = core.cBlock((block))
        return try await (withUnsafePointer(to: &value) { pointer in
            try Core.withViews((InputLimits.storageKeys(keys))) { views in
                try views.withUnsafeBufferPointer { buffer in
                    try core.begin(accept: {
                        citizensdk_get_storage_batch_at(
                            core.handle, pointer, buffer.baseAddress, UInt32(buffer.count), $0)
                    }, decode: Read.storageBatch)
                }
            }
        }).value()
    }
    public func storageKeysPaged(_ finalizedBlock: CitizenBlockRef, prefix: Data,
                                 startKey: Data? = nil, limit: UInt32 = 1_000) async throws -> [Data] {
        let core=self.core

        guard finalizedBlock.finality == .finalized, (1...4_096).contains(prefix.count),
              startKey.map({ (1...4_096).contains($0.count) }) ?? true,
              (1...1_000).contains(limit) else {
            throw CitizenSDKError(.invalidArgument, "storage keys page request is invalid")
        }
var value = core.cBlock((finalizedBlock))
        return try await (withUnsafePointer(to: &value) { pointer in
            try Core.withViews([(prefix), (startKey) ?? Data()]) { views in
                try core.begin(accept: {
                    citizensdk_get_storage_keys_paged(
                        core.handle, pointer, views[0], (startKey) == nil ? 0 : 1,
                        views[1], (limit), $0)
                }, decode: { result in
                    let values = try Read.storageBatch(result)
                    guard values.allSatisfy({ $0 != nil }) else {
                        throw CitizenSDKError(.integrity, "Core storage key page contains an absent key")
                    }
                    return values.compactMap { $0 }
                })
            }
        }).value()
    }
    public func callRuntimeAPI(_ block: CitizenBlockRef, method: String,
                               arguments: Data) async throws -> Data {
        let core=self.core

        guard (1...128).contains(method.utf8.count),
              method.range(of: #"^[A-Za-z][A-Za-z0-9_]*_[A-Za-z0-9_]+$"#,
                           options: .regularExpression) != nil,
              arguments.count <= 1_024 * 1_024 else {
            throw CitizenSDKError(.invalidArgument, "Runtime API request is invalid")
        }
var value = core.cBlock((block))
        return try await (withUnsafePointer(to: &value) { pointer in
            try Core.withViews([Data((method).utf8), (arguments)]) { views in
                try core.begin(accept: {
                    citizensdk_call_runtime_api(core.handle, pointer, views[0], views[1], $0)
                }, decode: { result in
                    guard let output = try Read.storage(result) else {
                        throw CitizenSDKError(.integrity, "Core Runtime API output is absent")
                    }
                    return output
                })
            }
        }).value()
    }
    public func systemEvents(_ finalizedBlock: CitizenBlockRef) async throws -> Data? {
        let core=self.core

        guard finalizedBlock.finality == .finalized else {
            throw CitizenSDKError(.invalidArgument, "System.Events requires a finalized block")
        }
var value = core.cBlock((finalizedBlock))
        return try await (withUnsafePointer(to: &value) { pointer in
            try core.begin(accept: { citizensdk_get_system_events_at(core.handle, pointer, $0) },
                      decode: Read.storage)
        }).value()
    }
    public func exportState() async throws -> CitizenChainState {
        let core=self.core
 return try await (core.begin(accept: { citizensdk_export_state(core.handle, $0) }, decode: Read.chainState)).value() }
    public func importState(_ state: CitizenChainState) async throws {
        let core=self.core
var block = core.cBlock((state).finalized)
 try await (withUnsafePointer(to: &block) { pointer in
            try core.withView((state).database) { view in
                try core.begin(accept: {
                    citizensdk_import_state(core.handle, pointer, (state).formatVersion, view, $0)
                }, decode: { result in
                    let imported = try Read.block(result)
                    guard imported == (state).finalized else {
                        throw CitizenSDKError(
                            .integrity,
                            "Core imported-state receipt does not match its finalized anchor")
                    }
                    return ()
                })
            }
        }).value() }

    /// 返回 Core 发行包链身份的创世哈希；只要求启用 chain，不要求启动或同步轻节点。 / Return the creation hash of the Core distribution package chain identity; only the chain is required to be enabled, not required to start or synchronize the light node.
    public func genesisHash() throws -> Data {
        let core=self.core
 return try (core.callLock.withLock {
            try core.requireOpen()
            var output = Data(count: 32)
            let code = output.withUnsafeMutableBytes {
                citizensdk_get_genesis_hash(core.handle, $0.bindMemory(to: UInt8.self).baseAddress)
            }
            try Checks.requireOK(code, "Core genesis hash query failed")
            return output
        }) }

    public func accountBalance(accountID: Data) async throws -> CitizenAccountBalance {
        let core=self.core

var account = try core.cAccount((InputLimits.accountID(accountID)))
        return try await (withUnsafePointer(to: &account) { pointer in
            try core.begin(accept: { citizensdk_get_finalized_account_balance(core.handle, pointer, $0) },
                      decode: Read.balance)
        }).value()
    }

    /// 同一已验证 finalized 块的批量余额；保持输入顺序和重复项，空列表仍交由 Core 校验状态。 / The batch balance of the same verified finalized block; keep the input order and duplicate items, and the empty list is still checked by Core.
    public func accountBalances(accountIDs: [Data]) async throws -> [CitizenAccountBalance] {
        let core=self.core

        return try await (core.withAccounts((InputLimits.balanceAccountIDs(accountIDs))) { pointer, count in
            try core.begin(accept: { citizensdk_get_finalized_account_balances(core.handle, pointer, count, $0) },
                      decode: { try Read.balances($0, accountIDs: InputLimits.balanceAccountIDs(accountIDs)) })
        }).value()
    }

    public func accountNonce(accountID: Data) async throws -> CitizenAccountNonce {
        let core=self.core

var account = try core.cAccount((InputLimits.accountID(accountID)))
        return try await (withUnsafePointer(to: &account) { pointer in
            try core.begin(accept: { citizensdk_get_account_nonce(core.handle, pointer, $0) }, decode: Read.nonce)
        }).value()
    }

    public func feeSnapshot() async throws -> CitizenFeeSnapshot {
        let core=self.core
 return try await (core.begin(accept: { citizensdk_get_best_fee_snapshot(core.handle, $0) }, decode: Read.fee)).value() }
#if os(iOS)
    /// 在原请求释放结果前取得Core估算，沿用同一快照和精确u128。
    public func estimateFee(amountFen: CitizenU128) async throws -> CitizenFeeEstimate {
        let core = self.core
        return try await core.begin(accept: { citizensdk_get_best_fee_snapshot(core.handle, $0) }, decode: { result in
            let snapshot = try Read.fee(result)
            var amount = citizensdk_u128_t()
            amount.low = amountFen.low; amount.high = amountFen.high
            var fee = citizensdk_u128_t(), minimum = citizensdk_u128_t()
            try Checks.requireOK(citizensdk_result_estimate_fee(result, amount, &fee, &minimum), "Core fee estimation failed")
            return CitizenFeeEstimate(snapshot: snapshot,
                feeFen: CitizenU128(low: fee.low, high: fee.high),
                minimumSelfPayFen: CitizenU128(low: minimum.low, high: minimum.high))
        }).value()
    }
#endif

    public func walletState() throws -> CitizenSDKOperation<CitizenWalletState> {
        let core=self.core
 return try (core.begin(accept: { citizensdk_get_wallet_state(core.handle, $0) }, decode: Read.walletState)) }

    public func inspectWallets() throws -> CitizenSDKOperation<CitizenWalletInspection> {
        let core=self.core

        return try resourceOperation {
            try core.inspectWallets().map { [self] inspection in
                inspection.onRelease { [weak self] value in
                    guard let self else { return }
                    self.stateLock.lock(); defer { self.stateLock.unlock() }
                    self.walletInspections.removeValue(forKey: ObjectIdentifier(value))
                }
                self.stateLock.lock()
                let accepting = !self.closed && !self.resourcesClosing
                let available = self.walletInspections.count < 64
                if accepting && available { self.walletInspections[ObjectIdentifier(inspection)] = inspection }
                self.stateLock.unlock()
                guard accepting && available else {
                    try inspection.release()
                    throw CitizenSDKError(accepting ? .queueFull : .cancelled, "钱包检查资源不能接纳")
                }
                return inspection
            }
        }
    }




    public func importColdAccount(accountID: Data, name: String = "") throws -> CitizenSDKOperation<CitizenWalletState> {
        let core=self.core

        let account = try InputLimits.accountID(accountID)
        let checkedName = name.isEmpty ? "" : try InputLimits.accountName(name)
        return try core.importColdAccountID(account, name: checkedName)
    }

    public func importColdAccount(cc58Address: String, name: String = "") throws -> CitizenSDKOperation<CitizenWalletState> {
        let core=self.core

        guard !cc58Address.isEmpty, cc58Address.utf8.count <= 64 else {
            throw CitizenSDKError(.invalidArgument, "cold account CC58 is invalid")
        }
        let checkedName = name.isEmpty ? "" : try InputLimits.accountName(name)
let address = Data((cc58Address).utf8), nameBytes = Data((checkedName).utf8)
        return try (core.withView(address) { addressView in
            try core.withView(nameBytes) { nameView in
                try core.begin(accept: { citizensdk_import_cold_account_cc58(core.handle, addressView, nameView, $0) },
                          decode: Read.walletState)
            }
        })
    }

    public func reorderWalletAccountsWithoutDefaultChange(expectedRevision: UInt64, accountIDs: [Data]) throws -> CitizenSDKOperation<CitizenWalletState> {
        let core=self.core

        guard (1...InputLimits.maximumCatalogAccounts).contains(accountIDs.count) else { throw CitizenSDKError(.invalidArgument, "wallet catalog size is invalid") }
        return try (core.withAccounts((accountIDs.map { try InputLimits.accountID($0) })) { pointer, count in
            try core.begin(accept: {
                citizensdk_reorder_wallet_accounts_without_default_change(
                    core.handle, (expectedRevision), pointer, count, $0)
            }, decode: Read.walletState)
        })
    }

    /// 默认顺序只经原默认账户授权的同一Core CAS提交，不在绑定层另建变更门。 / The default order is only submitted through the same Core CAS authorized by the original default account, and no change door is built at the binding layer.
    public func beginDefaultAccountChange(expectedRevision: UInt64, accountIDs: [Data], ttlSeconds: UInt64 = 90) throws -> CitizenSDKOperation<CitizenDefaultAccountChangeOutcome> {
        let core=self.core

        guard (1...256).contains(accountIDs.count), (1...300).contains(ttlSeconds) else {
            throw CitizenSDKError(.invalidArgument, "default-account change input is invalid")
        }
        return try (core.withAccounts((accountIDs.map { try InputLimits.accountID($0) })) { accounts, count in
            try core.begin(accept: {
                citizensdk_begin_default_account_change(
                    core.handle, (expectedRevision), accounts, count, (ttlSeconds), $0)
            }, decode: Read.defaultAccountChange)
        })
    }

    public func consumeDefaultAccountChange(sessionID: String, response: String) throws -> CitizenSDKOperation<CitizenDefaultAccountChangeOutcome> {
        let core=self.core

        try CitizenSdk.validateExternal(sessionID: sessionID, response: response)
        return try (Core.withViews([Data((sessionID).utf8), Data((response).utf8)]) { views in
            try core.begin(accept: {
                citizensdk_consume_default_account_change(core.handle, views[0], views[1], $0)
            }, decode: Read.defaultAccountChange)
        })
    }

    /// 付款选择与钱包级改名不进入签名/默认账户变更；原子修订由Core验证。 / Payment selection and wallet-level name change do not enter the signature/default account change; atomic revision is verified by Core.
    public func setActiveWallet(expectedRevision: UInt64, walletIndex: UInt32) throws -> CitizenSDKOperation<CitizenWalletState> {
        let core=self.core

        return try (core.begin(accept: { citizensdk_set_active_wallet(core.handle, (expectedRevision), (walletIndex), $0) },
                  decode: Read.walletState))
    }

    public func renameWallet(expectedRevision: UInt64, walletIndex: UInt32, name: String) throws -> CitizenSDKOperation<CitizenWalletState> {
        let core=self.core

        return try (core.withView(Data((InputLimits.accountName(name)).utf8)) { view in
            try core.begin(accept: { citizensdk_rename_wallet(core.handle, (expectedRevision), (walletIndex), view, $0) },
                      decode: Read.walletState)
        })
    }

    public func renameAccount(accountID: Data, name: String) throws -> CitizenSDKOperation<CitizenWalletState> {
        let core=self.core

var account = try core.cAccount((InputLimits.accountID(accountID)))
        let bytes = Data(try InputLimits.accountName(name).utf8)
        return try (withUnsafePointer(to: &account) { pointer in
            try core.withView(bytes) { view in
                try core.begin(accept: { citizensdk_rename_account(core.handle, pointer, view, $0) },
                          decode: Read.walletState)
            }
        })
    }

    public func deleteAccount(accountID: Data) throws -> CitizenSDKOperation<CitizenWalletState> {
        let core=self.core

var account = try core.cAccount((InputLimits.accountID(accountID)))
        return try (withUnsafePointer(to: &account) { pointer in
            try core.begin(accept: { citizensdk_delete_account(core.handle, pointer, $0) },
                      decode: Read.walletState)
        })
    }

    public func setActiveWalletAccount(accountID: Data) throws -> CitizenSDKOperation<CitizenWalletProfile> {
        let core=self.core

var account = try core.cAccount((InputLimits.accountID(accountID)))
        return try (withUnsafePointer(to: &account) { pointer in
            try core.begin(accept: { citizensdk_set_active_wallet_account(core.handle, pointer, $0) }, decode: Read.profile)
        }).map {
            guard let value = $0 else { throw CitizenSDKError(.integrity, "set active account returned no profile") }
            return value
        }
    }

    /// 普通清除不追加授权；“签名并删除”在Core内先完成真实授权签名。 / Ordinary clearing does not add authorization; "Sign and Delete" completes the real authorization signature in Core first.
    public func deleteWallet() throws -> CitizenSDKOperation<CitizenWalletState> {
        let core=self.core
 return try (core.begin(accept: { citizensdk_delete_wallet(core.handle, $0) }, decode: Read.walletState)) }
    public func signAndDeleteWallet() throws -> CitizenSDKOperation<CitizenWalletState> {
        let core=self.core
 return try (core.begin(accept: { citizensdk_sign_and_delete_wallet(core.handle, $0) }, decode: Read.walletState)) }

    public func reconcileWalletCleanup() throws -> CitizenSDKOperation<CitizenWalletProfile?> {
        let core=self.core

        let cleanup = try core.reconcileWalletCleanup()
        let result = CitizenSDKOperation<CitizenWalletProfile?>(operationID: cleanup.operationID, cancel: cleanup.cancel)
        cleanup.observe { [core] outcome in
            switch outcome {
            case .success:
                do { try core.walletProfile().observe { result.complete($0) } }
                catch { result.complete(.failure(error)) }
            case let .failure(error): result.complete(.failure(error))
            }
        }
        return result
    }

    /// 签名是独立公开模块，不要求开启钱包管理或轻节点。 / The signature is an independent public module, which does not require opening wallet management or light nodes.


    public func qrParse(_ text: String) throws -> CitizenQRDocument {
        let core=self.core

let input = Data((text).utf8)
        let canonical = try core.withView(input) { view in
            try core.qrOutput(maximum: 65_536) { output, capacity, required in
                citizensdk_qr_parse(core.handle, view, 0, output, capacity, required)
            }
        }
        return try (CitizenQRDocument(coreJSON: core.qrString(canonical)))
    }
    public func qrEncodeDocument(_ content: CitizenQRContent) throws -> CitizenQRDocument {
        let core=self.core

let input = Data((content.inputJSON).utf8)
        guard input.count <= 65_536 else { throw CitizenSDKError(.invalidArgument, "QR content exceeds boundary") }
        let output = try core.withView(input) { view in
            try core.qrOutput(maximum: 65_536) { output, capacity, required in
                citizensdk_qr_encode_document(core.handle, view, output, capacity, required)
            }
        }
        return try (CitizenQRDocument(coreJSON: core.qrString(output)))
    }
    public func qrPrepareAccountAuthorization(action: UInt32, payload: Data, accountID: String) throws -> CitizenQRAuthorization {
        let core=self.core

let account = Data((accountID).utf8)
        guard (payload).count <= 1920, account.count <= 1024 else { throw CitizenSDKError(.invalidArgument, "Authorization input exceeds boundary") }
        let output = try Core.withViews([(payload), account]) { views in
            try core.qrOutput(maximum: 65_536) { output, capacity, required in
                citizensdk_qr_prepare_account_authorization(core.handle, (action), views[0], views[1], output, capacity, required)
            }
        }
        return try (CitizenQRAuthorization(coreJSON: core.qrString(output)))
    }

    public func qrCreateSignRequest(action: UInt16, signerAccountID: Data,
                                    reviewPayload: Data, ttlSeconds: UInt64 = 120) throws -> String {
        let core=self.core

var account = try core.cAccount((signerAccountID))
        let output = try withUnsafePointer(to: &account) { account in
            try core.withView((reviewPayload)) { payloadView in
                try core.qrOutput(maximum: 65_536) { output, capacity, required in
                    citizensdk_qr_create_sign_request(core.handle, (action), account, payloadView,
                                                       (ttlSeconds), output, capacity, required)
                }
            }
        }
        return try (core.qrString(output))
    }

    /// 同实例非消费验签；不会提交交易或改变目录。 / The same instance does not consume signature verification; will not submit transactions or change the catalog.
    public func qrValidateSignResponse(sessionID: String, response: String) throws {
        let core=self.core

        try (core.callLock.withLock {
            try core.requireOpen()
            try core.withView(Data((sessionID).utf8)) { session in
                try core.withView(Data((response).utf8)) { text in
                    try Checks.requireOK(
                        citizensdk_qr_validate_sign_response(core.handle, session, text),
                        "QR response preflight failed")
                }
            }
        })
    }

    public func qrConsumeSignResponse(_ text: String) throws -> Data {
        let core=self.core

        return try core.withView(Data(text.utf8)) { view in
            try core.qrOutput(maximum: 5261) { output, capacity, required in
                citizensdk_qr_consume_sign_response_bytes(core.handle, view, output, capacity, required)
            }
        }
    }

    public func qrCancelSignRequest(_ requestID: String) throws -> Bool {
        let core=self.core

        return try (core.callLock.withLock {
            try core.requireOpen()
            var cancelled: UInt8 = 0
            try core.withView(Data((requestID).utf8)) { view in
                try Checks.requireOK(
                    citizensdk_qr_cancel_sign_request(core.handle, view, &cancelled),
                    "QR request cancellation failed"
                )
            }
            guard cancelled <= 1 else { throw CitizenSDKError(.integrity, "Core returned invalid QR cancellation state") }
            return cancelled == 1
        })
    }

    public func qrEncodeAccountID(_ accountID: Data) throws -> String {
        let core=self.core

var account = try core.cAccount((accountID))
        let output = try withUnsafePointer(to: &account) { account in
            try core.qrOutput(maximum: 2_331) { output, capacity, required in
                citizensdk_qr_encode_account_id(core.handle, account, output, capacity, required)
            }
        }
        return try (core.qrString(output))
    }

    public func qrDecodeLuminance(_ data: Data, width: UInt32, height: UInt32,
                                  rowStride: UInt32) throws -> CitizenQRDocument {
        let core=self.core

guard let first = try core.qrDecodeLuminanceAll(data, width: width, height: height, rowStride: rowStride, firstOnly: true).first else {
            throw CitizenSDKError(.notFound, "image contains no QR code")
        }
        return first
    }

    public func qrEncode(_ text: String, scale: UInt32 = 4) throws -> CitizenQRImage {
        let core=self.core

        return try (core.callLock.withLock {
            try core.requireQRModule()
            let input = Data((text).utf8)
            var width: UInt32 = 0
            var height: UInt32 = 0
            var required = 0
            let first = input.withUnsafeBytes { bytes in
                citizensdk_qr_image_encode_text(bytes.bindMemory(to: UInt8.self).baseAddress,
                    input.count, (scale), nil, 0, &width, &height, &required)
            }
            guard first == CITIZENSDK_QR_IMAGE_BUFFER_TOO_SMALL, required > 0,
                  required <= 16 * 1_024 * 1_024 else {
                throw core.qrImageError(first, "ZXing-C++ QR encode failed")
            }
            var output = Data(count: required)
            let capacity = output.count
            let second = input.withUnsafeBytes { bytes in
                output.withUnsafeMutableBytes { destination in
                    citizensdk_qr_image_encode_text(bytes.bindMemory(to: UInt8.self).baseAddress,
                        input.count, (scale), destination.bindMemory(to: UInt8.self).baseAddress,
                        capacity, &width, &height, &required)
                }
            }
            guard second == CITIZENSDK_QR_IMAGE_OK, required == capacity,
                  UInt64(width) * UInt64(height) == UInt64(output.count) else {
                throw core.qrImageError(second, "ZXing-C++ QR encode failed")
            }
            return CitizenQRImage(width: width, height: height, luminance: output)
        })
    }

    /// ImageIO仅解编码图片像素，所有码识别、协议与用途判断复用SDK唯一链路。 / ImageIO only de-encodes picture pixels, and all code recognition, protocol and use judgment reuse SDK unique links.
    public func decodeImage(_ encodedImage: Data, purpose: CitizenQRScanPurpose) throws -> [CitizenQRScanResult] {
        let core=self.core

        guard !encodedImage.isEmpty, encodedImage.count <= 16 * 1024 * 1024 else { throw CitizenSDKError(.invalidArgument, "encoded image size is invalid") }
        try core.requireQRModule()
        guard let source = CGImageSourceCreateWithData(encodedImage as CFData, nil),
              let properties = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
              let rawWidth = properties[kCGImagePropertyPixelWidth] as? NSNumber,
              let rawHeight = properties[kCGImagePropertyPixelHeight] as? NSNumber,
              (1...4096).contains(rawWidth.intValue), (1...4096).contains(rawHeight.intValue),
              let image = CGImageSourceCreateImageAtIndex(source, 0, [kCGImageSourceShouldCache: false] as CFDictionary),
              (1...4096).contains(image.width), (1...4096).contains(image.height) else {
            throw CitizenSDKError(.decode, "encoded image dimensions are invalid")
        }
        var pixels = Data(count: image.width * image.height * 4)
        var luminance = Data(count: image.width * image.height)
        defer { pixels.resetBytes(in: 0..<pixels.count); luminance.resetBytes(in: 0..<luminance.count) }
        try pixels.withUnsafeMutableBytes { bytes in
            guard let context = CGContext(data: bytes.baseAddress, width: image.width, height: image.height,
                bitsPerComponent: 8, bytesPerRow: image.width * 4, space: CGColorSpaceCreateDeviceRGB(),
                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue) else {
                throw CitizenSDKError(.unavailable, "image pixel buffer is unavailable")
            }
            context.draw(image, in: CGRect(x: 0, y: 0, width: CGFloat(image.width), height: CGFloat(image.height)))
        }
        luminance.withUnsafeMutableBytes { (outputBytes: UnsafeMutableRawBufferPointer) in
            let output = outputBytes.bindMemory(to: UInt8.self)
            pixels.withUnsafeBytes { (inputBytes: UnsafeRawBufferPointer) in
                let input = inputBytes.bindMemory(to: UInt8.self)
                for index in 0..<output.count {
                    let pixelOffset = index * 4
                    let red = Int(input[pixelOffset]) * 77
                    let green = Int(input[pixelOffset + 1]) * 150
                    let blue = Int(input[pixelOffset + 2]) * 29
                    let weightedLuminance = red + green + blue
                    output[index] = UInt8(weightedLuminance >> 8)
                }
            }
        }
        do {
            return try core.qrDecodeLuminanceAll(luminance, width: UInt32(image.width), height: UInt32(image.height), rowStride: UInt32(image.width))
                .map { try CitizenQRScanResult(document: $0, purpose: purpose) }
        } catch let error as CitizenSDKError where error.code == .notFound { return [] }
    }

    public func signQrRequest(_ review:CitizenQRReview)throws->CitizenSDKOperation<CitizenQRSigned> {
        let core=self.core
        return try core.signQrRequest(review).map { CitizenQRSigned(document: $0) }
    }
    public func resetQrScan() throws {try core.callLock.withLock {
        try core.requireOpen();try Checks.requireOK(citizensdk_qr_reset_scan(core.handle),"QR scan reset failed")
    }}
    public func qrEncoder(_ text:String) throws -> CitizenQRTransport {try makeQrTransport(text)}
    public func qrDecoder() throws -> CitizenQRTransport {try makeQrTransport(nil)}
    private func makeQrTransport(_ text:String?) throws -> CitizenQRTransport {
        try requireResourceAdmission();try core.requireQRModule()
        let resource=try CitizenQRTransport(text:text){[weak self] value in
            guard let self else{return};self.stateLock.lock();self.qrTransports.removeValue(forKey:ObjectIdentifier(value));self.stateLock.unlock()
        }
        stateLock.lock();let accepting = !closed && !resourcesClosing
        if accepting {qrTransports[ObjectIdentifier(resource)]=resource};stateLock.unlock()
        guard accepting else {resource.close();throw CitizenSDKError(.cancelled,"SDK resources are closing")}
        return resource
    }

    public func reviewQrRequest(_ text: String) throws -> CitizenSDKOperation<CitizenQRReview> {
        let core=self.core

        return try resourceOperation {
        try core.reviewQrSignRequest(text).map { [self] review in
            review.onRelease { [weak self] value in
                guard let self else { return }
                self.stateLock.lock(); defer { self.stateLock.unlock() }
                self.qrReviews.removeValue(forKey: ObjectIdentifier(value))
            }
            self.stateLock.lock()
            let accepting = !self.closed && !self.resourcesClosing
            if accepting { self.qrReviews[ObjectIdentifier(review)] = review }
            self.stateLock.unlock()
            guard accepting else { try review.release(); throw CitizenSDKError(.cancelled, "SDK is closed") }
            return review
        }
        }
    }

    /// 显式私钥查看只返回资源；警告、确认、显示与清屏仍由宿主原UI负责。 / The explicit private key view only returns resources; the host's original UI is still responsible for warning, confirmation, display and clearing.
    @MainActor
    public func openPrivateKey(accountID: Data) async throws -> CitizenSDKPrivateKey {
        let ticket = try CloseGate.shared.reserve(self)
        defer { CloseGate.shared.finish(self, token: ticket) }
        let resource = try CitizenSDKPrivateKey(owner: core,
            accountID: InputLimits.accountID(accountID)) { [weak self] resource in
                self?.removePrivateKey(resource)
            }
        guard registerPrivateKey(resource) else {
            resource.requestClose()
            throw CitizenSDKError(.cancelled, "SDK is closing resources")
        }
        CloseGate.shared.finish(self, token: ticket)
        do { try await resource.waitUntilReady(); return resource }
        catch { try? await resource.close(); throw error }
    }

    private func registerPrivateKey(_ resource: CitizenSDKPrivateKey) -> Bool {
        stateLock.lock(); defer { stateLock.unlock() }
        guard !closed && !resourcesClosing else { return false }
        privateKeys[ObjectIdentifier(resource)] = resource
        return true
    }
    private func removePrivateKey(_ resource: CitizenSDKPrivateKey) {
        stateLock.lock(); defer { stateLock.unlock() }
        privateKeys.removeValue(forKey: ObjectIdentifier(resource))
    }
    private func ownedPrivateKeys() -> [CitizenSDKPrivateKey] {
        stateLock.lock(); defer { stateLock.unlock() }
        return Array(privateKeys.values)
    }

    /// 将一个应用程序编码的不透明RuntimeCall绑定到精确的链状态，无需签名。 / Binds one application-encoded opaque RuntimeCall to exact chain state without signing.
    public func prepareTransaction(sourceAccountID: Data,
                                   callData: Data) async throws -> CitizenPreparedTransaction {
        let core=self.core

        guard (1...1_024 * 1_024).contains(callData.count) else {
            throw CitizenSDKError(.invalidArgument, "callData must contain 1...1 MiB bytes")
        }
var sourceAccount = try core.cAccount((InputLimits.accountID(sourceAccountID, label: "sourceAccountID")))
        return try await (withUnsafePointer(to: &sourceAccount) { sourcePointer in
            try core.withView((callData)) { view in
                try core.begin(
                    accept: { citizensdk_prepare_transaction(core.handle, sourcePointer, view, $0) },
                    decode: { result in
                        let (nativeHandle, value) = try Read.preparedTransaction(result)
                        core.routerLock.lock()
                        let existing = core.preparedTransactionHandles.updateValue(
                            nativeHandle, forKey: value.preparationID)
                        core.routerLock.unlock()
                        guard existing == nil else {
                            _ = citizensdk_prepared_transaction_release(core.handle, nativeHandle)
                            throw CitizenSDKError(.integrity, "Core returned a duplicate preparation identity")
                        }
                        return value
                    }
                )
            }
        }).value()
    }

    public func cancelPreparedTransaction(preparationID: String) throws {
        let core=self.core

        guard preparationID.range(
            of: #"^0x[0-9a-f]{32}$"#,
            options: .regularExpression
        ) != nil else {
            throw CitizenSDKError(.invalidArgument, "preparationID is invalid")
        }
        try (core.callLock.withLock {
            try core.requireOpen()
            core.routerLock.lock()
            let prepared = core.preparedTransactionHandles.removeValue(forKey: (preparationID))
            core.routerLock.unlock()
            guard let prepared else {
                throw CitizenSDKError(.notFound, "Transaction preparation was not found")
            }
            let status = citizensdk_prepared_transaction_release(core.handle, prepared)
            guard status == CITIZENSDK_OK else {
                core.routerLock.lock()
                core.preparedTransactionHandles[(preparationID)] = prepared
                core.routerLock.unlock()
                try Checks.requireOK(status, "prepared transaction release failed")
                return
            }
        })
    }

    public func executePreparedTransaction(preparationID: String) async throws
        -> CitizenTransactionExecution {
        let core=self.core

        return try await core.executePreparedTransaction(preparationID).value()
    }

    public enum CitizenPayInterval: String, Codable, Sendable { case monthly, yearly }
    public enum CitizenPayParty: String, Codable, Sendable { case payer, recipient }

    public struct CitizenPayActor: Codable, Sendable {
        public let cid: String
        public let role: String
        public init(cid: String, role: String) { self.cid = cid; self.role = role }
    }

    public enum CitizenPayRecipientKind: String, Codable, Sendable { case institution, person }

    public struct CitizenPayRecipientSubject: Codable, Sendable {
        public let kind: CitizenPayRecipientKind
        public let cid: String
        public init(kind: CitizenPayRecipientKind, cid: String) { self.kind = kind; self.cid = cid }
    }

    public struct CitizenPayTerms: Codable, Sendable {
        public let payer: String
        public let recipient: String
        public let recipientSubject: CitizenPayRecipientSubject
        public let amount: String
        public let authorizationId: String
        public let validUntilMs: UInt64
        public let actor: CitizenPayActor?
        public init(payer: String, recipient: String, recipientSubject: CitizenPayRecipientSubject, amount: String,
                    authorizationId: String, validUntilMs: UInt64, actor: CitizenPayActor? = nil) {
            self.payer = payer
            self.recipient = recipient
            self.recipientSubject = recipientSubject
            self.amount = amount
            self.authorizationId = authorizationId
            self.validUntilMs = validUntilMs
            self.actor = actor
        }
    }

    private struct CitizenPayEnvelope<Action: Encodable>: Encodable {
        let genesisHash: String
        let action: Action
    }
    private struct CitizenPayCharge: Encodable {
        let op: String
        let signer: String
        let terms: CitizenPayTerms
        let interval: CitizenPayInterval?
    }
    private struct CitizenPayTermination: Encodable {
        let op = "terminate"
        let signer: String
        let agreementId: String
        let payer: String
        let recipient: String
        let party: CitizenPayParty
        let actor: CitizenPayActor?
    }
    private struct CitizenPayPaymentQuery: Encodable {
        let op = "payment"
        let agreementId: String
        let period: UInt64
    }

    public func prepareCitizenPayOnce(genesisHash: String, signer: String, terms: CitizenPayTerms)
        async throws -> CitizenPreparedTransaction {
        let action = CitizenPayCharge(op: "payOnce", signer: signer, terms: terms, interval: nil)
        return try await prepareCitizenPay(JSONEncoder().encode(CitizenPayEnvelope(genesisHash: genesisHash, action: action)))
    }

    public func prepareCitizenPayRecurring(genesisHash: String, signer: String, terms: CitizenPayTerms, interval: CitizenPayInterval)
        async throws -> CitizenPreparedTransaction {
        let action = CitizenPayCharge(op: "startRecurring", signer: signer, terms: terms, interval: interval)
        return try await prepareCitizenPay(JSONEncoder().encode(CitizenPayEnvelope(genesisHash: genesisHash, action: action)))
    }

    public func prepareCitizenPayTermination(genesisHash: String, signer: String, agreementId: String,
        payer: String, recipient: String, party: CitizenPayParty, actor: CitizenPayActor? = nil)
        async throws -> CitizenPreparedTransaction {
        let action = CitizenPayTermination(signer: signer, agreementId: agreementId, payer: payer,
                                   recipient: recipient, party: party, actor: actor)
        return try await prepareCitizenPay(JSONEncoder().encode(CitizenPayEnvelope(genesisHash: genesisHash, action: action)))
    }

    public func getCitizenPayPayment(genesisHash: String, agreementId: String, period: UInt64) async throws -> Data {
        let action = CitizenPayPaymentQuery(agreementId: agreementId, period: period)
        return try await queryCitizenPay(JSONEncoder().encode(CitizenPayEnvelope(genesisHash: genesisHash, action: action)))
    }

    private struct CitizenPayRecipientQuery: Encodable {
        let op = "resolveRecipient"
        let subject: CitizenPayRecipientSubject
    }

    public func resolveCitizenPayRecipient(genesisHash: String, subject: CitizenPayRecipientSubject) async throws -> Data {
        let action = CitizenPayRecipientQuery(subject: subject)
        return try await queryCitizenPay(JSONEncoder().encode(CitizenPayEnvelope(genesisHash: genesisHash, action: action)))
    }

    /// Prepare a CitizenPay request for the existing hot or external signing flow.
    public func prepareCitizenPay(_ request: Data) async throws -> CitizenPreparedTransaction {
        let core = self.core
        return try await core.withView(request) { view in
            try core.begin(accept: { citizensdk_citizenpay(core.handle, view, $0) }, decode: { result in
                let (nativeHandle, value) = try Read.preparedTransaction(result)
                let inserted = core.routerLock.withLock {
                    guard core.preparedTransactionHandles[value.preparationID] == nil else { return false }
                    core.preparedTransactionHandles[value.preparationID] = nativeHandle
                    return true
                }
                guard inserted else {
                    _ = citizensdk_prepared_transaction_release(core.handle, nativeHandle)
                    throw CitizenSDKError(.integrity, "Duplicate CitizenPay preparation")
                }
                return value
            })
        }.value()
    }

    /// Query CitizenPay at a verified finalized block. The JSON result includes its anchor.
    public func queryCitizenPay(_ request: Data) async throws -> Data {
        let core = self.core
        guard let data = try await core.withView(request, body: { view in
            try core.begin(accept: { citizensdk_citizenpay(core.handle, view, $0) }, decode: Read.storage)
        }).value() else {
            throw CitizenSDKError(.integrity, "Missing CitizenPay result")
        }
        return data
    }

    private func onchainTransfer<T: Sendable>(
        _ request: Data, decode: @escaping (UInt64) throws -> T, transferID: String? = nil
    ) throws -> CitizenSDKOperation<T> {
        guard (1...4096).contains(request.count) else {
            throw CitizenSDKError(.invalidArgument, "Invalid transfer request size")
        }
        return try core.withView(request) { view in
            try core.begin(accept: { citizensdk_onchain_transfer(core.handle, view, $0) }, decode: decode,
                           transferID: transferID)
        }
    }

    public func previewOnchainTransfer(_ request: Data) async throws -> Data {
        guard let preview = try await onchainTransfer(request, decode: Read.storage).value() else {
            throw CitizenSDKError(.integrity, "Missing transfer preview")
        }
        return preview
    }

    public func confirmOnchainTransfer(_ request: Data) async throws -> CitizenTransactionExecution {
        let id = TransferDiagnostics.transferID(in: request)
        return try await onchainTransfer(request, decode: Read.transactionExecution, transferID: id).value()
    }

    public func cancelOnchainTransfer(_ request: Data) async throws {
        _ = try await onchainTransfer(request, decode: Read.storage).value()
    }

    public func getOnchainTransferRecord(_ request: Data) async throws -> CitizenTransactionHistoryPage {
        try await onchainTransfer(request, decode: Read.transactionHistoryPage).value()
    }

    public func consumePreparedTransactionQrResponse(executionID: String, response: String)
        async throws -> CitizenTransactionExecutionCompleted {
        guard (1...65_536).contains(response.utf8.count) else {
            throw CitizenSDKError(.invalidArgument, "response must contain 1...65536 UTF-8 bytes")
        }
        let value = try await core
            .consumePreparedTransactionQrResponse(executionID, response: response).value()
        guard case let .completed(completed) = value else {
            throw CitizenSDKError(.integrity, "Core did not return a terminal transaction execution")
        }
        return completed
    }

    public func cancelPreparedTransactionExecution(executionID: String) throws {
        let core=self.core

        try core.cancelPreparedTransactionExecution(executionID)
    }

    /// 读取本地仅执行历史记录。 没有推断出帐户或业务过滤。 / Reads the local execution-only history. No account or business filtering is inferred.
    public func getTransactionHistory(beforeExecutionID:String?=nil,limit:UInt32=100) async throws->CitizenTransactionHistoryPage {
        let core=self.core
        guard (1...100).contains(limit) else {throw CitizenSDKError(.invalidArgument,"limit must be in 1...100")}
        let operation:CitizenSDKOperation<CitizenTransactionHistoryPage>
        if let beforeExecutionID {
            var identifier=try core.cExecutionID(beforeExecutionID)
            operation=try withUnsafePointer(to:&identifier){pointer in
                try core.begin(accept:{citizensdk_get_transaction_history(core.handle,pointer,limit,$0)},decode:Read.transactionHistoryPage)
            }
        } else {
            operation=try core.begin(accept:{citizensdk_get_transaction_history(core.handle,nil,limit,$0)},decode:Read.transactionHistoryPage)
        }
        return try await operation.value()
    }

    /// 推进一批有界的非终端SDK提交的交易。 / Advances a bounded batch of non-terminal SDK-submitted transactions.
    public func syncTransactionHistory() async throws -> CitizenTransactionHistoryPage {
        let core=self.core

        return try await (core.begin(
            accept: { citizensdk_sync_transaction_history(core.handle, $0) },
            decode: Read.transactionHistoryPage
        )).value()
    }

    /// 只销毁已达到检查点安全状态的 Core。运行实例必须先完成 `stop`；已受理请求及自有资源尚存时返回 BUSY。
    /// Destroys only checkpoint-safe Core state. A running instance must first
    /// complete `stop`; accepted requests and owned resources fail BUSY.
    public func close() throws {
        stateLock.lock()
        if closed { stateLock.unlock(); return }
        let state = lifecycleValue
        stateLock.unlock()
        switch state {
        case .created, .stopped, .startFailed: break
        case .disposed: return
        case .running:
            throw CitizenSDKError(.invalidState, "A running CitizenSDK must complete stop before close")
        case .starting, .importingState:
            throw CitizenSDKError(.busy, "CitizenSDK lifecycle transition is still running")
        }
        try finishClose()
    }

    private func finishClose() throws {
        let core=self.core

        let registry = CloseGate.shared
        guard let reservation = try registry.beginClose(self) else {
            commitClosedFacade(reservation: nil)
            return
        }
        do {
            let keys = ownedPrivateKeys()
            let captures = ownedCaptures()
            keys.forEach { $0.requestClose() }
            captures.forEach { $0.requestClose() }
            guard keys.isEmpty && captures.isEmpty else { throw CitizenSDKError(.busy, "private key resources are still draining") }
            try releasePreparedResources()
            try core.close()
        } catch {
            let requiresSupervisor = registry.failClose(
                self, reservation: reservation, teardownStarted: core.teardownStarted
            )
            if requiresSupervisor { enqueueForSupervisedClose() }
            throw error
        }
        commitClosedFacade(reservation: reservation)
    }

    /// 仅由分离监督器使用。与仅恢复 Core 不同，此处保留外观对象并尊重活动资源所有权；Core 运行中时，先执行正常检查点持久化停止，再关闭。
    /// Used only by the detach supervisor. Unlike Core-only recovery this
    /// retains the facade, respects active resource ownership, and runs a
    /// normal checkpointing stop before close when the Core is running.
    internal func supervisedClose() async throws {
        let core=self.core

        // 恢复不得读取 `lifecycleValue`：Core 可能已完成停止，而生命周期事件尚未到达此外观对象。Core 查询权威 C 生命周期，并继续尚未结束的 ABI 拆卸。
        // Recovery must not consult `lifecycleValue`: the Core can complete a
        // stop before its lifecycle event reaches this facade. Core queries
        // the authoritative C lifecycle and resumes any partial ABI teardown.
        let registry = CloseGate.shared
        guard let reservation = try registry.beginClose(self, origin: .supervised) else {
            commitClosedFacade(reservation: nil)
            return
        }
        do {
            for resource in ownedPrivateKeys() { try await resource.close() }
            for resource in ownedCaptures() { try await resource.close() }
            try releasePreparedResources()
            try await core.supervisedClose()
        } catch {
            // 此方法已在生命周期主管下执行，因此甚至 拆分前的失败在演员重试之间保持关闭。
            // This method already runs under the lifecycle supervisor, so even
            // a pre-teardown failure stays closing between actor retries.
            _ = registry.failClose(
                self, reservation: reservation, teardownStarted: core.teardownStarted
            )
            throw error
        }
        commitClosedFacade(reservation: reservation)
    }

    internal func enqueueForSupervisedClose() {
        Task { await Supervisor.shared.adopt(self) }
    }

    /// 只有在成功销毁核心后才承诺公开处置。 足够的 帼立门也进行并发显式/收机完成提交 登记墓碑正好一次。
    /// Commits public disposal only after successful Core destruction. The
    /// idempotent gate also makes concurrent explicit/reaper completion commit
    /// the registry tombstone exactly once.
    private func commitClosedFacade(
        reservation: CloseGate.CloseReservation?
    ) {
        // 不持有 `stateLock`，先发布已销毁墓碑，阻止外观对象释放提交期间任何钱包 UI 进入。
        // Publish the destroyed tombstone first, without holding `stateLock`,
        // so no wallet UI can enter while facade disposal is being committed.
        CloseGate.shared.commitClosed(self, reservation: reservation)
        stateLock.lock()
        let didCommit = !closed
        if didCommit {
            lifecycleValue = .disposed
            closed = true
            eventHandler = nil
        }
        stateLock.unlock()
    }

    public func validatePassword(_ password: String) throws -> CitizenWalletInputValidation {
        return try Core.validateWalletInput(password, kind: 1, wordCount: 0)
    }
    public func validateMnemonic(_ mnemonic: String, wordCount: UInt32) throws -> CitizenWalletInputValidation {
        return try Core.validateWalletInput(mnemonic, kind: 2, wordCount: wordCount)
    }
    public func wordSuggestions(_ prefix: String) throws -> [String] { return try Core.walletWordSuggestions(prefix) }

    public func prepareCreation(wordCount: UInt32, password: String = "") throws -> CitizenSDKOperation<CitizenSDKPreparedWallet> {
        let core=self.core

        return try resourceOperation {
        try withWalletInputs(mnemonic: "", password: password) { _, password in
            try ((password).withUnsafeBytes { bytes in
            var view = citizensdk_bytes_view_t()
            view.data = bytes.bindMemory(to: UInt8.self).baseAddress
            view.len = UInt64(bytes.count)
            return try core.begin(accept: { citizensdk_prepare_wallet_creation(core.handle, (wordCount), view, $0) }, decode: { result in
                let prepared = try Read.preparedWallet(result)
                core.routerLock.lock(); core.preparedHandles.insert(prepared); core.routerLock.unlock()
                return prepared
            })
        }).map { [self, core] handle in
                let resource = CitizenSDKPreparedWallet(core: core, handle: handle) { [weak self] value in
                    guard let self else { return }
                    self.stateLock.lock(); defer { self.stateLock.unlock() }
                    self.preparedWallets.removeValue(forKey: ObjectIdentifier(value))
                }
                self.stateLock.lock()
                let accepting = !self.closed && !self.resourcesClosing
                if accepting { self.preparedWallets[ObjectIdentifier(resource)] = resource }
                self.stateLock.unlock()
                guard accepting else { try resource.release(); throw CitizenSDKError(.cancelled, "SDK is closed") }
                return resource
            }
        }
        }
    }

    public func importWallet(mnemonic: String, password: String = "") throws -> CitizenSDKOperation<CitizenWalletProfile> {
        let core=self.core

        return try withWalletInputs(mnemonic: mnemonic, password: password) { mnemonic, password in
            try (core.withSensitiveViews((mnemonic), (password)) { mnemonicView, passwordView in
            try core.begin(accept: { citizensdk_import_wallet(core.handle, mnemonicView, passwordView, $0) },
                      decode: Read.profile)
        }).map {
                guard let value = $0 else { throw CitizenSDKError(.integrity, "wallet import returned no profile") }
                return value
            }
        }
    }

    public func addAccounts(mnemonic: String, password: String = "", indices: [UInt32], derivation: CitizenAccountDerivation = .automatic) throws -> CitizenSDKOperation<CitizenWalletProfile> {
        let core=self.core

        let indices = try InputLimits.additionalIndices(indices)
        return try withWalletInputs(mnemonic: mnemonic, password: password) { mnemonic, password in
            try (core.withSensitiveViews((mnemonic), (password)) { mnemonicView, passwordView in
            try (indices).withUnsafeBufferPointer { values in
                try core.begin(accept: {
                    citizensdk_add_wallet_accounts_with_algorithm(core.handle, mnemonicView, passwordView,
                                                   values.baseAddress, UInt32(values.count), derivation.rawValue, $0)
                }, decode: { result in
                    guard let profile = try Read.profile(result) else {
                        throw CitizenSDKError(.integrity, "add accounts returned no profile")
                    }
                    return profile
                })
            }
        })
        }
    }

    /// 下一编号由Core同一次身份校验和提交决定，宿主不能先读max+1再提交。 / The next number is decided by Core's identity checksum submission, and the host cannot read max+1 before submitting.
    public func addNextAccount(mnemonic: String, password: String = "", derivation: CitizenAccountDerivation = .automatic) throws -> CitizenSDKOperation<CitizenWalletProfile> {
        let core=self.core

        return try withWalletInputs(mnemonic: mnemonic, password: password) { mnemonic, password in
            try (core.withSensitiveViews((mnemonic), (password)) { mnemonicView, passwordView in
            try core.begin(accept: { citizensdk_add_next_wallet_account_with_algorithm(core.handle, mnemonicView, passwordView, derivation.rawValue, $0) }, decode: { result in
                guard let profile = try Read.profile(result) else { throw CitizenSDKError(.integrity, "add next account returned no profile") }
                return profile
            })
        })
        }
    }

    private func withWalletInputs<T>(mnemonic: String, password: String,
        _ body: (SensitiveBytes, SensitiveBytes) throws -> T) throws -> T {
        func buffer(_ value: String) throws -> SensitiveBytes {
            guard value.utf8.count <= 1_024 else { throw CitizenSDKError(.invalidArgument, "wallet input exceeds 1024 bytes") }
            var copy = Data(value.utf8)
            defer { copy.resetBytes(in: 0..<copy.count) }
            return SensitiveBytes(data: copy)
        }
        let phrase = try buffer(mnemonic)
        defer { phrase.clear() }
        let password = try buffer(password)
        defer { password.clear() }
        return try body(phrase, password)
    }

    private func releasePreparedResources() throws {
        stateLock.lock()
        let owned = Array(preparedWallets.values)
        let reviews = Array(qrReviews.values)
        let transports = Array(qrTransports.values)
        let inspections = Array(walletInspections.values)
        stateLock.unlock()
        try owned.forEach { try $0.release() }
        try reviews.forEach { try $0.release() }
        transports.forEach { $0.close() }
        try inspections.forEach { try $0.release() }
    }

    /// 接纳至资源登记之间持有短生命周期票据；不是UI窗口所有权，不禁止同实例其它资源。 / Hold a short lifecycle bill between the acceptance and resource registration; it is not the ownership of the UI window, and other resources of the same instance are not prohibited.
    private func resourceOperation<T: Sendable>(_ create: () throws -> CitizenSDKOperation<T>) throws -> CitizenSDKOperation<T> {
        try requireResourceAdmission()
        let ticket = try CloseGate.shared.reserve(self)
        do {
            let operation = try create()
            operation.observe { [self] _ in CloseGate.shared.finish(self, token: ticket) }
            return operation
        } catch {
            CloseGate.shared.finish(self, token: ticket)
            throw error
        }
    }

    public func parseForPurpose(_ text: String, purpose: CitizenQRScanPurpose) throws -> CitizenQRScanResult {
        let core=self.core

        return try CitizenQRScanResult(document: core.qrParse(text), purpose: purpose)
    }

    public func openCapture(purpose: CitizenQRScanPurpose, listener: CitizenSDKQrCapture.Listener) async throws -> CitizenSDKQrCapture {
        let resource = try createCapture(purpose: purpose, listener: listener)
        do { try await resource.start(); return resource }
        catch { try? await resource.close(); throw error }
    }

    private func createCapture(purpose: CitizenQRScanPurpose, listener: CitizenSDKQrCapture.Listener) throws -> CitizenSDKQrCapture {
        let core=self.core

        try requireResourceAdmission()
        let ticket = try CloseGate.shared.reserve(self)
        defer { CloseGate.shared.finish(self, token: ticket) }
        try (core.callLock.withLock {
            try core.requireOpen()
            guard core.selectedModules.contains(.qr) else {
                throw CitizenSDKError(.unsupported, "CitizenSDK QR module is not enabled")
            }
        })
        let resource = CitizenSDKQrCapture(core: core, purpose: purpose, listener: listener) { [weak self] value in
            guard let self else { return }
            self.stateLock.lock(); defer { self.stateLock.unlock() }
            self.qrCaptures.removeValue(forKey: ObjectIdentifier(value))
        }
        stateLock.lock()
        let accepting = !closed && !resourcesClosing
        if accepting { qrCaptures[ObjectIdentifier(resource)] = resource }
        stateLock.unlock()
        guard accepting else { resource.requestClose(); throw CitizenSDKError(.cancelled, "SDK is closing resources") }
        return resource
    }
    private func ownedCaptures() -> [CitizenSDKQrCapture] {
        stateLock.lock(); defer { stateLock.unlock() }
        return Array(qrCaptures.values)
    }

    private func requireResourceAdmission() throws {
        stateLock.lock(); defer { stateLock.unlock() }
        guard !closed && !resourcesClosing else { throw CitizenSDKError(.cancelled, "SDK is closing resources") }
    }

    internal func requestResourceClose() {
        stateLock.lock()
        resourcesClosing = true
        let keys = Array(privateKeys.values), captures = Array(qrCaptures.values)
        stateLock.unlock()
        keys.forEach { $0.requestClose() }
        captures.forEach { $0.requestClose() }
    }

    private func receive(_ event: CitizenSDKEvent) {
        stateLock.lock()
        if case let .lifecycleChanged(_, lifecycle) = event { lifecycleValue = lifecycle }
        let handler = eventHandler
        stateLock.unlock()
        if case .walletChanged = event { ownedPrivateKeys().forEach { $0.requestClose() } }
        handler?(event)
    }
    public func sign(accountID: Data, message: Data) throws -> CitizenSDKOperation<CitizenSignature> {
        let core=self.core

var account = try core.cAccount((InputLimits.accountID(accountID)))
        return try (withUnsafePointer(to: &account) { pointer in
            try core.withView((InputLimits.signingPayload(message))) { view in
                try core.begin(accept: { citizensdk_sign_wallet_payload(core.handle, pointer, view, $0) }, decode: Read.signature)
            }
        })
    }

    public func beginSigning(_ intent: CitizenSigningIntent) throws -> CitizenSDKOperation<CitizenSigningOutcome> {
        let core=self.core

var account = try core.cAccount((intent).accountID)
        return try (withUnsafePointer(to: &account) { accountPointer in
            try Core.withViews([(intent).payload, (intent).domain]) { views in
                try core.begin(accept: {
                    citizensdk_begin_signing(
                        core.handle, accountPointer, views[0], (intent).transform.rawValue,
                        views[1], (intent).externalSignerTransport?.rawValue ?? 0,
                        (intent).opaqueAction, (intent).ttlSeconds, $0)
                }, decode: Read.signingOutcome)
            }
        })
    }

    public func consumeExternalSignature(sessionID: String,
                                         response: String) throws -> CitizenSDKOperation<CitizenSigningOutcome> {
        let core=self.core

        try Self.validateExternal(sessionID: sessionID, response: response)
        return try (Core.withViews([Data((sessionID).utf8), Data((response).utf8)]) { views in
            try core.begin(accept: {
                citizensdk_consume_external_signature(core.handle, views[0], views[1], $0)
            }, decode: Read.signingOutcome)
        })
    }

    public func cancelSigning(sessionID: String) throws -> Bool {
        let core=self.core

        guard (1...128).contains(sessionID.utf8.count) else {
            throw CitizenSDKError(.invalidArgument, "external signing sessionID is invalid")
        }
        return try (core.callLock.withLock {
            try core.requireOpen()
            var cancelled: UInt8 = 0
            try core.withView(Data((sessionID).utf8)) { view in
                try Checks.requireOK(
                    citizensdk_cancel_signing_session(core.handle, view, &cancelled),
                    "Signing session cancellation failed")
            }
            guard cancelled <= 1 else {
                throw CitizenSDKError(.integrity, "Core returned invalid signing cancellation state")
            }
            return cancelled == 1
        })
    }

    internal static func validateExternal(sessionID: String, response: String) throws {
        guard (1...128).contains(sessionID.utf8.count),
              (1...65_536).contains(response.utf8.count) else {
            throw CitizenSDKError(.invalidArgument, "external signing response is invalid")
        }
    }

    public static func verify(accountID: Data, signature: Data, message: Data) throws -> Bool {
        return try Core.verify(accountID: InputLimits.accountID(accountID),
                                    signature: signature,
                                    message: InputLimits.signingPayload(message))
    }
    public static func encodePayload(_ payload: CitizenSigningPayload) throws -> Data {
        return try Core.encodePayload(kind: payload.kind, fieldsJSON: payload.fieldsJSON, payload: payload.payloadBytes)
    }

}

/// 本地签名始终经核心账户归属检查与设备金库授权；公开验签不创建钱包或访问金库。 / The local signature has always been authorized by the core account attribution check and the device vault; the public signature verification does not create a wallet or access the vault.


/** 原关闭预约状态机的非UI部分：允许多个资源接纳票据，部分teardown失败保持只准关闭重试。 / The non-UI part of the original closed appointment status machine: multiple resources are allowed to accept bills, and some teardown failures are only allowed to close and try again. */
internal final class CloseGate: @unchecked Sendable {
    enum Status { case open, owned, closing, closed }
    struct CloseReservation: Equatable, Sendable {
        let token: UUID
        let retryCommitted: Bool
    }
    enum CloseOrigin { case explicit, supervised }
    private enum State { case open(Set<UUID>), closing(CloseReservation?), closed }
    static let shared = CloseGate()
    private let lock = NSLock()
    private var states: [ObjectIdentifier: State] = [:]

    func registerOpen(_ sdk: AnyObject) {
        lock.lock(); defer { lock.unlock() }
        precondition(states[ObjectIdentifier(sdk)] == nil)
        states[ObjectIdentifier(sdk)] = .open([])
    }
    func reserve(_ sdk: AnyObject) throws -> UUID {
        lock.lock(); defer { lock.unlock() }
        let key = ObjectIdentifier(sdk)
        guard case var .open(tickets) = states[key] else {
            if case .closing = states[key] { throw CitizenSDKError(.busy, "SDK is closing") }
            throw CitizenSDKError(.invalidState, "SDK is closed or unregistered")
        }
        let token = UUID(); tickets.insert(token); states[key] = .open(tickets)
        return token
    }
    func finish(_ sdk: AnyObject, token: UUID) {
        lock.lock(); defer { lock.unlock() }
        let key = ObjectIdentifier(sdk)
        if case var .open(tickets) = states[key] { tickets.remove(token); states[key] = .open(tickets) }
    }
    func beginClose(_ sdk: AnyObject, origin: CloseOrigin = .explicit) throws -> CloseReservation? {
        lock.lock(); defer { lock.unlock() }
        let key = ObjectIdentifier(sdk)
        switch states[key] {
        case let .open(tickets):
            guard tickets.isEmpty else { throw CitizenSDKError(.busy, "resource admission has not settled") }
            let reservation = CloseReservation(token: UUID(), retryCommitted: origin == .supervised)
            states[key] = .closing(reservation)
            return reservation
        case .closing(nil):
            let reservation = CloseReservation(token: UUID(), retryCommitted: true)
            states[key] = .closing(reservation)
            return reservation
        case .closing: throw CitizenSDKError(.busy, "another close attempt is active")
        case .closed: return nil
        case nil: throw CitizenSDKError(.invalidState, "SDK is not registered")
        }
    }
    @discardableResult
    func failClose(_ sdk: AnyObject, reservation: CloseReservation, teardownStarted: Bool) -> Bool {
        lock.lock(); defer { lock.unlock() }
        let key = ObjectIdentifier(sdk)
        guard case let .closing(current?) = states[key], current == reservation else { return false }
        states[key] = teardownStarted || reservation.retryCommitted ? .closing(nil) : .open([])
        return teardownStarted && !reservation.retryCommitted
    }
    func commitClosed(_ sdk: AnyObject, reservation: CloseReservation?) {
        lock.lock(); defer { lock.unlock() }
        let key = ObjectIdentifier(sdk)
        if case .closed = states[key] { return }
        guard let reservation, case let .closing(current?) = states[key], current == reservation else {
            preconditionFailure("close reservation changed before Core destruction")
        }
        states[key] = .closed
    }
    func forget(_ sdk: AnyObject) { lock.lock(); states.removeValue(forKey: ObjectIdentifier(sdk)); lock.unlock() }
    func status(_ sdk: AnyObject) -> Status? {
        lock.lock(); defer { lock.unlock() }
        switch states[ObjectIdentifier(sdk)] {
        case let .open(tickets): return tickets.isEmpty ? .open : .owned
        case .closing: return .closing
        case .closed: return .closed
        case nil: return nil
        }
    }
}
// 归并同功能Apple SDK声明与实现，保持原接口、访问边界和资源生命周期。 / The declaration and implementation of Apple SDK with the same function, maintaining the original interface, access boundary and resource lifecycle.

// 通过Apple系统金库和LAContext执行硬件机密操作并管理授权取消。 / Perform hardware-secret operations and manage authorization cancellations through Apple's system vault and LAContext.

import LocalAuthentication
import Security

internal enum VaultAvailability: UInt32 {
    case available = 1
    case noStrongUserAuthentication = 2
    case unsupported = 3
    case unavailable = 4
}

/// 持有一项已受理的异步金库借用，直到首次终态完成。C ABI 保证 Rust 输出内存在该回调前始终有效；将原始指针和非 Sendable 完成对象放在受锁保护的 unchecked 所有者内，防止 Dispatch 队列分别独立捕获它们。
/// Owns one accepted asynchronous vault borrow until its first terminal
/// completion. The C ABI guarantees the Rust output allocation remains valid
/// until that callback. Keeping the raw pointer and non-Sendable completion
/// inside this lock-protected unchecked owner prevents them from being captured
/// independently by a Dispatch queue.
internal final class AcceptedVaultOperation: @unchecked Sendable {
    private let lock = NSLock()
    private let output: UnsafeMutableRawBufferPointer
    private let releasePending: () -> Void
    private let completion: (CitizenSDKErrorCode) -> Void
    private var finished = false

    init(output: UnsafeMutableRawBufferPointer,
         releasePending: @escaping () -> Void,
         completion: @escaping (CitizenSDKErrorCode) -> Void) {
        self.output = output
        self.releasePending = releasePending
        self.completion = completion
    }

    func copyDEK(_ bytes: UnsafeRawBufferPointer) throws {
        guard bytes.count == 32, let source = bytes.baseAddress,
              output.count == 32, let destination = output.baseAddress else {
            throw CitizenSDKError(.integrity, "vault DEK copy length is invalid")
        }
        destination.copyMemory(from: source, byteCount: 32)
    }

    func finish(_ code: CitizenSDKErrorCode) {
        lock.lock()
        guard !finished else { lock.unlock(); return }
        finished = true
        lock.unlock()
        if code != .ok { output.initializeMemory(as: UInt8.self, repeating: 0) }
        releasePending()
        completion(code)
    }
}

/// Secure Enclave 中按代际限定的 KEK 服务。 / Secure Enclave generation-scoped KEK service.
///
/// 安全隔区绝不执行 sr25519 签名，也不接收助记词、mini-secret、私钥或账户子秘密。它只封装或解封一个随机 32 字节 DEK，而经过认证的秘密信封始终归 Rust 拥有。
/// The enclave never signs sr25519 and never receives a mnemonic, mini-secret,
/// private key, or account child secret. It only wraps/unwraps one random
/// 32-byte DEK whose authenticated secret envelope remains owned by Rust.
internal final class Vault: @unchecked Sendable {
    struct Prompt: Sendable {
        let addAccounts: String
        let authorize: String
        let cancel: String?
    }

    static let defaultPrompt = Prompt(
        addAccounts: "Verify your identity to add these accounts.",
        authorize: "Verify your identity to authorize this wallet operation.", cancel: nil
    )
    private static let dekBytes = 32
    private let secureStore: Database
    private let applicationID: String
    private let namespace:String
    private let queue = DispatchQueue(label: "org.citizen.sdk.apple-vault", qos: .userInitiated)
    private let operationLock = NSLock()
    private var pendingAuthentications: Set<UInt64> = []
    private var prompt: Prompt

    func setPrompt(_ value: Prompt) {
        operationLock.lock(); defer { operationLock.unlock() }
        prompt = value
    }

    private func promptSnapshot() -> Prompt {
        operationLock.lock(); defer { operationLock.unlock() }
        return prompt
    }
    private var authenticationContexts: [UInt64: LAContext] = [:]
    private var cancelledAuthentications: Set<UInt64> = []

    /// 必须同时匹配实际 unwrap 与该 LAContext，不能用任意系统认证作为本视图的豁免。 / The actual unwrap must be matched with the LAContext at the same time, and arbitrary system authentication cannot be used as an exemption for this view.
    func isAuthenticationActive(_ operationID: UInt64) -> Bool {
        operationLock.lock(); defer { operationLock.unlock() }
        return authenticationContexts[operationID] != nil && !cancelledAuthentications.contains(operationID)
    }

    func cancelAuthentication(_ operationID: UInt64) {
        operationLock.lock()
        cancelledAuthentications.insert(operationID)
        let context = authenticationContexts[operationID]
        operationLock.unlock()
        // 仅撤销本次设备认证；不提前结束 accepted，也不释放 Rust 的借用输出。 / Only cancel this device authentication; do not end accepted in advance, and do not release the borrowing output of Rust.
        context?.invalidate()
    }
    func releasePrivateKeyAuthentication(_ operationID: UInt64) {
        operationLock.lock(); defer { operationLock.unlock() }
        cancelledAuthentications.remove(operationID)
    }

    init(secureStore: Database, applicationID: String,namespace:String, prompt: Prompt = Vault.defaultPrompt) throws {
        self.namespace=namespace
        self.prompt = prompt
        self.applicationID = try RecordKey.applicationID(applicationID)
        self.secureStore = secureStore
    }

    func availability() -> VaultAvailability {
        guard ApplePlatform.supportsSecureEnclave else { return .unsupported }
        var error: Unmanaged<CFError>?
        guard SecAccessControlCreateWithFlags(
            nil,
            kSecAttrAccessibleWhenUnlockedThisDeviceOnly,
            [.privateKeyUsage, .biometryCurrentSet],
            &error
        ) != nil else { return .unavailable }
        let context = LAContext()
        context.touchIDAuthenticationAllowableReuseDuration = 0
        var evaluationError: NSError?
        if context.canEvaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, error: &evaluationError) {
            return .available
        }
        switch LAError.Code(rawValue: evaluationError?.code ?? -1) {
        case .biometryNotEnrolled, .biometryLockout: return .noStrongUserAuthentication
        case .biometryNotAvailable: return .unsupported
        default: return .unavailable
        }
    }

    func ensureWalletKEK(walletIndex: UInt32, generation: Data, provisioningOperationID: Data) throws {
        try secureStore.withVaultLock {
            try ensureWalletKEKLocked(walletIndex: walletIndex, generation: generation,
                                      provisioningOperationID: provisioningOperationID)
        }
    }

    private func ensureWalletKEKLocked(walletIndex: UInt32, generation: Data,
                                       provisioningOperationID: Data) throws {
        try Checks.require(walletIndex == 0, "only wallet index 0 is supported")
        try Checks.require(generation.count == 16 && provisioningOperationID.count == 16,
                                     "wallet KEK identity is malformed")
        guard try secureStore.ensureGeneration(walletIndex: walletIndex, generation: generation,
                                               operationID: provisioningOperationID) else {
            throw CitizenSDKError(.keyInvalidated, "wallet generation is retired or owned by another provisioning operation")
        }
        if let key = try copyPrivateKey(walletIndex: walletIndex, generation: generation,
                                        context: nil, allowInteraction: false) {
            try requireSecureEnclaveKey(key)
            return
        }
        guard availability() == .available else {
            throw CitizenSDKError(.authenticationRequired, "Secure Enclave strong biometric protection is unavailable")
        }
        try createPrivateKey(walletIndex: walletIndex, generation: generation)
    }


    /// 只枚举属性，不读取钥或触发授权；未知SDK别名/系统错误不能被解释为没有钥。 / Only enumerate attributes, do not read keys or trigger authorization; unknown SDK alias/system errors cannot be interpreted as no key.
    func hasAnyWalletKey(walletIndex: UInt32) throws -> Bool {
        try secureStore.withVaultLock {
            var known: [Data: UInt32] = [:]
            for (index, generation) in try secureStore.vaultGenerations() {
                let tag = try RecordKey.keychainTag(namespace:namespace,applicationID: applicationID, walletIndex: index, generation: generation)
                guard known.updateValue(index, forKey: tag) == nil else {
                    throw CitizenSDKError(.integrity, "金库别名重复")
                }
            }
            let context = LAContext()
            context.interactionNotAllowed = true
            let query: [CFString: Any] = [
                kSecClass: kSecClassKey,
                kSecAttrKeyClass: kSecAttrKeyClassPrivate,
                kSecAttrSynchronizable: kSecAttrSynchronizableAny,
                kSecReturnAttributes: true,
                kSecMatchLimit: NSNumber(value: 65537),
                kSecUseAuthenticationContext: context,
            ]
            var result: CFTypeRef?
            let status = SecItemCopyMatching(query as CFDictionary, &result)
            if status == errSecItemNotFound { return false }
            guard status == errSecSuccess else { throw mapStatus(status, fallback: "金库存在性枚举失败") }
            guard let values = result as? [[String: Any]], values.count <= 65536 else {
                throw CitizenSDKError(.integrity, "金库枚举结果边界无效")
            }
            let tags = values.compactMap { $0[kSecAttrApplicationTag as String] as? Data }
            return try Self.walletKeyPresent(namespace:namespace,walletIndex: walletIndex, known: known, tags: tags)
        }
    }

    /// 与生产枚举共用归属判断，有限测试只替换系统返回的非秘密属性。 / Sharing attribution judgment with production enumeration, limited tests only replace the non-secret attributes returned by the system.
    static func walletKeyPresent(namespace:String,walletIndex: UInt32, known: [Data: UInt32], tags: [Data]) throws -> Bool {
        guard tags.count <= 65536 else { throw CitizenSDKError(.integrity, "金库枚举结果超限") }
        let prefix = RecordKey.prefix(namespace)
        for tag in tags where tag.starts(with: prefix) {
            guard let index = known[tag] else { throw CitizenSDKError(.integrity, "存在无法归属的SDK物理钥") }
            if index == walletIndex { return true }
        }
        return false
    }

    func hasWalletKEK(walletIndex: UInt32, generation: Data) throws -> Bool {
        try secureStore.withVaultLock {
            guard try secureStore.isGenerationActive(walletIndex: walletIndex, generation: generation) else { return false }
            guard let key = try copyPrivateKey(walletIndex: walletIndex, generation: generation,
                                               context: nil, allowInteraction: false) else { return false }
            try requireSecureEnclaveKey(key)
            return true
        }
    }

    /// 直接从Rust拥有的借用的DEK视图进行加密。 / Encrypts directly from the exact Rust-owned borrowed DEK view.
    func wrapDEK(walletIndex: UInt32, generation: Data, provisioningOperationID: Data,
                 plaintext: UnsafeRawBufferPointer) throws -> Data {
        try Checks.require(plaintext.count == Self.dekBytes && plaintext.baseAddress != nil,
                                     "DEK must be an exact Rust-owned 32-byte view")
        return try secureStore.withVaultLock {
            // 追加只使用原钥；创建所有权由独立初始化步骤验证，封装绝不重新创建钥。 / Only the original key is used for addition; the creation ownership is verified by independent initialization steps, and the encapsulation will never recreate the key.
            try Checks.require(walletIndex == 0 && generation.count == 16 &&
                                         provisioningOperationID.count == 16, "wallet KEK identity is malformed")
            guard try secureStore.isGenerationActive(walletIndex: walletIndex, generation: generation) else {
                throw CitizenSDKError(.keyInvalidated, "wallet generation is not active")
            }
            guard let privateKey = try copyPrivateKey(walletIndex: walletIndex, generation: generation,
                                                      context: nil, allowInteraction: false),
                  let publicKey = SecKeyCopyPublicKey(privateKey) else {
                throw CitizenSDKError(.keyInvalidated, "wallet KEK is unavailable")
            }
            try requireSecureEnclaveKey(privateKey)
            let algorithm = SecKeyAlgorithm.eciesEncryptionCofactorX963SHA256AESGCM
            guard SecKeyIsAlgorithmSupported(publicKey, .encrypt, algorithm) else {
                throw CitizenSDKError(.unsupported, "Secure Enclave ECIES wrapping is unavailable")
            }
            let borrowed = Data(bytesNoCopy: UnsafeMutableRawPointer(mutating: plaintext.baseAddress!),
                                count: plaintext.count, deallocator: .none) as CFData
            var failure: Unmanaged<CFError>?
            guard let wrapped = SecKeyCreateEncryptedData(publicKey, algorithm, borrowed, &failure) else {
                throw mapSecurityError(failure?.takeRetainedValue(), fallback: "wallet DEK wrapping failed")
            }
            return wrapped as Data
        }
    }

    /// 一次整批追加仅执行系统生物认证，不解封既有账户，也不保留成功状态。 / Only carry out system biological authentication for a whole batch of addition, do not unblock existing accounts, and do not keep the successful status.
    func authorizeAddAccounts(operationID: UInt64, walletIndex: UInt32, generation: Data,
                              provisioningOperationID: Data,
                              completion: @escaping (CitizenSDKErrorCode) -> Void) throws {
        try Checks.require(operationID != 0 && generation.count == 16 &&
            provisioningOperationID.count == 16 && provisioningOperationID.contains(where: { $0 != 0 }),
            "追加认证身份无效")
        guard try hasWalletKEK(walletIndex: walletIndex, generation: generation) else {
            throw CitizenSDKError(.keyInvalidated, "wallet KEK is unavailable")
        }
        let context = LAContext()
        context.touchIDAuthenticationAllowableReuseDuration = 0
        context.localizedFallbackTitle = ""
        let copy = promptSnapshot()
        context.localizedCancelTitle = copy.cancel
        operationLock.lock()
        guard pendingAuthentications.insert(operationID).inserted else {
            operationLock.unlock()
            throw CitizenSDKError(.conflict, "duplicate vault operation identity")
        }
        operationLock.unlock()
        let accepted = AcceptedVaultOperation(
            output: UnsafeMutableRawBufferPointer(start: nil, count: 0),
            releasePending: { [self] in
                self.operationLock.lock()
                self.pendingAuthentications.remove(operationID)
                self.operationLock.unlock()
                context.invalidate()
            }, completion: completion)
        context.evaluatePolicy(.deviceOwnerAuthenticationWithBiometrics,
                               localizedReason: copy.addAccounts) { [self, accepted] success, failure in
            guard success else {
                let code = (failure as? LAError)?.code
                accepted.finish(code == .userCancel || code == .appCancel || code == .systemCancel
                    ? .authenticationCancelled : .authenticationRequired)
                return
            }
            do {
                guard try self.hasWalletKEK(walletIndex: walletIndex, generation: generation) else {
                    accepted.finish(.keyInvalidated); return
                }
                accepted.finish(.ok)
            } catch let failure as CitizenSDKError { accepted.finish(failure.code) }
            catch { accepted.finish(.internalFailure) }
        }
    }

    /// Authenticates once and copies the DEK straight into Rust-owned output.
    /// The temporary CFData returned by Security.framework is released in the

    func unwrapDEK(operationID: UInt64, walletIndex: UInt32, generation: Data,
                   wrapped: Data, output: UnsafeMutableRawBufferPointer,
                   completion: @escaping (CitizenSDKErrorCode) -> Void) throws {
        try Checks.require(output.count == Self.dekBytes && output.baseAddress != nil,
                                     "DEK output must be an exact Rust-owned 32-byte view")
        operationLock.lock()
        guard pendingAuthentications.insert(operationID).inserted else {
            operationLock.unlock()
            throw CitizenSDKError(.conflict, "duplicate vault operation identity")
        }
        operationLock.unlock()

        let accepted = AcceptedVaultOperation(
            output: output,
            releasePending: { [self] in
            self.operationLock.lock()
            _ = self.pendingAuthentications.remove(operationID)
            self.authenticationContexts.removeValue(forKey: operationID)
            self.operationLock.unlock()
            },
            completion: completion
        )

        TransferDiagnostics.event("apple_vault_enqueued", "host_operation_id=\(operationID)")
        queue.async { [self, accepted] in
            TransferDiagnostics.event("apple_vault_dequeued", "host_operation_id=\(operationID)")
            autoreleasepool {
                do {
                    guard try TransferDiagnostics.measure("apple_vault_kek_check", "host_operation_id=\(operationID)", {
                        try self.hasWalletKEK(walletIndex: walletIndex, generation: generation)
                    }) else {
                        throw CitizenSDKError(.keyInvalidated, "wallet KEK is unavailable")
                    }
                    let context = TransferDiagnostics.measure("apple_la_context", "host_operation_id=\(operationID)") {
                        let context = LAContext()
                        let copy = promptSnapshot()
                        context.localizedReason = copy.authorize
                        context.localizedCancelTitle = copy.cancel
                        context.touchIDAuthenticationAllowableReuseDuration = 0
                        return context
                    }
                    self.operationLock.lock()
                    let cancelled = self.cancelledAuthentications.contains(operationID)
                    if !cancelled { self.authenticationContexts[operationID] = context }
                    self.operationLock.unlock()
                    guard !cancelled else { throw CitizenSDKError(.authenticationCancelled, "private key authentication was cancelled") }
                    guard let key = try TransferDiagnostics.measure("apple_vault_key_lookup", "host_operation_id=\(operationID)", {
                        try self.copyPrivateKey(walletIndex: walletIndex, generation: generation,
                                                context: context, allowInteraction: true)
                    }) else {
                        throw CitizenSDKError(.keyInvalidated, "wallet KEK is unavailable")
                    }
                    let algorithm = SecKeyAlgorithm.eciesEncryptionCofactorX963SHA256AESGCM
                    guard SecKeyIsAlgorithmSupported(key, .decrypt, algorithm) else {
                        throw CitizenSDKError(.unsupported, "Secure Enclave ECIES unwrapping is unavailable")
                    }
                    let decrypted = try TransferDiagnostics.measure("apple_vault_decrypt", "host_operation_id=\(operationID)") {
                        var failure: Unmanaged<CFError>?
                        guard let value = SecKeyCreateDecryptedData(key, algorithm, wrapped as CFData, &failure) else {
                            throw self.mapSecurityError(failure?.takeRetainedValue(), fallback: "wallet DEK unwrapping failed")
                        }
                        return value
                    }
                    // 此不可变 CFData 由 Security.framework 持有，直到外层 autoreleasepool 排空，无法可靠地原地清零。避免桥接成 Swift Data 或触发 COW 副本，并立即将其 32 字节移入 Rust 输出。
                    // Security.framework owns this immutable CFData until the
                    // surrounding autoreleasepool drains; it cannot be
                    // reliably zeroed in place. Avoid a bridged Swift Data/COW
                    // copy and move its 32 bytes immediately into Rust output.
                    let count = CFDataGetLength(decrypted)
                    guard count == Self.dekBytes, let bytes = CFDataGetBytePtr(decrypted) else {
                        throw CitizenSDKError(.integrity, "unwrapped DEK length is invalid")
                    }
                    try accepted.copyDEK(UnsafeRawBufferPointer(start: bytes, count: count))
                    accepted.finish(.ok)
                } catch let failure as CitizenSDKError {
                    accepted.finish(failure.code)
                } catch {
                    accepted.finish(.internalFailure)
                }
            }
        }
    }

    func retireWalletKEK(walletIndex: UInt32, generation: Data, cleanupOperationID: Data) throws {
        try Checks.require(generation.count == 16 && cleanupOperationID.count == 16,
                                     "wallet KEK retirement identity is malformed")
        // 持久墓碑是不可逆提交点；崩溃或迟到的 ensure 都不能复活此代际。
        // The durable tombstone is the irreversible commit point. A crash or
        // late ensure can never resurrect this generation.
        try secureStore.withVaultLock {
            try secureStore.retireGeneration(walletIndex: walletIndex, generation: generation,
                                             operationID: cleanupOperationID)
            let tag = try RecordKey.keychainTag(namespace:namespace,applicationID: applicationID, walletIndex: walletIndex, generation: generation)
            let status = SecItemDelete(keyQuery(tag: tag, context: nil, allowInteraction: false) as CFDictionary)
            guard status == errSecSuccess || status == errSecItemNotFound else {
                throw CitizenSDKError(.storage, "retired wallet KEK could not be removed from Keychain")
            }
        }
    }

    private func createPrivateKey(walletIndex: UInt32, generation: Data) throws {
        let tag = try RecordKey.keychainTag(namespace:namespace,applicationID: applicationID, walletIndex: walletIndex, generation: generation)
        var accessError: Unmanaged<CFError>?
        guard let access = SecAccessControlCreateWithFlags(
            nil,
            kSecAttrAccessibleWhenUnlockedThisDeviceOnly,
            [.privateKeyUsage, .biometryCurrentSet],
            &accessError
        ) else {
            throw mapSecurityError(accessError?.takeRetainedValue(), fallback: "wallet KEK access control failed")
        }
        let attributes: [CFString: Any] = [
            kSecAttrKeyType: kSecAttrKeyTypeECSECPrimeRandom,
            kSecAttrKeySizeInBits: 256,
            kSecAttrTokenID: kSecAttrTokenIDSecureEnclave,
            kSecPrivateKeyAttrs: [
                kSecAttrIsPermanent: true,
                kSecAttrApplicationTag: tag,
                kSecAttrAccessControl: access,
                kSecAttrSynchronizable: false,
            ],
        ]
        var failure: Unmanaged<CFError>?
        guard let key = SecKeyCreateRandomKey(attributes as CFDictionary, &failure) else {
            throw mapSecurityError(failure?.takeRetainedValue(), fallback: "Secure Enclave wallet KEK creation failed")
        }
        try requireSecureEnclaveKey(key)
    }

    private func copyPrivateKey(walletIndex: UInt32, generation: Data, context: LAContext?,
                                allowInteraction: Bool) throws -> SecKey? {
        let tag = try RecordKey.keychainTag(namespace:namespace,applicationID: applicationID, walletIndex: walletIndex, generation: generation)
        var query = keyQuery(tag: tag, context: context, allowInteraction: allowInteraction)
        query[kSecReturnRef] = true
        query[kSecMatchLimit] = kSecMatchLimitOne
        var result: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &result)
        if status == errSecItemNotFound { return nil }
        guard status == errSecSuccess, let key = result as! SecKey? else {
            throw mapStatus(status, fallback: "wallet KEK lookup failed")
        }
        return key
    }

    private func keyQuery(tag: Data, context: LAContext?, allowInteraction: Bool) -> [CFString: Any] {
        var query: [CFString: Any] = [
            kSecClass: kSecClassKey,
            kSecAttrKeyType: kSecAttrKeyTypeECSECPrimeRandom,
            kSecAttrApplicationTag: tag,
            kSecAttrSynchronizable: false,
        ]
        let authentication = context ?? LAContext()
        authentication.interactionNotAllowed = !allowInteraction
        authentication.touchIDAuthenticationAllowableReuseDuration = 0
        query[kSecUseAuthenticationContext] = authentication
        return query
    }

    private func requireSecureEnclaveKey(_ key: SecKey) throws {
        guard let attributes = SecKeyCopyAttributes(key) as? [CFString: Any],
              attributes[kSecAttrTokenID] as? String == (kSecAttrTokenIDSecureEnclave as String) else {
            throw CitizenSDKError(.unavailable, "wallet KEK is not Secure Enclave backed")
        }
    }

    private func mapSecurityError(_ error: CFError?, fallback: String) -> CitizenSDKError {
        guard let error else { return CitizenSDKError(.internalFailure, fallback) }
        return mapStatus(OSStatus(CFErrorGetCode(error)), fallback: fallback)
    }

    private func mapStatus(_ status: OSStatus, fallback: String) -> CitizenSDKError {
        switch status {
        case errSecUserCanceled: return CitizenSDKError(.authenticationCancelled, fallback)
        case errSecAuthFailed, errSecInteractionNotAllowed: return CitizenSDKError(.authenticationRequired, fallback)
        case errSecItemNotFound: return CitizenSDKError(.keyInvalidated, fallback)
        case errSecNotAvailable, errSecUnimplemented: return CitizenSDKError(.unavailable, fallback)
        default: return CitizenSDKError(.internalFailure, fallback)
        }
    }
}

// 以宿主Bundle身份和钱包代际构造隔离的金库记录标识。 / The vault record identification separated by the host Bundle identity and the wallet generational construction.

import CryptoKit

internal enum RecordKey {
    static func prefix(_ namespace:String)->Data {Data((namespace.isEmpty ? "citizensdk_wallet_":"citizensdk_"+namespace+"_wallet_").utf8)}
    /// 采用宿主 Bundle ID 原值，拒绝缺失、路径分隔符和空段；不以 SDK 标识代替宿主。 / Use the original value of the host Bundle ID to reject missing, path separators and empty segments; do not replace the host with SDK identification.
    static func applicationID(_ value: String?) throws -> String {
        guard let value, (3...253).contains(value.utf8.count),
              value.range(of: "^[A-Za-z0-9-]+(\\.[A-Za-z0-9-]+)+$", options: .regularExpression) == value.startIndex..<value.endIndex else {
            throw CitizenSDKError(.invalidArgument, "host application_id must be an explicit Bundle identifier")
        }
        return value
    }



    static func keychainTag(namespace:String,applicationID: String, walletIndex: UInt32, generation: Data) throws -> Data {
        let applicationID = try self.applicationID(applicationID)
        try Checks.require(generation.count == 16,"vault generation must contain 16 bytes")
        let identity = "\(applicationID):v1:\(walletIndex):\(generation.hex)"
        let digest = SHA256.hash(data: Data(identity.utf8))
        // 产品标识保持 citizensdk；摘要同时绑定宿主和钱包代际，避免同用户不同 App 选中同一 KEK。 / The product logo maintains citizensdk; the summary binds the host and the wallet generation at the same time to avoid selecting the same KEK for different apps from the user.
        return prefix(namespace)+Data(Data(digest).hex.utf8)
    }
}

internal extension Data {
    var hex: String { map { String(format: "%02x", $0) }.joined() }
}
