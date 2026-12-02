// 归并同功能SDK测试，保留原XCTest类、断言与生命周期。 / The SDK test is the same function, and the original XCTest class, assertions and lifecycle are retained.

// 验证Apple公开接口、受控资源投影及私钥查看授权边界。 / Verify Apple's public interface, controlled resource projection and private key to view the authorization boundary.

import Foundation
import XCTest
@testable import CitizenSDK

final class ApiTests: XCTestCase {
    func testQrProjectionPreservesEveryReviewFieldAndRejectsMalformedCoreData() throws {
        // 合成公开投影只测试 UI 文本完整性，不是链元数据或受保护签名向量。 / Synthetic public projection only tests the integrity of UI text, not chain metadata or protected signature vectors.
        let account = "0x" + String(repeating: "11", count: 32)
        let arguments = "destination: 中文\\u0000\\n\namount: 123"
        let fields: [String: Any] = [
            "kind": 1, "canonical_text": "{}", "scan_purpose_mask": 66, "request_id": "test-public-request", "expires_at": 123,
            "action": 1024, "algorithm_hint": 0, "signer_account_id": account, "review_payload": "0x0400",
            "pallet_name": "Balances", "call_name": "transfer", "call_arguments": arguments,
            "genesis_hash": account, "spec_version": 7, "transaction_version": 8,
            "era": "mortal(period=64,phase=1,birth=1)", "nonce": "9", "tip": "10", "block_hash": account,
        ]
        let json = String(decoding: try JSONSerialization.data(withJSONObject: fields, options: [.sortedKeys]), as: UTF8.self)
        let document = try CitizenQRDocument(coreJSON: json)
        XCTAssertEqual(document.kind, 1)
        XCTAssertEqual(document.algorithmHint, 0)
        let projection = try QrProjection.decode(json)
        XCTAssertEqual(projection.pallet_name, "Balances")
        XCTAssertEqual(projection.call_name, "transfer")
        XCTAssertEqual(projection.call_arguments, arguments)
        XCTAssertEqual(projection.era, "mortal(period=64,phase=1,birth=1)")
        XCTAssertEqual(projection.nonce, "9"); XCTAssertEqual(projection.tip, "10")
        for invalid in ["{}", "[]", String(repeating: "x", count: 65_537),
                        json.replacingOccurrences(of: "\"expires_at\":123", with: "\"expires_at\":9223372036854775808"),
                        json.replacingOccurrences(of: "\"algorithm_hint\":0,", with: ""),
                        json.replacingOccurrences(of: "\"algorithm_hint\":0", with: "\"algorithm_hint\":3")] {
            XCTAssertThrowsError(try CitizenQRDocument(coreJSON: invalid)) {
                XCTAssertEqual(($0 as? CitizenSDKError)?.code, .integrity)
            }
        }
    }

    func testPrivateAuthorizationDoesNotTreatRegistrationAsActualDeviceAuthentication() throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at:directory) }
        let host = try Host(root: directory, applicationID: "org.citizen.sdk.tests", modules: .wallet, network: CitizenSdk.prepareNetwork(countryCode:"CN",modules:.wallet))
        XCTAssertFalse(host.isAuthenticationActive(19))
        XCTAssertEqual(host.registerPrivateKeyAuthentication(19), 0)
        XCTAssertEqual(host.registerPrivateKeyAuthentication(19), CitizenSDKErrorCode.integrity.rawValue)
        // 尚无 LAContext，不能因为登记了 ID 就获得焦点豁免或探测/打开金库。 / There is no LAContext yet, and you can't get a focus exemption or detect/open the vault just because you have registered the ID.
        XCTAssertFalse(host.isAuthenticationActive(19))
        XCTAssertFalse(host.isAuthenticationActive(20))
        host.cancelAuthentication(19)
        XCTAssertFalse(host.isAuthenticationActive(19))
        host.releasePrivateKeyAuthentication(19)
        XCTAssertFalse(host.isAuthenticationActive(19))
    }

    func testBatchBalanceInputKeepsEmptyDuplicatesAndOrder() throws {
        let first = Data(repeating: 1, count: 32)
        let second = Data(repeating: 2, count: 32)
        XCTAssertEqual(try InputLimits.balanceAccountIDs([]), [])
        XCTAssertEqual(try InputLimits.balanceAccountIDs([second, first, second]), [second, first, second])
        XCTAssertEqual(try InputLimits.balanceAccountIDs(Array(repeating: first, count: 1_990)).count, 1_990)
        XCTAssertThrowsError(try InputLimits.balanceAccountIDs(Array(repeating: first, count: 1_991)))
        XCTAssertThrowsError(try InputLimits.balanceAccountIDs([Data(repeating: 0, count: 31)]))
    }

    func testBatchBalanceProjectionRejectsPartialReorderedOrMixedBlockResults() throws {
        let first = Data(repeating: 1, count: 32)
        let second = Data(repeating: 2, count: 32)
        let finalized = try CitizenBlockRef(hash: Data(repeating: 3, count: 32), number: 7, finality: .finalized)
        let next = try CitizenBlockRef(hash: Data(repeating: 4, count: 32), number: 8, finality: .finalized)
        let best = try CitizenBlockRef(hash: finalized.hash, number: finalized.number, finality: .best)
        func balance(_ account: Data, _ block: CitizenBlockRef) throws -> CitizenAccountBalance {
            CitizenAccountBalance(block: block, accountID: account, freeFen: try CitizenU128("7"),
                                  reservedFen: try CitizenU128("3"), totalFen: try CitizenU128("10"))
        }
        let a = try balance(first, finalized)
        let b = try balance(second, finalized)
        XCTAssertEqual(try Read.validateBalances([], accountIDs: []), [])
        XCTAssertEqual(try Read.validateBalances([b, a, b], accountIDs: [second, first, second]), [b, a, b])
        for values in [[a], [b, a], [a, try balance(second, next)], [a, try balance(second, best)]] {
            XCTAssertThrowsError(try Read.validateBalances(values, accountIDs: [first, second])) {
                XCTAssertEqual(($0 as? CitizenSDKError)?.code, .integrity)
            }
        }
    }

    func testModulesKeepWalletAndSigningIndependent() {
        XCTAssertEqual(CitizenSDKModules.wallet.rawValue, 1)
        XCTAssertEqual(CitizenSDKModules.signing.rawValue, 2)
        XCTAssertEqual(CitizenSDKModules.chain.rawValue, 4)
        XCTAssertEqual(CitizenSDKModules.transactions.rawValue, 8)
        XCTAssertEqual(CitizenSDKModules.history.rawValue, 16)
        XCTAssertEqual(CitizenSDKModules.qr.rawValue, 32)
        XCTAssertEqual(CitizenSDKModules.full.rawValue, 63)
        XCTAssertFalse(CitizenSDKModules.wallet.contains(.signing))
        XCTAssertFalse(CitizenSDKModules.signing.contains(.wallet))
    }

    func testReadOnlyDiagnosticsAreNotSigningAccountsAndKeepOriginalFacts() {
        let id = Data(repeating: 1, count: 32)
        let diagnostic = CitizenWalletDiagnostic(walletIndex: 0, walletName: "异常", accountID: id,
            cc58Address: nil, diagnosticReason: 3, signMode: .hot,
            cleanupTargets: CitizenWalletCleanupTargets(accountIDs: [id, Data(repeating: 2, count: 32)], deleteWalletWideKey: true))
        let state = CitizenWalletState(revision: 7, hotProfile: nil, accounts: [], initializationState: 1,
            cleanupPending: false, activeWalletIndex: 0, diagnostics: [diagnostic])
        XCTAssertNil(state.defaultAccount); XCTAssertNil(state.hotProfile)
        XCTAssertEqual(state.diagnostics.first?.cleanupTargets?.accountIDs.count, 2)
        XCTAssertEqual(state.diagnostics.first?.signMode, .hot)
        XCTAssertNil(state.diagnostics.first?.cc58Address)
    }

    func testHostProjectsOnlySelectedResourceGroupsWithoutOpeningStores() throws {
        let combinations: [CitizenSDKModules] = [.wallet, .signing, .chain, [.chain, .history], .full]
        for modules in combinations {
            let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
            defer { try? FileManager.default.removeItem(at:directory) }
            let host = try Host(root: directory, applicationID: "org.citizen.sdk.tests", modules: modules, network: CitizenSdk.prepareNetwork(countryCode:"CN",modules:modules))
            host.withStores { pointer in
                let services = pointer.pointee
                XCTAssertEqual(services.public_store != nil,modules.contains(.chain))
                XCTAssertEqual(services.secure_store != nil, modules.usesSecrets)
                XCTAssertEqual(services.secret_vault != nil, modules.usesSecrets)

            }
        }
    }

    func testCoreRejectsInvalidModuleCombinationsBeforeHostCreation() {
        for raw: UInt32 in [0, 64, 8, 16, UInt32.max] {
            XCTAssertThrowsError(try Core.validateModules(CitizenSDKModules(rawValue: raw)))
        }
    }

    func testStandaloneVerifyRejectsMalformedPublicInputsWithoutOpeningSdk() {
        XCTAssertThrowsError(try CitizenSdk.verify(accountID: Data(repeating: 0, count: 31),
                                                       signature: Data(repeating: 0, count: 64), message: Data()))
        XCTAssertThrowsError(try CitizenSdk.verify(accountID: Data(repeating: 0, count: 32),
                                                       signature: Data(repeating: 0, count: 63), message: Data()))
    }

    func testU128CanonicalBoundary() throws {
        XCTAssertEqual(try CitizenU128("0").decimal, "0")
        XCTAssertEqual(
            try CitizenU128("340282366920938463463374607431768211455").decimal,
            "340282366920938463463374607431768211455"
        )
        XCTAssertThrowsError(try CitizenU128("01"))
        XCTAssertThrowsError(try CitizenU128("340282366920938463463374607431768211456"))
    }

    func testBlockIdentityRequiresExactlyThirtyTwoBytes() throws {
        XCTAssertNoThrow(try CitizenBlockRef(hash: Data(repeating: 1, count: 32),
                                              number: 7, finality: .finalized))
        XCTAssertThrowsError(try CitizenBlockRef(hash: Data(repeating: 1, count: 31),
                                                 number: 7, finality: .finalized))
    }

    func testCapabilityVocabularyRemainsComplete() {
        XCTAssertEqual(CitizenCapabilityName.allCases.map(\.rawValue), (1...10).map(UInt32.init))
        XCTAssertEqual(CitizenSDKErrorCode.allCases.map(\.rawValue), (0...22).map(Int32.init))
    }
}

// 调用真实Core和图像桥接，验证Apple原生资源及关闭边界。 / Call real Core and image bridging to verify Apple native resources and close boundaries.


final class AbiTests: XCTestCase {
    func testDefaultWalletCompositionReadsTheSameRustStoreAfterReopen() async throws {
        let directory=FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString,isDirectory:true)
        try FileManager.default.createDirectory(at:directory,withIntermediateDirectories:true)
        defer { try? FileManager.default.removeItem(at:directory) }
        for _ in 0..<2 {
            var step="open"
            do {
            let native=try Core.open(network:try CitizenSdk.prepareNetwork(countryCode:"CN",modules:.wallet),storageRoot:directory,applicationID:"org.example.rust-store",modules:.wallet)
            step="walletState"
            let state=try await native.walletState().value()
            XCTAssertEqual(state.revision,0);XCTAssertNil(state.hotProfile);XCTAssertTrue(state.accounts.isEmpty)
            XCTAssertTrue(FileManager.default.fileExists(atPath:directory.appendingPathComponent("secure/secure-state.sqlite3").path))
            step="close"
            var closed=false
            for _ in 0..<500 {
                do {try native.close();closed=true;break}
                catch let error as CitizenSDKError where error.code == .busy {try await Task.sleep(nanoseconds:10_000_000)}
            }
            if !closed {try native.close()}
            } catch {XCTFail("\(step): \(error)");return}
        }
    }

    /// 真Core/ZXing桥接资源反复打开和关闭；性能数据只记录，不设机器特定门槛。 / True Core/ZXing bridge resources are repeatedly turned on and off; performance data is only recorded, and no machine-specific threshold is set.
    func testRepeatedQrBridgeBaseline() async throws {
        let performance = ProcessInfo.processInfo.environment["CITIZENSDK_PERFORMANCE"] == "true"
        let rounds = performance ? 20 : 2
        var opens: [UInt64] = [], closes: [UInt64] = [], encodes: [UInt64] = [], decodes: [UInt64] = []
        for _ in 0..<rounds {
            var now = DispatchTime.now().uptimeNanoseconds
            let sdk = try CitizenSdk.open(modules: .qr)
            opens.append(DispatchTime.now().uptimeNanoseconds - now)
            do {
                let text = try sdk.qrEncodeAccountID(Data(repeating: 7, count: 32))
                for scale: UInt32 in [2, 4, 8] {
                    now = DispatchTime.now().uptimeNanoseconds
                    let image = try sdk.qrEncode(text, scale: scale)
                    encodes.append(DispatchTime.now().uptimeNanoseconds - now)
                    now = DispatchTime.now().uptimeNanoseconds
                    XCTAssertEqual(try sdk.qrDecodeLuminance(image.luminance, width: image.width, height: image.height, rowStride: image.width).canonicalText, text)
                    decodes.append(DispatchTime.now().uptimeNanoseconds - now)
                }
            } catch { try? await closeAfterCallbacks(sdk); throw error }
            now = DispatchTime.now().uptimeNanoseconds; try await closeAfterCallbacks(sdk)
            closes.append(DispatchTime.now().uptimeNanoseconds - now)
            try sdk.close()
            XCTAssertThrowsError(try sdk.qrParse("closed"))
        }
        if performance {
            for (name, samples) in [("open", opens), ("close", closes), ("encode_mixed_scale", encodes), ("decode_mixed_scale", decodes)] {
                let sorted = samples.sorted(), n = samples.count
                print("sdk-baseline apple_bridge operation=\(name) rounds=\(n) p50_ns=\(sorted[(n * 50 + 99) / 100 - 1]) p95_ns=\(sorted[(n * 95 + 99) / 100 - 1]) max_ns=\(sorted[n-1])")
            }
        }
    }

    /// 只重试原BUSY门禁，等待真实回调退出；其它错误和五秒上限保持失败。 / Only retry the original BUSY access control and wait for the real callback to exit; other errors and the five-second upper limit remain failed.
    private func closeAfterCallbacks(_ sdk: CitizenSdk) async throws {
        for _ in 0..<500 {
            do { try sdk.close(); return }
            catch let error as CitizenSDKError where error.code == .busy {
                try await Task.sleep(nanoseconds: 10_000_000)
            }
        }
        try sdk.close()
    }

    func testOperationIdentitiesAreCanonicalDecimalAndNeverWrap() throws {
        let identities = OperationIdentifiers()
        XCTAssertEqual(try identities.allocate(), "1")
        XCTAssertEqual(try identities.allocate(), "2")
        let exhausted = OperationIdentifiers(next: UInt64.max)
        XCTAssertEqual(try exhausted.allocate(), String(UInt64.max))
        XCTAssertThrowsError(try exhausted.allocate())
        XCTAssertThrowsError(try exhausted.allocate())
    }

    func testQrTransportRoundTripAndOwnerCloseKeepTheSameResource() throws {
        let sdk = try CitizenSdk.open(modules: .qr)
        defer { try? sdk.close() }
        let text = String(repeating: "Public QR AbCd0123 ", count: 300)
        let encoder = try sdk.qrEncoder(text)
        let decoder = try sdk.qrDecoder()
        defer { encoder.close(); decoder.close() }
        XCTAssertGreaterThan(encoder.profile.fragmentBytes, 0)
        var restored: String?
        for _ in 0..<200 {
            let frame = try encoder.next()
            let received = try decoder.next(frame.text)
            if received.complete { restored = received.text; break }
        }
        XCTAssertEqual(restored, text)
        XCTAssertNoThrow(try sdk.resetQrScan())
        encoder.close()
        encoder.close()
        XCTAssertThrowsError(try encoder.next()) {
            XCTAssertEqual(($0 as? CitizenSDKError)?.code, .cancelled)
        }
        let owned = try sdk.qrEncoder("Public QR owner")
        try sdk.close()
        XCTAssertThrowsError(try owned.next()) {
            XCTAssertEqual(($0 as? CitizenSDKError)?.code, .cancelled)
        }
    }

    func testLongSignRequestKeepsBusinessLimitInsteadOfSingleImageLimit() throws {
        let sdk = try CitizenSdk.open(modules: .qr)
        defer { try? sdk.close() }
        let text = try sdk.qrCreateSignRequest(action: 1024,
            signerAccountID: Data(repeating: 0x11, count: 32), reviewPayload: Data(repeating: 0, count: 1920))
        XCTAssertGreaterThan(text.utf8.count, 2331)
        guard case .signRequest(_, _, _, _, let payload) = try sdk.qrParse(text).content else {
            return XCTFail("超过单图容量的合法载荷必须保持签名请求码型")
        }
        XCTAssertEqual(payload, "0x" + String(repeating: "00", count: 1920))
        let larger = try sdk.qrCreateSignRequest(action: 1024,
            signerAccountID: Data(repeating: 0x11, count: 32), reviewPayload: Data(repeating: 0, count: 1921))
        guard case .signRequest(_, _, _, _, let largerPayload) = try sdk.qrParse(larger).content else {
            return XCTFail("1921字节合法载荷不能被旧单图容量限制拒绝")
        }
        XCTAssertEqual(largerPayload, "0x" + String(repeating: "00", count: 1921))
        // 公共协议整条消息上限为2MiB；载荷本身超出该值必然无法组成合法消息。
        XCTAssertThrowsError(try sdk.qrCreateSignRequest(action: 1024,
            signerAccountID: Data(repeating: 0x11, count: 32), reviewPayload: Data(repeating: 0, count: 2 * 1024 * 1024 + 1)))
    }

    func testQrOnlyRoundTripRequiresNoWalletVaultOrChain() throws {
        let sdk = try CitizenSdk.open(modules: .qr)
        defer { try? sdk.close() }
        let account = Data(repeating: 7, count: 32)
        let text = try sdk.qrEncodeAccountID(account)
        let document = try sdk.qrParse(text)
        XCTAssertEqual(document.kind, 5)
        XCTAssertEqual(document.content, .accountID("0x" + String(repeating: "07", count: 32)))
        let image = try sdk.qrEncode(text)
        XCTAssertEqual(try sdk.qrDecodeLuminance(image.luminance, width: image.width,
            height: image.height, rowStride: image.width).canonicalText, text)
        XCTAssertEqual(sdk.lifecycle, .created)
        XCTAssertThrowsError(try sdk.genesisHash()) { XCTAssertEqual(($0 as? CitizenSDKError)?.code, .unsupported) }
        let host = try Host(applicationID: "org.citizen.sdk.qr-tests", modules: .qr)
        host.withStores {
            XCTAssertNil($0.pointee.public_store)
            XCTAssertNil($0.pointee.secure_store)
            XCTAssertNil($0.pointee.secret_vault)
        }
    }

    func testClosedCaptureRejectsLateStartWithoutRequestingCamera() async throws {
        let native = try Core.open(network: nil, modules: .qr)
        let closed = expectation(description: "采集关闭通知")
        let ended = expectation(description: "采集所有权结束")
        let camera = CitizenSDKQrCapture(core: native,
            purpose: try XCTUnwrap(CitizenQRScanPurpose(rawValue: 1)),
            listener: .init(result: { _ in XCTFail("关闭后不得识别") },
                            error: { _ in XCTFail("关闭后不得请求权限") },
                            frame: { _ in XCTFail("关闭后不得交付帧") },
                            closed: { closed.fulfill() }),
            ended: { _ in ended.fulfill() })
        camera.requestClose()
        do { try await camera.start(); XCTFail("已撤销资源不能打开") }
        catch { XCTAssertEqual((error as? CitizenSDKError)?.code, .cancelled) }
        try await camera.close()
        try await camera.close()
        await fulfillment(of: [closed, ended], timeout: 2)
        XCTAssertNil(camera.preview)
        XCTAssertNil(camera.copyPixelBuffer())
        try native.close()
    }

    func testCreatedChainRejectsEmptyBatchWithNotReadyBeforeClosing() async throws {
        // 逻辑XCTest也只写本轮临时根，不使用代理进程或其它应用的默认存储目录。 / Logical XCTest also only writes the temporary root of this round, and does not use the default storage directory of proxy processes or other applications.
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: directory) }
        let sdk = try CitizenSdk.open(storageRoot: directory, applicationID: "org.citizen.sdk.tests", modules: .chain)
        XCTAssertEqual(sdk.lifecycle, .created)
        do {
            _ = try await sdk.accountBalances(accountIDs: [])
            XCTFail("Created 状态的空批量不得被平台短路为空成功")
        } catch {
            XCTAssertEqual((error as? CitizenSDKError)?.code, .notReady)
        }
        XCTAssertEqual(sdk.lifecycle, .created)
        // value 返回前已释放 Core 结果；若回调派发还未退出，只重试 BUSY，不能强制销毁。 / The Core result has been released before the value return; if the callback distribution has not been exited, only BUSY can be tried again and cannot be forcibly destroyed.
        for _ in 0..<500 {
            do {
                try sdk.close()
                XCTAssertEqual(sdk.lifecycle, .disposed)
                return
            } catch let error as CitizenSDKError where error.code == .busy {
                try await Task.sleep(nanoseconds: 10_000_000)
            }
        }
        try sdk.close()
        XCTAssertEqual(sdk.lifecycle, .disposed)
    }

    func testImportedCoreAbiStructuresAreVersioned() {
        XCTAssertGreaterThan(MemoryLayout<citizensdk_create_options_t>.size, 0)
        XCTAssertEqual(MemoryLayout<citizensdk_stores_v1_t>.size, 48)
        XCTAssertEqual(MemoryLayout<citizensdk_host_secret_vault_v1_t>.size, 80)
        XCTAssertGreaterThan(MemoryLayout<citizensdk_event_t>.size, 0)
        XCTAssertEqual(CITIZENSDK_HOST_BYTES_WRAPPED_DEK, 1)
        XCTAssertEqual(CITIZENSDK_OK, 0)
        XCTAssertEqual(CITIZENSDK_EXTERNAL_SIGNER_QR_V1, 1)
        XCTAssertEqual(CITIZENSDK_SIGNING_COMPLETED, 1)
    }

    func testHeaderExportsExactUniqueCitizenSdkSymbolsIncludingModulesAndVerify() throws {
        // 构建器将同一实际编译头逐字节装入测试Bundle；模拟器不读取宿主源码路径。 / The builder loads the same actual compilation header into the test Bundle byte; the simulator does not read the host source code path.
        let header = try XCTUnwrap(Bundle(for: AbiTests.self)
            .url(forResource: "citizensdk", withExtension: "h"))
        let source = try String(contentsOf: header, encoding: .utf8)
        // 公开数值合同使用Clang可直接导入Swift的字面量宏，不维护第二份Swift常量。 / Public numerical contracts use Clang to directly import Swift's literal macro without maintaining the second Swift constant.
        XCTAssertEqual(CITIZENSDK_RESULT_ACCOUNT_BALANCES, 18)
        let regex = try NSRegularExpression(pattern: #"\bcitizensdk_[a-z0-9_]+\s*\("#)
        let range = NSRange(source.startIndex..<source.endIndex, in: source)
        let names = Set(regex.matches(in: source, range: range).compactMap { match -> String? in
            guard let swiftRange = Range(match.range, in: source) else { return nil }
            return source[swiftRange].split(separator: "(").first.map {
                $0.trimmingCharacters(in: .whitespacesAndNewlines)
            }
        })
        let table=try XCTUnwrap(Bundle(for:Self.self).url(forResource:"abi",withExtension:"c"))
        let assertions=try String(contentsOf:table,encoding:.utf8)
        let expected=Set(assertions.components(separatedBy:"ABI_FUNCTION(").dropFirst().compactMap { part -> String? in
            let name=part.split(separator:",").first.map(String.init)?.trimmingCharacters(in:.whitespacesAndNewlines) ?? ""
            return name.hasPrefix("citizensdk_") && !name.hasPrefix("citizensdk_qr_image_") && !name.hasPrefix("citizensdk_dart_") ? name : nil
        })
        XCTAssertEqual(names,expected)
        XCTAssertEqual(names.count, 170)
        XCTAssertTrue(names.isSuperset(of: [
            "citizensdk_qr_transport_open", "citizensdk_qr_transport_step", "citizensdk_qr_transport_close", "citizensdk_qr_reset_scan",
        ]))
        XCTAssertTrue(names.isSuperset(of: [
            "citizensdk_wallet_state_get_removed_account", "citizensdk_chain_codec",
            "citizensdk_get_finalized_block_range", "citizensdk_result_get_block_range",
            "citizensdk_decode_system_events", "citizensdk_hash_extrinsic",
        ]))
        XCTAssertTrue(names.isSuperset(of: [
            "citizensdk_account_id_decode", "citizensdk_account_id_encode",
            "citizensdk_cc58_decode", "citizensdk_cc58_encode", "citizensdk_cc58_prefix",
        ]))
        XCTAssertTrue(names.isDisjoint(with: ["citizensdk_set_secret_presence_provider", "citizensdk_encrypted_secret_record_has_secret"]))
        XCTAssertTrue(names.isSuperset(of: ["citizensdk_review_qr_sign_request", "citizensdk_sign_qr_request", "citizensdk_result_copy_qr"]))
        XCTAssertFalse(names.contains("citizensdk_qr_signing_bytes"))
        XCTAssertFalse(names.contains("citizensdk_qr_create_sign_response"))
        XCTAssertTrue(names.isSuperset(of: ["citizensdk_validate_modules", "citizensdk_create", "citizensdk_verify_signature"]))
        XCTAssertTrue(names.isSuperset(of: ["citizensdk_get_genesis_hash", "citizensdk_get_finalized_account_balances",
            "citizensdk_result_get_account_balance_count", "citizensdk_result_get_account_balance_at"]))
        XCTAssertTrue(names.isSuperset(of: ["citizensdk_get_storage_keys_paged", "citizensdk_call_runtime_api"]))
    }
}

// 调用真实Core验证钱包纯输入校验、公开词表和派生序号。 / Call the real Core verification wallet pure input verification, public word list and derived serial number.


/// 真实调用Core纯校验/词表，不打开SDK窗口，也不创建或读取用户钱包。 / Real call Core pure verification/word list, do not open the SDK window, and do not create or read the user wallet.
final class InputTests: XCTestCase {
    func testOptionalPasswordAndTypedFailuresComeFromCore() throws {
        for value in ["", "六个中性汉字", "abcdef"] {
            XCTAssertEqual(try Core.validateWalletInput(value, kind: 1, wordCount: 0).reason, .valid)
        }
        for value in ["abcde", String(repeating: "a", count: 31), "abc def", "abcde\n", "abcdef🙂"] {
            XCTAssertNotEqual(try Core.validateWalletInput(value, kind: 1, wordCount: 0).reason, .valid)
        }
        XCTAssertEqual(try Core.validateWalletInput(String(repeating: "a", count: 1025), kind: 1, wordCount: 0).reason, .inputTooLong)
    }

    func testThreeWordCountsChecksumAndUnknownWordAreCoreFacts() throws {
        // BIP39公开全零熵向量，只校验，不导入或签名。 / BIP39 discloses all zero entropy vectors, only verification, no import or signature.
        for (count, checksum) in [(12, "about"), (18, "agent"), (24, "art")] {
            let phrase = (Array(repeating: "abandon", count: count - 1) + [checksum]).joined(separator: " ")
            XCTAssertEqual(try Core.validateWalletInput(phrase, kind: 2, wordCount: UInt32(count)).reason, .valid)
            XCTAssertThrowsError(try Core.validateWalletInput(phrase, kind: 2, wordCount: 15))
            XCTAssertNotEqual(try Core.validateWalletInput(phrase + " absent", kind: 2, wordCount: UInt32(count)).reason, .valid)
        }
        let bad = (Array(repeating: "abandon", count: 11) + ["notaword"]).joined(separator: " ")
        let result = try Core.validateWalletInput(bad, kind: 2, wordCount: 12)
        XCTAssertEqual(result.reason, .unknownWord); XCTAssertEqual(result.position, 11)
    }

    func testOfficialSuggestionsAreBoundedWithoutSdkEditingPolicy() throws {
        XCTAssertEqual(try Core.walletWordSuggestions(""), [])
        XCTAssertEqual(try Core.walletWordSuggestions("aban"), ["abandon"])
        let values = try Core.walletWordSuggestions("a")
        XCTAssertEqual(values.count, 6); XCTAssertTrue(values.allSatisfy { $0.hasPrefix("a") })
        XCTAssertThrowsError(try Core.walletWordSuggestions("Ab"))
        XCTAssertThrowsError(try Core.walletWordSuggestions("ab cd"))
    }

    func testExplicitIndicesAreBoundedWithoutAnAppAssignedNextIndex() {
        XCTAssertNoThrow(try InputLimits.additionalIndices([1, 1989, 1990, 19_890_604]))
        for values: [UInt32] in [[], [0], [19_890_605], [8, 19_890_605], [1, 1], Array(repeating: 1, count: 1990)] {
            XCTAssertThrowsError(try InputLimits.additionalIndices(values))
        }
    }

    func testSensitiveOwnerClearsItsActualCopyAndNeverPrintsInput() {
        let buffer = SensitiveBytes(data: Data([1, 2, 3]))
        buffer.clear(); buffer.clear()
        XCTAssertTrue(buffer.isClearedForTesting)
    }
}
