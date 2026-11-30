// 验证公开账户、模型、金额及签名结果，保留原测试注册边界。 / Verify the public account, model, amount and signature results, and keep the original test registration boundary.

// ignore_for_file: depend_on_referenced_packages

import 'dart:typed_data';

import 'package:citizen_sdk/citizen_sdk.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  group('account', _registerAccount);
  group('models', _registerModels);
}

// 验证正式Dart包入口公开稳定账户API和模型。 / Verify the official Dart package entrance public stable account API and model.

// 主包测试位于lib/test，测试依赖沿用pubspec的dev_dependencies，不进入运行依赖。 / The master packet test is located in lib/test, and the test dependency follows the dev_dependencies of pubspec, and does not enter the running dependency.



void _registerAccount() {
  TestWidgetsFlutterBinding.ensureInitialized();
  test('Hosted Package根入口公开稳定API与公开模型', () {
    expect(CitizenSdk.open, isA<Function>());
    expect(CitizenSdkModules.full, 63);
    expect(CitizenSdkModules.qr, 32);
    expect(isA<CitizenPreparedTransaction>(), isNotNull);
    expect(CitizenSdkErrorCode.values, hasLength(22));
    expect(CitizenCapabilityName.values, hasLength(10));
    expect(
      CitizenWalletSignature(accountId: '0x${'01' * 32}', bytes: Uint8List(64)),
      isA<CitizenWalletSignature>(),
    );
  });
}

// 验证公开金额、SCALE、钱包模型和签名字节的精度与所有权。 / Verify the accuracy and ownership of the public amount, SCALE, wallet model and signature byte.

// 主包测试位于lib/test，测试依赖沿用pubspec的dev_dependencies，不进入运行依赖。 / The master packet test is located in lib/test, and the test dependency follows the dev_dependencies of pubspec, and does not enter the running dependency.




void _registerModels() {
  TestWidgetsFlutterBinding.ensureInitialized();
  test('SCALE 定宽无符号整数保持 u32、u128 字节和宽度约束', () {
    final id = BigInt.from(0xffffffff);
    final max = (BigInt.one << 128) - BigInt.one;
    expect(CitizenScale.unsigned(id, 4), [255, 255, 255, 255]);
    expect(CitizenScale.unsigned(max, 16), List.filled(16, 255));
    final framed = Uint8List.fromList([0xaa, 0x34, 0x12, 0, 0, 0xbb]);
    expect(CitizenScale.readUnsigned(framed, 1, 4), BigInt.from(0x1234));
    expect(
      () => CitizenScale.readUnsigned(framed, 3, 4),
      throwsFormatException,
    );
    expect(
      () => CitizenScale.unsigned(id + BigInt.one, 4),
      throwsArgumentError,
    );
    expect(() => CitizenScale.unsigned(-BigInt.one, 16), throwsArgumentError);
  });

  test('公民链金额精确解析与展示', () {
    final fen = BigInt.parse('9007199254740993');
    expect(parseFen('90,071,992,547,409.93'), fen);
    expect(formatFen(fen), '90,071,992,547,409.93');
    expect(formatFen(-BigInt.one), '-0.01');
    expect(formatFen(BigInt.from(2700), trimZeros: true), '27');
    expect(formatFen(BigInt.from(990), trimZeros: true), '9.9');
    expect(parseFen('.5'), BigInt.from(50));
    expect(parseFen('1.'), BigInt.from(100));
    for (final input in ['', '.', '9.999', '1,2', '1e2', 'NaN']) {
      expect(parseFen(input), isNull, reason: input);
    }
    expect(parseFen((BigInt.one << 128).toString()), isNull);
  });

  test('清算费按链端基点舍入并校验乘积', () {
    expect(clearingFeeFen(BigInt.one, 1, 1), BigInt.one);
    expect(clearingFeeFen(BigInt.from(14999), 1, 1), BigInt.one);
    expect(clearingFeeFen(BigInt.from(15000), 1, 1), BigInt.two);
    expect(() => clearingFeeFen(BigInt.one, 0, 1), throwsArgumentError);
    expect(
      () => clearingFeeFen((BigInt.one << 128) - BigInt.one, 2, 1),
      throwsArgumentError,
    );
  });

  test('下一个热账户提示到顶停止且只查看实际账户', () {
    CitizenWalletProfile profile(int index) => CitizenWalletProfile(
      walletIndex: 0,
      walletName: '钱包',
      masterAccountId: _account(1),
      origin: CitizenWalletOrigin.imported,
      createdAtMillis: BigInt.one,
      activeAccountId: _account(1),
      accounts: [
        CitizenAccount(
          index: index,
          accountId: _account(1),
          cc58Address: 'synthetic',
          name: '账户',
          createdAtMillis: BigInt.one,
          isActive: true,
        ),
      ],
    );
    expect(CitizenWalletProfile.maxAccountIndex, 19890604);
    expect(profile(1990).nextAccountIndex, 1991);
    expect(profile(19890603).nextAccountIndex, 19890604);
    expect(profile(19890604).nextAccountIndex, isNull);
  });

  test('付款钱包读取不把默认账户当选择，也不把热当前账户当钱包锚点', () {
    final master = CitizenAccount(
      index: 0,
      accountId: _account(1),
      cc58Address: 'master',
      name: '账户0',
      createdAtMillis: BigInt.one,
      isActive: false,
    );
    final child = CitizenAccount(
      index: 1,
      accountId: _account(2),
      cc58Address: 'child',
      name: '账户1',
      createdAtMillis: BigInt.one,
      isActive: true,
    );
    final profile = CitizenWalletProfile(
      walletIndex: 0,
      walletName: '独立钱包',
      masterAccountId: master.accountId,
      origin: CitizenWalletOrigin.created,
      createdAtMillis: BigInt.one,
      activeAccountId: child.accountId,
      accounts: [master, child],
    );
    final rows = <CitizenWalletStateAccount>[
      CitizenWalletStateAccount(
        signMode: CitizenWalletSignMode.cold,
        walletIndex: 2,
        accountIndex: null,
        accountId: _account(3),
        cc58Address: 'cold',
        name: '冷钱包',
        createdAtMillis: BigInt.one,
        isDefault: true,
      ),
      for (final account in [master, child])
        CitizenWalletStateAccount(
          signMode: CitizenWalletSignMode.hot,
          walletIndex: 0,
          accountIndex: account.index,
          accountId: account.accountId,
          cc58Address: account.cc58Address,
          name: account.name,
          createdAtMillis: account.createdAtMillis,
          isDefault: false,
        ),
    ];
    CitizenWalletState snapshot(int? index) => CitizenWalletState(
      revision: BigInt.one,
      hotProfile: profile,
      accounts: rows,
      initializationState: CitizenWalletInitializationState.ready,
      cleanupPending: false,
      activeWalletIndex: index,
    );
    expect(snapshot(0).activeWalletAccount?.accountId, master.accountId);
    expect(snapshot(0).defaultAccount?.accountId, _account(3));
    expect(snapshot(0).hotProfile!.activeAccountId, child.accountId);
    expect(snapshot(2).activeWalletAccount?.accountId, _account(3));
    expect(snapshot(null).activeWalletAccount, isNull);
  });

  test('钱包公开模型复制列表与签名字节', () {
    final accounts = <CitizenAccount>[
      CitizenAccount(
        index: 0,
        accountId: _account(1),
        cc58Address: 'CitizenAddress',
        name: '主账户',
        createdAtMillis: BigInt.one,
        isActive: true,
      ),
    ];
    final profile = CitizenWalletProfile(
      walletIndex: 0,
      walletName: '独立钱包名',
      masterAccountId: _account(1),
      origin: CitizenWalletOrigin.created,
      createdAtMillis: BigInt.one,
      activeAccountId: _account(1),
      accounts: accounts,
    );
    accounts.clear();
    expect(profile.accounts, hasLength(1));
    expect(profile.walletName, '独立钱包名');
    expect(profile.accounts.single.name, '主账户');

    final source = Uint8List.fromList(List<int>.filled(64, 7));
    final signature = CitizenWalletSignature(
      accountId: _account(1),
      bytes: source,
    );
    source.fillRange(0, source.length, 0);
    expect(signature.bytes, everyElement(7));
  });

  test('统一钱包状态复制全局顺序并从首项派生默认账户', () {
    final accounts = <CitizenWalletStateAccount>[
      CitizenWalletStateAccount(
        signMode: CitizenWalletSignMode.cold,
        walletIndex: 1,
        accountIndex: null,
        accountId: _account(1),
        cc58Address: 'CitizenAddress',
        name: '冷账户',
        createdAtMillis: BigInt.one,
        isDefault: true,
      ),
    ];
    final state = CitizenWalletState(
      revision: BigInt.one,
      hotProfile: null,
      accounts: accounts,
      activeWalletIndex: 1,
      initializationState: CitizenWalletInitializationState.ready,
      cleanupPending: false,
    );
    accounts.clear();
    expect(state.accounts, hasLength(1));
    expect(state.activeWalletIndex, 1);
    expect(state.activeWalletAccount?.accountId, _account(1));
    expect(state.defaultAccount?.signMode, CitizenWalletSignMode.cold);
  });

  test('通用交易历史页只冻结安全execution投影', () {
    final records = <CitizenTransactionHistoryRecord>[
      CitizenTransactionHistoryRecord(
        executionId: '0x${'01' * 16}',
        sourceAccountId: _account(1),
        callDataHash: _account(2),
        transactionHash: _account(3),
        status: CitizenTransactionHistoryStatus.pending,
        block: null,
        execution: null,
        replacementHash: null,
        createdAtMillis: BigInt.one,
        updatedAtMillis: BigInt.one,
        poolRejectionReason: null,
      ),
    ];
    final history = CitizenTransactionHistoryPage(
      revision: BigInt.one,
      records: records,
      nextBeforeExecutionId: null,
    );
    records.clear();
    expect(
      history.records.single.status,
      CitizenTransactionHistoryStatus.pending,
    );
    expect(() => history.records.clear(), throwsUnsupportedError);
  });

  test('通用链字节模型复制header、body、runtime和显式状态', () {
    final block = CitizenBlockRef(
      hash: _account(3),
      number: BigInt.one,
      finality: CitizenBlockFinality.finalized,
    );
    final bytes = Uint8List.fromList(<int>[1, 2]);
    final header = CitizenBlockHeader(
      block: block,
      parentHash: _account(1),
      stateRoot: _account(2),
      extrinsicsRoot: _account(3),
      digest: bytes,
    );
    final body = CitizenBlockBody(block: block, extrinsics: <Uint8List>[bytes]);
    final runtime = CitizenRuntimeContext(
      block: block,
      specVersion: 1,
      transactionVersion: 1,
      metadata: bytes,
    );
    final state = CitizenChainState(
      formatVersion: 1,
      finalized: block,
      database: bytes,
    );
    bytes.fillRange(0, bytes.length, 0);
    expect(header.digest, <int>[1, 2]);
    expect(body.extrinsics.single, <int>[1, 2]);
    expect(runtime.metadata, <int>[1, 2]);
    expect(state.database, <int>[1, 2]);
    expect(() => body.extrinsics.single[0] = 0, throwsUnsupportedError);
  });

  test('共用冷签流程取消或异常时释放原执行，成功时仅消费一次', () async {
    final pending = CitizenTransactionExternalSigningPending(
      executionId: '0x${'01' * 16}',
      sourceAccountId: Uint8List(32),
      callDataHash: Uint8List(32),
      qrRequest: 'public-qr-fixture',
      expiresAt: DateTime.utc(2030),
    );
    final completed = CitizenTransactionExecutionCompleted(
      executionId: pending.executionId,
      sourceAccountId: pending.sourceAccountId,
      callDataHash: pending.callDataHash,
      transactionHash: Uint8List(32),
      resolution: CitizenTransactionResolution.poolRejected,
      execution: null,
      poolRejectionReason: '测试拒绝',
      replacementHash: null,
    );
    final cancelled = <String>[];
    final consumed = <(String, String)>[];
    Future<CitizenTransactionExecutionCompleted?> finish(
      Future<String?> Function(CitizenTransactionExternalSigningPending)
      request,
    ) => completeCitizenTransaction(
      pending,
      requestResponse: request,
      consumeResponse: (id, response) async {
        consumed.add((id, response));
        return completed;
      },
      cancelExecution: (id) async => cancelled.add(id),
    );

    expect(await finish((_) async => null), isNull);
    final failure = StateError('扫码页面退出');
    await expectLater(
      finish((_) async => throw failure),
      throwsA(same(failure)),
    );
    expect(
      await finish((value) async {
        expect(value, same(pending));
        return 'response';
      }),
      same(completed),
    );
    expect(cancelled, [pending.executionId, pending.executionId]);
    expect(consumed, [(pending.executionId, 'response')]);

    final cleanup = StateError('取消执行失败');
    final originalStack = StackTrace.fromString('原操作堆栈');
    var attempts = 0;
    Future<void> cancel(String id) async {
      expect(id, pending.executionId);
      attempts++;
      throw cleanup;
    }

    for (final stage in ['扫描', '消费']) {
      final original = StateError('$stage失败');
      try {
        await completeCitizenTransaction(
          pending,
          requestResponse: (_) async {
            if (stage == '扫描') {
              Error.throwWithStackTrace(original, originalStack);
            }
            return 'response';
          },
          consumeResponse: (_, _) async =>
              Error.throwWithStackTrace(original, originalStack),
          cancelExecution: cancel,
        );
        fail('冷签错误必须抛回');
      } catch (error, stack) {
        expect(error, same(original));
        expect(stack.toString(), originalStack.toString());
      }
    }
    await expectLater(
      completeCitizenTransaction(
        pending,
        requestResponse: (_) async => null,
        consumeResponse: (_, _) async => fail('取消后不能消费'),
        cancelExecution: cancel,
      ),
      throwsA(same(cleanup)),
    );
    expect(attempts, 3);
  });

  test('通用交易准备与执行模型复制并冻结所有公开字节', () {
    final source = Uint8List.fromList(List<int>.filled(32, 1));
    final callHash = Uint8List.fromList(List<int>.filled(32, 2));
    final transactionHash = Uint8List.fromList(List<int>.filled(32, 3));
    final replacementHash = Uint8List.fromList(List<int>.filled(32, 4));
    final prepared = CitizenPreparedTransaction(
      preparationId: '0x${'01' * 16}',
      sourceAccountId: source,
      callDataHash: callHash,
      bestBlock: CitizenBlockRef(
        hash: _account(5),
        number: BigInt.one,
        finality: CitizenBlockFinality.best,
      ),
      runtimeSpecNumber: 1,
      transactionFormatNumber: 1,
      nonce: BigInt.zero,
    );
    final completed = CitizenTransactionExecutionCompleted(
      executionId: '0x${'02' * 16}',
      sourceAccountId: source,
      callDataHash: callHash,
      transactionHash: transactionHash,
      resolution: CitizenTransactionResolution.poolRejected,
      execution: null,
      poolRejectionReason: 'usurped',
      replacementHash: replacementHash,
    );
    source.fillRange(0, source.length, 0);
    callHash.fillRange(0, callHash.length, 0);
    transactionHash.fillRange(0, transactionHash.length, 0);
    replacementHash.fillRange(0, replacementHash.length, 0);
    expect(prepared.sourceAccountId, everyElement(1));
    expect(prepared.callDataHash, everyElement(2));
    expect(completed.transactionHash, everyElement(3));
    expect(completed.replacementHash, everyElement(4));
    expect(() => prepared.sourceAccountId[0] = 9, throwsUnsupportedError);
    expect(() => completed.callDataHash[0] = 9, throwsUnsupportedError);
    expect(() => completed.transactionHash[0] = 9, throwsUnsupportedError);
    expect(() => completed.replacementHash![0] = 9, throwsUnsupportedError);
  });
}

String _account(int byte) =>
    '0x${List<String>.filled(32, byte.toRadixString(16).padLeft(2, '0')).join()}';
