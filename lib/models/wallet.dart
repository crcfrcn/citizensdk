// 定义钱包初始化、签名模式、只读诊断和输入校验等公开模型。

part of '../citizen_sdk.dart';

enum CitizenWalletOrigin { created, imported }

/// 账户由本机热钱包签名，或由独立公民钱包通过二维码完成冷签名。
enum CitizenWalletSignMode { hot, cold }

/// 真实目录的初始化事实；读取失败用异常表达，不能冒充empty。
enum CitizenWalletInitializationState { empty, ready, recovering }

/// 异常原因是只读诊断，不构成第三种签名模式。
enum CitizenWalletDiagnosticReason {
  invalidSignMode,
  invalidIdentity,
  invalidStructure,
}

/// 来自Core同一精确目标校验的公开关联，不是执行权限，不含秘密引用。
final class CitizenWalletCleanupTargets {
  CitizenWalletCleanupTargets({
    required List<String> accountIds,
    required this.deleteWalletWideKey,
  }) : accountIds = List<String>.unmodifiable(accountIds);
  final List<String> accountIds;
  final bool deleteWalletWideKey;
}

final class CitizenWalletDiagnostic {
  const CitizenWalletDiagnostic({
    required this.walletIndex,
    required this.walletName,
    required this.accountId,
    required this.cc58Address,
    required this.diagnosticReason,
    required this.signMode,
    required this.cleanupTargets,
  });
  final int walletIndex;
  final String walletName;
  final String accountId;
  final String? cc58Address;
  final CitizenWalletDiagnosticReason diagnosticReason;
  final CitizenWalletSignMode? signMode;
  final CitizenWalletCleanupTargets? cleanupTargets;
}

/// 同实例真实快照资源；动作由Core复核原记录，不使用宿主回传字段作为修复依据。

/// Core唯一输入校验结果；枚举值与公开C合同一致，不包含界面文案。
enum CitizenWalletInputReason {
  valid,
  inputTooLong,
  wordCount,
  unknownWord,
  checksum,
  passwordFormat,
  mnemonicFormat,
  passwordLength,
  passwordNormalization,
}

final class CitizenWalletInputValidation {
  const CitizenWalletInputValidation({required this.reason, this.position});
  final CitizenWalletInputReason reason;

  /// 仅unknownWord有零起始位置，不回显对应秘密单词。
  final int? position;
  bool get isValid => reason == CitizenWalletInputReason.valid;
}

/// SDK绑定的序号输入转换；范围、重复与钱包归属仍只由实际Core追加操作判断。
final class CitizenWalletAccountIndices {
  const CitizenWalletAccountIndices._(this.indices, this.invalidToken);
  final List<int>? indices;
  final String? invalidToken;
  static CitizenWalletAccountIndices parse(String raw) {
    final tokens = raw
        .trim()
        .split(RegExp(r'\s+'))
        .where((token) => token.isNotEmpty);
    final indices = <int>[];
    for (final token in tokens) {
      final value = int.tryParse(token);
      if (value == null) return CitizenWalletAccountIndices._(null, token);
      indices.add(value);
    }
    return CitizenWalletAccountIndices._(List<int>.unmodifiable(indices), null);
  }
}

/// 已接纳调用的关联对象；取消只转发请求，不在宿主伪造底层终态。
final class CitizenSdkOperation<T> {
  CitizenSdkOperation({
    required this.operationId,
    required this.result,
    required Future<bool> Function() cancel,
  }) : _cancel = cancel;

  final String operationId;
  final Future<T> result;
  final Future<bool> Function() _cancel;
  Future<bool> cancel() => _cancel();
}

/// SDK拥有的创建准备资源；不含窗口，也不允许直接构造Core句柄。

/// 原备份UI所需的受控UTF-8副本；显示关闭后释放，不写日志或明文持久存储。

/// 显式私钥查看资源。reveal只表示数据交付，closed才表示真实认证和回调排空。

/// 平台请求实际凭据的功能事实；宿主决定输入UI，SDK继续负责实际密钥操作。
final class CitizenCredentialChallenge {
  const CitizenCredentialChallenge({
    required this.hostOperationId,
    required this.keyPurpose,
    required this.cancelled,
    this.accountId,
  });
  final BigInt hostOperationId;
  final String keyPurpose;
  final String? accountId;

  /// SDK撤销交付时完成；宿主应关闭自己的输入交互并终结提供者Future。
  final Future<void> cancelled;
}

/// SDK派生能力支持的BIP39词数；数值直接作为原生合同，不包含界面定义。
enum CitizenWalletWordCount {
  words12(12),
  words18(18),
  words24(24);

  const CitizenWalletWordCount(this.value);

  final int value;
}

/// 一只无根热钱包的公开资料；不包含 generation、secret owner 或任何秘密。
final class CitizenWalletProfile {
  /// 本SDK热派生序号上界；冷账户目录编号和处理批次不使用此限制。
  static const int maxAccountIndex = 19890604;
  CitizenWalletProfile({
    required this.walletIndex,
    required this.walletName,
    required this.masterAccountId,
    required this.origin,
    required this.createdAtMillis,
    required this.activeAccountId,
    required List<CitizenAccount> accounts,
  }) : accounts = List<CitizenAccount>.unmodifiable(accounts);

  final int walletIndex;

  /// 钱包级本机标签；与账户0的name独立。
  final String walletName;
  final String masterAccountId;
  final CitizenWalletOrigin origin;
  final BigInt createdAtMillis;
  final String activeAccountId;
  final List<CitizenAccount> accounts;

  CitizenAccount? accountById(String accountId) {
    for (final account in accounts) {
      if (account.accountId == accountId) return account;
    }
    return null;
  }

  /// 现有账户最大序号加一的提示；各签名方式的实际下一序号由核心在操作门内分别计算。
  int? get nextAccountIndex {
    if (accounts.isEmpty) return null;
    final maximum = accounts
        .map((account) => account.index)
        .reduce((a, b) => a > b ? a : b);
    return maximum >= maxAccountIndex ? null : maximum + 1;
  }
}

/// 统一钱包目录中的一个公开账户，不包含秘密引用或设备密钥状态。
final class CitizenWalletStateAccount {
  CitizenWalletStateAccount({
    required this.signMode,
    required this.walletIndex,
    required this.accountIndex,
    required this.accountId,
    required this.cc58Address,
    required this.name,
    required this.createdAtMillis,
    required this.isDefault,
  });

  final CitizenWalletSignMode signMode;
  final int walletIndex;
  final int? accountIndex;
  final String accountId;
  final String cc58Address;
  final String name;
  final BigInt createdAtMillis;
  final bool isDefault;
}

/// 热钱包和仅公钥冷账户的一次稳定、全局有序公开快照。
final class CitizenWalletState {
  CitizenWalletState({
    required this.revision,
    this.activeWalletIndex,
    required this.hotProfile,
    required List<CitizenWalletStateAccount> accounts,
    required this.initializationState,
    required this.cleanupPending,
    List<CitizenWalletDiagnostic> diagnostics = const [],
    List<String> removedAccountIds = const [],
  }) : removedAccountIds = List.unmodifiable(removedAccountIds),
       accounts = List<CitizenWalletStateAccount>.unmodifiable(accounts),
       diagnostics = List<CitizenWalletDiagnostic>.unmodifiable(diagnostics);

  final BigInt revision;

  /// 当前付款钱包，不代表全局默认账户或热钱包内部activeAccountId。
  final int? activeWalletIndex;
  final CitizenWalletProfile? hotProfile;
  final List<CitizenWalletStateAccount> accounts;
  final CitizenWalletInitializationState initializationState;
  final bool cleanupPending;
  final List<CitizenWalletDiagnostic> diagnostics;
  final List<String> removedAccountIds;

  /// 删除前仅给宿主登记清理范围；实际提交仍由 Core 验证。
  ({List<String> accountIds, Set<int> walletIndexes, bool whole})
  deletionTargets({String? accountId, int? diagnosticIndex}) {
    if (diagnosticIndex != null) {
      final row = diagnostics.firstWhere(
        (value) => value.walletIndex == diagnosticIndex,
      );
      return (
        accountIds: row.cleanupTargets?.accountIds ?? [row.accountId],
        walletIndexes: {row.walletIndex},
        whole: row.cleanupTargets?.deleteWalletWideKey ?? false,
      );
    }
    final row = accounts.firstWhere((value) => value.accountId == accountId);
    final whole =
        row.signMode == CitizenWalletSignMode.hot && row.accountIndex == 0;
    return (
      accountIds: whole
          ? accounts
                .where((value) => value.walletIndex == row.walletIndex)
                .map((value) => value.accountId)
                .toList()
          : [row.accountId],
      walletIndexes: {row.walletIndex},
      whole: whole,
    );
  }

  bool isRemovalSettled(Set<String> ids, Set<int> walletIndexes) =>
      !cleanupPending &&
      !accounts.any((value) => ids.contains(value.accountId)) &&
      !diagnostics.any((value) => walletIndexes.contains(value.walletIndex));

  /// 只连接同一快照内的付款钱包与其账户；热钱包使用钱包锚点而非热当前账户。
  CitizenWalletStateAccount? get activeWalletAccount {
    final index = activeWalletIndex;
    if (index == null) return null;
    for (final account in accounts) {
      if (account.walletIndex == index &&
          (account.signMode == CitizenWalletSignMode.cold ||
              account.accountId == hotProfile?.masterAccountId)) {
        return account;
      }
    }
    return null;
  }

  /// 默认账户只能从全局顺序第一项读取；第 1.2 步不提供无授权写入口。
  CitizenWalletStateAccount? get defaultAccount =>
      accounts.isEmpty ? null : accounts.first;
}

/// sr25519 的公开签名结果；消息及私钥生命周期不进入该模型。
final class CitizenWalletSignature {
  CitizenWalletSignature({required this.accountId, required Uint8List bytes})
    : bytes = Uint8List.fromList(bytes) {
    if (this.bytes.length != 64 && this.bytes.length != 5261) {
      throw ArgumentError.value(this.bytes.length, 'bytes', '必须是 64 字节');
    }
  }

  final String accountId;
  final Uint8List bytes;
}

enum CitizenAccountDerivation {
  sr25519(1),
  mldsa65(2);

  const CitizenAccountDerivation(this.value);
  final int value;
}
