// 归并同功能SDK测试，保留原XCTest类、断言与生命周期。 / The SDK test is the same function, and the original XCTest class, assertions and lifecycle are retained.

// 验证Apple数据库资源的事务、文件保护和持久化边界。 / Verify transaction, file-protection, and persistence boundaries for Apple database resources.

import Foundation
import SQLite3
import XCTest
@testable import CitizenSDK

private final class DatabaseTest {
    var config: citizensdk_store_v1_t
    var value: Int64 = -1
    var job: (() -> Int32)?
    init(_ config: citizensdk_store_v1_t) { self.config=config }
    func execute(_ sql: String) -> Int32 {
        let bytes=Array(sql.utf8); var changed: UInt64=0
        return bytes.withUnsafeBufferPointer { config.execute!(config.context,citizensdk_bytes_view_t(data:$0.baseAddress,len:UInt64($0.count)),nil,0,&changed) }
    }
}
private func databaseClosureJob(_ context: UnsafeMutableRawPointer?) -> Int32 {
    guard let context else { return 1 }
    return Unmanaged<DatabaseTest>.fromOpaque(context).takeUnretainedValue().job!()
}
private func databaseTestRow(_ context: UnsafeMutableRawPointer?, _ values: UnsafePointer<citizensdk_sql_value_t>?, _ count: UInt64) -> Int32 {
    guard let context, let values, count == 1, values.pointee.kind == 1 else { return 9 }
    Unmanaged<DatabaseTest>.fromOpaque(context).takeUnretainedValue().value=values.pointee.integer; return 0
}
private func databaseTestJob(_ context: UnsafeMutableRawPointer?) -> Int32 {
    guard let context else { return 1 }
    let test=Unmanaged<DatabaseTest>.fromOpaque(context).takeUnretainedValue(), config=test.config
    guard test.execute("CREATE TABLE resource(value INTEGER)") == 0,
          config.begin!(config.context) == 0, test.execute("INSERT INTO resource VALUES(17)") == 0,
          config.end!(config.context,0) == 0 else { return 14 }
    let bytes=Array("SELECT count(*) FROM resource".utf8)
    return bytes.withUnsafeBufferPointer { config.query!(config.context,citizensdk_bytes_view_t(data:$0.baseAddress,len:UInt64($0.count)),nil,0,1,1024,databaseTestRow,context) }
}
private func unfinishedDatabaseJob(_ context: UnsafeMutableRawPointer?) -> Int32 {
    guard let context else { return 1 }
    let config=Unmanaged<DatabaseTest>.fromOpaque(context).takeUnretainedValue().config
    guard config.begin!(config.context) == 0 else { return 14 }; return 14
}
private func forbiddenDatabaseJob(_ context: UnsafeMutableRawPointer?) -> Int32 { XCTFail("退休连接不得接纳另一个job"); return 0 }
final class DatabaseTests: XCTestCase {
    func testResourceRunsOnOneConnectionAndRollsBack() {
        let directory=FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: directory) }
        let database=Database(directory:directory)
        XCTAssertFalse(FileManager.default.fileExists(atPath:directory.path))
        let test=DatabaseTest(database.config())
        XCTAssertEqual(test.config.run!(test.config.context,databaseTestJob,Unmanaged.passUnretained(test).toOpaque()),0)
        XCTAssertEqual(test.value,0)
        XCTAssertEqual(test.config.run!(test.config.context,unfinishedDatabaseJob,Unmanaged.passUnretained(test).toOpaque()),14)
        XCTAssertEqual(test.config.run!(test.config.context,forbiddenDatabaseJob,nil),14)
    }
    func testWalContentionRestoresBudgetAndPreservesTransactions() throws {
        let directory=FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at:directory) }
        let database=Database(directory:directory)
        defer { database.close() }
        let test=DatabaseTest(database.config()), config=test.config
        let context=Unmanaged.passUnretained(test).toOpaque()
        func run(_ job: @escaping () -> Int32) {
            test.job=job
            XCTAssertEqual(config.run!(config.context,databaseClosureJob,context),0)
            test.job=nil
        }
        run { XCTAssertEqual(test.execute("CREATE TABLE probe(item_value INTEGER)"),0); return 0 }
        var locker:OpaquePointer?
        XCTAssertEqual(sqlite3_open(directory.appendingPathComponent("public-state.sqlite3").path,&locker),SQLITE_OK)
        defer { sqlite3_close(locker) }
        XCTAssertEqual(sqlite3_exec(locker,"BEGIN IMMEDIATE",nil,nil,nil),SQLITE_OK)
        run {
            XCTAssertEqual(test.execute("PRAGMA busy_timeout=10"),0)
            XCTAssertEqual(config.wal!(config.context),14)
            let sql=Array("PRAGMA busy_timeout".utf8)
            XCTAssertEqual(sql.withUnsafeBufferPointer { config.query!(config.context,citizensdk_bytes_view_t(data:$0.baseAddress,len:UInt64($0.count)),nil,0,1,64,databaseTestRow,context) },0)
            XCTAssertEqual(test.value,10)
            return 0
        }
        XCTAssertEqual(sqlite3_exec(locker,"ROLLBACK",nil,nil,nil),SQLITE_OK)
        run {
            XCTAssertEqual(config.begin!(config.context),0)
            XCTAssertEqual(config.wal!(config.context),14) // 非BUSY的事务内切换失败，不隐式回滚。 / Switching within a transaction fails with a non-BUSY error, without implicit rollback.
            XCTAssertEqual(test.execute("INSERT INTO probe VALUES(7)"),0)
            XCTAssertEqual(config.end!(config.context,0),0)
            XCTAssertEqual(config.wal!(config.context),0)
            let sql=Array("SELECT count(*) FROM pragma_journal_mode WHERE journal_mode='wal'".utf8)
            XCTAssertEqual(sql.withUnsafeBufferPointer { config.query!(config.context,citizensdk_bytes_view_t(data:$0.baseAddress,len:UInt64($0.count)),nil,0,1,64,databaseTestRow,context) },0)
            XCTAssertEqual(test.value,1)
            return 0
        }
    }
    func testWalRejectsIgnoredPragmaAndRestoresTimeout() throws {
        let directory=FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at:directory) }
        let owner=try SQLite(directory:directory,fileName:"state.sqlite3",secure:false)
        defer { owner.close() }
        try owner.read { active in
            XCTAssertEqual(sqlite3_busy_timeout(active,17),SQLITE_OK)
            XCTAssertEqual(sqlite3_set_authorizer(active,{ _,action,name,_,_,_ in
                action == SQLITE_PRAGMA && name != nil && String(cString:name!) == "journal_mode" ? SQLITE_IGNORE:SQLITE_OK
            },nil),SQLITE_OK)
            XCTAssertThrowsError(try SQLite.wal(active))
            XCTAssertEqual(sqlite3_set_authorizer(active,nil,nil),SQLITE_OK)
            let setting=try SQLite.prepare(active,"PRAGMA busy_timeout")
            defer { sqlite3_finalize(setting) }
            XCTAssertEqual(sqlite3_step(setting),SQLITE_ROW)
            XCTAssertEqual(sqlite3_column_int(setting,0),17)
            XCTAssertEqual(sqlite3_step(setting),SQLITE_DONE)
            try SQLite.wal(active)
        }
    }
    func testSQLiteFailureCodesNeverMeanAbsent() throws {
        for code in [SQLITE_BUSY,SQLITE_ERROR,SQLITE_CORRUPT] { XCTAssertThrowsError(try SQLite.classifyStepCode(code)) }
        XCTAssertTrue(try SQLite.classifyStepCode(SQLITE_ROW))
        XCTAssertFalse(try SQLite.classifyStepCode(SQLITE_DONE))
    }
    func testVaultMutationLockSerializesIndependentStores() throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: directory) }
        let first = Database(directory: directory, secure: true)
        let second = Database(directory: directory, secure: true)
        defer { first.close(); second.close() }
        let entered = DispatchSemaphore(value: 0)
        let release = DispatchSemaphore(value: 0)
        let finished = DispatchSemaphore(value: 0)
        DispatchQueue.global().async {
            try? first.withVaultLock {
                entered.signal()
                _ = release.wait(timeout: .now() + 2)
            }
        }
        XCTAssertEqual(entered.wait(timeout: .now() + 2), .success)
        DispatchQueue.global().async {
            _ = try? second.withVaultLock { finished.signal() }
        }
        XCTAssertEqual(finished.wait(timeout: .now() + 0.1), .timedOut)
        release.signal()
        XCTAssertEqual(finished.wait(timeout: .now() + 2), .success)
    }

}

// 验证Apple金库密钥存在、封装、退役和系统错误的失败边界。 / Verify the failure boundary of Apple vault key existence, encapsulation, decommissioning and system errors.

import Security

final class VaultTests: XCTestCase {

    /// 缺钥与退休只返回失败；封装不能偷偷创建Keychain钥或改写代际所有者。 / Missing keys and retirement only return failure; encapsulation cannot secretly create Keychain keys or rewrite intergenerational owners.
    func testWrapRequiresExistingActiveKeyWithoutInitializingGeneration() throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        defer { try? FileManager.default.removeItem(at: directory) }
        let store = Database(directory: directory, secure: true)
        defer { store.close() }
        let vault = try Vault(secureStore: store, applicationID: "org.example.vault",namespace:"")
        let generation = Data(repeating: 61, count: 16), original = Data(repeating: 62, count: 16)
        let append = Data(repeating: 63, count: 16), dek = Data(repeating: 64, count: 32)
        func rejected() {
            XCTAssertThrowsError(try dek.withUnsafeBytes {
                try vault.wrapDEK(walletIndex: 0, generation: generation, provisioningOperationID: append, plaintext: $0)
            }) { error in
                XCTAssertEqual((error as? CitizenSDKError)?.code, .keyInvalidated)
            }
        }
        rejected()
        XCTAssertFalse(try store.isGenerationActive(walletIndex: 0, generation: generation))
        XCTAssertTrue(try store.ensureGeneration(walletIndex: 0, generation: generation, operationID: original))
        #if targetEnvironment(simulator)
        // 逻辑XCTest代理可能没有Keychain entitlement；只有系统确认此条件才跳过， / The logical XCTest agent may not have Keychain entitlement; only when the system confirms this condition will it be skipped.
        // 不能把任意internalFailure或权限失败当成物理钥不存在。 / Any internalFailure or permission failure cannot be regarded as the non-existence of the physical key.
        var reference: CFTypeRef?
        let status = SecItemCopyMatching([
            kSecClass: kSecClassKey,
            kSecAttrApplicationTag: Data(UUID().uuidString.utf8),
            kSecReturnRef: true,
            kSecMatchLimit: kSecMatchLimitOne,
        ] as CFDictionary, &reference)
        if status == errSecMissingEntitlement {
            throw XCTSkip("逻辑XCTest代理缺少Keychain entitlement；活动代际的缺物理钥分支未运行")
        }
        #endif
        rejected() // 只有活动记录，没有物理钥，仍不得补造。 / Only the activity record, without the physical key, still cannot be made up.
        XCTAssertTrue(try store.ensureGeneration(walletIndex: 0, generation: generation, operationID: original))
        XCTAssertFalse(try store.ensureGeneration(walletIndex: 0, generation: generation, operationID: append))
        try store.retireGeneration(walletIndex: 0, generation: generation, operationID: append)
        rejected()
        XCTAssertFalse(try store.isGenerationActive(walletIndex: 0, generation: generation))
    }

    /// 追加认证在缺钥时直接失败，不弹认证、不造钥；空输出完成器也只结算一次。 / Additional authentication fails directly when the key is missing, and the authentication is not bounced and the key is not created; the empty output completer is only settled once.
    func testAddAuthorizationRequiresExistingKeyAndCompletionIsSingle() throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: directory) }
        let store = Database(directory: directory, secure: true)
        defer { store.close() }
        let vault = try Vault(secureStore: store, applicationID: "org.example.vault",namespace:"")
        XCTAssertThrowsError(try vault.authorizeAddAccounts(operationID: 1, walletIndex: 0,
            generation: Data(repeating: 41, count: 16), provisioningOperationID: Data(repeating: 42, count: 16)) {
                _ in XCTFail("拒绝前不得受理完成回调")
            }) { XCTAssertEqual(($0 as? CitizenSDKError)?.code, .keyInvalidated) }
        var completions = 0
        let accepted = AcceptedVaultOperation(output: UnsafeMutableRawBufferPointer(start: nil, count: 0),
            releasePending: {}, completion: { code in
                XCTAssertEqual(code, .authenticationCancelled); completions += 1
            })
        accepted.finish(.authenticationCancelled)
        accepted.finish(.ok)
        XCTAssertEqual(completions, 1)
    }

    func testPhysicalPresenceDoesNotGuessUnknownAliasesOrOtherWallets() throws {
        // 调用生产归属判断；这里只提供系统属性的合成返回，不接触Keychain。 / Call production attribution judgment; only the synthetic return of system attributes is provided here, and Keychain is not touched.
        let first = Data("citizensdk_wallet_first".utf8), second = Data("citizensdk_wallet_second".utf8)
        let known: [Data: UInt32] = [first: 0, second: UInt32.max]
        XCTAssertFalse(try Vault.walletKeyPresent(namespace:"",walletIndex: 0, known: known, tags: []))
        XCTAssertFalse(try Vault.walletKeyPresent(namespace:"",walletIndex: 0, known: known, tags: [second]))
        XCTAssertTrue(try Vault.walletKeyPresent(namespace:"",walletIndex: UInt32.max, known: known, tags: [second]))
        XCTAssertTrue(try Vault.walletKeyPresent(namespace:"",walletIndex: 0, known: known, tags: [first]))
        XCTAssertThrowsError(try Vault.walletKeyPresent(namespace:"",walletIndex: 0, known: known,
            tags: [Data("citizensdk_wallet_unknown".utf8)]))
        XCTAssertThrowsError(try Vault.walletKeyPresent(namespace:"",walletIndex: 0, known: known,
            tags: Array(repeating: first, count: 65537)))
        XCTAssertFalse(try Vault.walletKeyPresent(namespace:"",walletIndex: 0, known: known, tags: [Data("another-product".utf8)]))
    }

    func testAcceptedOwnerCopiesExactDekThenCompletes() throws {
        let output = UnsafeMutableRawPointer.allocate(byteCount: 32, alignment: 16)
        defer { output.deallocate() }
        output.initializeMemory(as: UInt8.self, repeating: 0, count: 32)
        var releaseCount = 0
        var completionCount = 0
        let owner = AcceptedVaultOperation(
            output: UnsafeMutableRawBufferPointer(start: output, count: 32),
            releasePending: { releaseCount += 1 },
            completion: { code in
                XCTAssertEqual(code, .ok)
                completionCount += 1
            }
        )
        let input = Data((0..<32).map(UInt8.init))
        try input.withUnsafeBytes { try owner.copyDEK($0) }
        owner.finish(.ok)
        owner.finish(.internalFailure)

        XCTAssertEqual(Data(bytes: output, count: 32), input)
        XCTAssertEqual(releaseCount, 1)
        XCTAssertEqual(completionCount, 1)
    }

    func testHardwareAvailabilityProbeIsFinite() throws {
        let directory = FileManager.default.temporaryDirectory
            .appendingPathComponent(UUID().uuidString, isDirectory: true)
        defer { try? FileManager.default.removeItem(at: directory) }
        let store = Database(directory: directory, secure: true)
        defer { store.close() }
        let value = try Vault(secureStore: store, applicationID: "org.example.vault",namespace:"").availability()
        XCTAssertTrue([.available, .noStrongUserAuthentication, .unsupported, .unavailable].contains(value))
    }

    /// 模拟器只验证不可用事实；Secure Enclave创建、用户认证和设备绑定持久化 / The simulator only verifies the fact that it is not available; Secure Enclave creation, user authentication and device binding persistence
    /// 必须由签名真机宿主另行验收，当前环境不能声称具备这项覆盖。 / It must be accepted separately by the signed real machine host, and the current environment cannot claim to have this coverage.
    func testSimulatorDoesNotClaimSecureEnclaveHardware() throws {
        #if targetEnvironment(simulator)
        let directory = FileManager.default.temporaryDirectory
            .appendingPathComponent(UUID().uuidString, isDirectory: true)
        defer { try? FileManager.default.removeItem(at: directory) }
        let store = Database(directory: directory, secure: true)
        defer { store.close() }
        XCTAssertEqual(try Vault(secureStore: store, applicationID: "org.example.vault",namespace:"").availability(), .unsupported)
        #else
        throw XCTSkip("当前环境未运行签名真机Secure Enclave验收")
        #endif
    }
}

// 验证Apple宿主身份和钱包代际对应的记录键隔离。 / Verify the Apple host identity and the record key isolation corresponding to the wallet generation.


final class KeyTests: XCTestCase {
    func testKeychainIdentityUsesCitizenSdkNamespaceOnly() throws {
        let tag = try XCTUnwrap(String(data: RecordKey.keychainTag(namespace:"",
            applicationID: "org.example.first", walletIndex: 0, generation: Data(repeating: 1, count: 16)
        ), encoding: .utf8))
        XCTAssertTrue(tag.hasPrefix("citizensdk_wallet_"))
        XCTAssertFalse(tag.contains("citizenapp"))
        XCTAssertFalse(tag.contains("org.citizen.sdk"))
    }

    func testGenerationChangesKeychainIdentity() throws {
        let first = try RecordKey.keychainTag(namespace:"",applicationID: "org.example.first", walletIndex: 0,
                                                         generation: Data(repeating: 1, count: 16))
        let second = try RecordKey.keychainTag(namespace:"",applicationID: "org.example.first", walletIndex: 0,
                                                          generation: Data(repeating: 2, count: 16))
        XCTAssertNotEqual(first, second)
        XCTAssertEqual(first, try RecordKey.keychainTag(namespace:"",
            applicationID: "org.example.first", walletIndex: 0, generation: Data(repeating: 1, count: 16)
        ))
    }

    func testMalformedIdentitiesFailClosed() {
        XCTAssertThrowsError(try RecordKey.keychainTag(namespace:"",
            applicationID: "org.example.first", walletIndex: 0, generation: Data(repeating: 1, count: 15)
        ))

    }

    func testHostIdentityPartitionsBothStorageAndKeychain() throws {
        let support = URL(fileURLWithPath: "/example/Application Support", isDirectory: true)
        let first = try Host.storageRoot(applicationSupport: support, applicationID: "org.example.first")
        let second = try Host.storageRoot(applicationSupport: support, applicationID: "org.example.second")
        XCTAssertNotEqual(first, second)
        XCTAssertEqual(first.path, "/example/Application Support/org.example.first/citizensdk")
        XCTAssertEqual(first, try Host.storageRoot(applicationSupport: support, applicationID: "org.example.first"))
        let generation = Data(repeating: 1, count: 16)
        XCTAssertNotEqual(
            try RecordKey.keychainTag(namespace:"",applicationID: "org.example.first", walletIndex: 0, generation: generation),
            try RecordKey.keychainTag(namespace:"",applicationID: "org.example.second", walletIndex: 0, generation: generation)
        )
        for invalid: String? in [nil, "", "..", "org..example", "org/example", "org.example\\other", " org.example", "org.example\n"] {
            XCTAssertThrowsError(try Host.storageRoot(applicationSupport: support, applicationID: invalid))
        }
    }

    func testMissingHostIdentityRejectsBeforeCreatingStores() {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        XCTAssertFalse(FileManager.default.fileExists(atPath: root.path))
        XCTAssertThrowsError(try Host(root: root, applicationID: nil))
        XCTAssertFalse(FileManager.default.fileExists(atPath: root.path))
    }
}

// 完成闭包持有接收缓冲；等待超时也不能在后台认证仍借用时释放指针。 / Complete the closure to hold the receiving buffer; waiting for the timeout cannot release the pointer when the background authentication is still borrowed.
private final class HardwareBuffer {
    let bytes=UnsafeMutableRawBufferPointer.allocate(byteCount:32,alignment:1)
    init() { bytes.initializeMemory(as:UInt8.self,repeating:0) }
    deinit { bytes.initializeMemory(as:UInt8.self,repeating:0); bytes.deallocate() }
}

// 显式硬件组：普通宿主回归不运行，选中后缺少真实能力必须失败。 / Explicit hardware group: ordinary host regression testing does not run, and the lack of real ability after selection must fail.
final class HardwareTests: XCTestCase {
    func testSecureEnclaveWrapReopenUnwrapAndCancel() throws {
        XCTAssertEqual(ProcessInfo.processInfo.environment["CITIZENSDK_HARDWARE"],"true")
        #if targetEnvironment(simulator)
        XCTFail("硬件组禁止使用模拟器")
        #else
        let directory=FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        let application="org.citizen.sdk.test."+UUID().uuidString.lowercased()
        let generation=Data(UUID().uuidString.utf8.prefix(16)), operation=Data(repeating:31,count:16)
        defer { try? FileManager.default.removeItem(at:directory) }
        let first=Database(directory:directory,secure:true)
        let initial=try Vault(secureStore:first,applicationID:application,namespace:"")
        XCTAssertEqual(initial.availability(),.available)
        defer {
            let cleanup=Database(directory:directory,secure:true)
            defer { cleanup.close(); first.close() }
            do { try Vault(secureStore:cleanup,applicationID:application,namespace:"").retireWalletKEK(walletIndex:0,generation:generation,cleanupOperationID:Data(repeating:32,count:16)) }
            catch { XCTFail("本轮硬件钥清理失败") }
        }
        try initial.ensureWalletKEK(walletIndex:0,generation:generation,provisioningOperationID:operation)
        let plain=Data(repeating:7,count:32)
        let wrapped=try plain.withUnsafeBytes { try initial.wrapDEK(walletIndex:0,generation:generation,provisioningOperationID:operation,plaintext:$0) }
        first.close()
        let reopened=Database(directory:directory,secure:true)
        defer { reopened.close() }
        let vault=try Vault(secureStore:reopened,applicationID:application,namespace:"")
        defer { try? vault.retireWalletKEK(walletIndex:0,generation:generation,cleanupOperationID:Data(repeating:32,count:16)) }
        XCTAssertTrue(try vault.hasWalletKEK(walletIndex:0,generation:generation))
        let buffer=HardwareBuffer(), output=buffer.bytes
        let accepted=expectation(description:"真实Secure Enclave认证解封")
        accepted.assertForOverFulfill=true
        try vault.unwrapDEK(operationID:1,walletIndex:0,generation:generation,wrapped:wrapped,output:output) { [buffer] code in
            withExtendedLifetime(buffer) { XCTAssertEqual(code,.ok); accepted.fulfill() }
        }
        guard XCTWaiter.wait(for:[accepted],timeout:60) == .completed else {
            vault.cancelAuthentication(1); throw CitizenSDKError(.cancelled,"硬件认证未在期限内完成")
        }
        XCTAssertEqual(Data(output),plain)
        let cancelled=expectation(description:"取消独立认证并排空输出")
        cancelled.assertForOverFulfill=true
        try vault.unwrapDEK(operationID:2,walletIndex:0,generation:generation,wrapped:wrapped,output:output) { [buffer] code in
            withExtendedLifetime(buffer) { XCTAssertEqual(code,.authenticationCancelled); cancelled.fulfill() }
        }
        vault.cancelAuthentication(2)
        guard XCTWaiter.wait(for:[cancelled],timeout:60) == .completed else {
            vault.cancelAuthentication(2); throw CitizenSDKError(.cancelled,"取消认证未在期限内排空")
        }
        XCTAssertTrue(output.allSatisfy { $0 == 0 })
        try vault.retireWalletKEK(walletIndex:0,generation:generation,cleanupOperationID:Data(repeating:32,count:16))
        XCTAssertFalse(try vault.hasWalletKEK(walletIndex:0,generation:generation))
        #endif
    }
}
