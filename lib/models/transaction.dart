// 定义交易准备、执行、历史和准确链上结果的公开模型。 / Define the public model of transaction preparation, execution, history and accurate on-chain results.

part of '../citizen_sdk.dart';

enum CitizenTransactionResolution {
  finalizedSuccess,
  finalizedFailed,
  poolRejected,
}

/// 一个SDK拥有的非持久交易准备安全显示给应用程序。 / One SDK-owned, non-persistent transaction preparation safe to show to an application.
///
/// 不透明的本机句柄、签名消息和外在模板故意不跨越 颤动边界。 字节字段被复制，因此呼叫者无法更改与核心绑定的事实。
/// The opaque native handle, signer message and extrinsic template deliberately do not cross the
/// Flutter boundary. Byte fields are copied so callers cannot mutate the facts bound by Core.
final class CitizenPreparedTransaction {
  CitizenPreparedTransaction({
    required this.preparationId,
    required Uint8List sourceAccountId,
    required Uint8List callDataHash,
    required this.bestBlock,
    required this.runtimeSpecNumber,
    required this.transactionFormatNumber,
    required this.nonce,
  }) : sourceAccountId = Uint8List.fromList(
         sourceAccountId,
       ).asUnmodifiableView(),
       callDataHash = Uint8List.fromList(callDataHash).asUnmodifiableView();

  final String preparationId;
  final Uint8List sourceAccountId;
  final Uint8List callDataHash;
  final CitizenBlockRef bestBlock;
  final int runtimeSpecNumber;
  final int transactionFormatNumber;
  final BigInt nonce;
}

/// 消耗一个准备好的不透明交易的安全结果。 / Safe result of consuming one prepared opaque transaction.
sealed class CitizenTransactionExecution {
  CitizenTransactionExecution({
    required this.executionId,
    required Uint8List sourceAccountId,
    required Uint8List callDataHash,
  }) : sourceAccountId = sourceAccountId.asUnmodifiableView(),
       callDataHash = callDataHash.asUnmodifiableView();

  final String executionId;
  final Uint8List sourceAccountId;
  final Uint8List callDataHash;
}

final class CitizenTransactionExternalSigningPending
    extends CitizenTransactionExecution {
  CitizenTransactionExternalSigningPending({
    required super.executionId,
    required Uint8List sourceAccountId,
    required Uint8List callDataHash,
    required this.qrRequest,
    required this.expiresAt,
  }) : super(
         sourceAccountId: Uint8List.fromList(sourceAccountId),
         callDataHash: Uint8List.fromList(callDataHash),
       );

  final String qrRequest;
  final DateTime expiresAt;
}

final class CitizenTransactionExecutionCompleted
    extends CitizenTransactionExecution {
  CitizenTransactionExecutionCompleted({
    required super.executionId,
    required Uint8List sourceAccountId,
    required Uint8List callDataHash,
    required Uint8List transactionHash,
    required this.resolution,
    required this.execution,
    required this.poolRejectionReason,
    required Uint8List? replacementHash,
  }) : transactionHash = Uint8List.fromList(
         transactionHash,
       ).asUnmodifiableView(),
       replacementHash = replacementHash == null
           ? null
           : Uint8List.fromList(replacementHash).asUnmodifiableView(),
       super(
         sourceAccountId: Uint8List.fromList(sourceAccountId),
         callDataHash: Uint8List.fromList(callDataHash),
       );

  final Uint8List transactionHash;
  final CitizenTransactionResolution resolution;
  final CitizenExecution? execution;
  final String? poolRejectionReason;
  final Uint8List? replacementHash;
}

enum CitizenExecutionStatus { success, failed }

/// finalized 块中与确切 extrinsic index 对应的 Runtime 执行结论。 / The Runtime execution conclusion corresponding to the exact extrinsic index in the finalized block.
final class CitizenExecution {
  const CitizenExecution({
    required this.status,
    required this.block,
    required this.extrinsicIndex,
    required this.dispatchVariant,
    required this.palletIndex,
    required this.errorIndex,
  });

  final CitizenExecutionStatus status;
  final CitizenBlockRef block;
  final int extrinsicIndex;
  final int? dispatchVariant;
  final int? palletIndex;
  final int? errorIndex;
}

/// CitizenSDK提交的独立于产品的交易的持久状态。 / Durable status of a product-independent transaction submitted by CitizenSDK.
enum CitizenTransactionHistoryStatus {
  pending,
  inBlock,
  poolRejected,
  finalizedSuccess,
  finalizedFailed,
}

/// 一个SDK提交的不透明RuntimeCall的公共白名单投影。 / Public whitelist projection of one SDK-submitted opaque RuntimeCall.
///
/// 应用含义，如目的地、金额、备注、方向和 托盘/事件名称仍归集成应用程序所有。
/// Application meanings such as destination, amount, remark, direction and
/// pallet/event names remain owned by the integrating application.
final class CitizenTransactionHistoryRecord {
  const CitizenTransactionHistoryRecord({
    required this.executionId,
    required this.sourceAccountId,
    required this.callDataHash,
    required this.transactionHash,
    required this.status,
    required this.block,
    required this.execution,
    required this.replacementHash,
    required this.createdAtMillis,
    required this.updatedAtMillis,
    required this.poolRejectionReason,
  });

  final String executionId;
  final String sourceAccountId;
  final String callDataHash;
  final String transactionHash;
  final CitizenTransactionHistoryStatus status;
  final CitizenBlockRef? block;
  final CitizenExecution? execution;
  final String? replacementHash;
  final BigInt createdAtMillis;
  final BigInt updatedAtMillis;
  final String? poolRejectionReason;
}

/// 来自CitizenSDK本地执行存储的确定性最新第一页。 / Deterministic newest-first page from CitizenSDK's local execution store.
final class CitizenTransactionHistoryPage {
  CitizenTransactionHistoryPage({
    required this.revision,
    required List<CitizenTransactionHistoryRecord> records,
    required this.nextBeforeExecutionId,
  }) : records = List<CitizenTransactionHistoryRecord>.unmodifiable(records);

  final BigInt revision;
  final List<CitizenTransactionHistoryRecord> records;
  final String? nextBeforeExecutionId;
}

/// 已验证本金转移。备注事件与前序本金事件一对一配对，保留本金事件索引。 / The principal transfer has been verified. The note event is paired one-on-one with the previous principal event, and the principal event index is retained.
typedef CitizenTransferFact = ({
  String fromAccountId,
  String toAccountId,
  BigInt amountFen,
  String? remark,
  int eventIndex,
  int? extrinsicIndex,
  String? transactionHash,
});

/// 一次已验证的实际扣费，按付款账户及事件索引保留每条 FeePaid。 / A verified actual deduction will keep each FeePaid according to the payment account and event index.
typedef CitizenFeeFact = ({
  String accountId,
  BigInt feeFen,
  int eventIndex,
  int? extrinsicIndex,
  String? transactionHash,
  CitizenExecutionStatus? status,
});

/// finalized 区块结束阶段的铸块奖励，不属于普通交易提交。 / The casting reward at the end stage of the finalized block does not belong to the ordinary transaction submission.
typedef CitizenRewardFact = ({
  String accountId,
  String minerAccountId,
  BigInt amountFen,
  int eventIndex,
});

/// SDK 对同一 finalized 块交付的转账、实际收费和铸块奖励。 / SDK's transfer, actual charge and casting reward for the same finalized block delivery.
final class CitizenWalletBlockEvents {
  CitizenWalletBlockEvents({
    required this.block,
    required List<CitizenTransferFact> transfers,
    required List<CitizenFeeFact> fees,
    required List<CitizenRewardFact> rewards,
  }) : transfers = List.unmodifiable(transfers),
       fees = List.unmodifiable(fees),
       rewards = List.unmodifiable(rewards);

  final CitizenBlockRef block;
  final List<CitizenTransferFact> transfers;
  final List<CitizenFeeFact> fees;
  final List<CitizenRewardFact> rewards;
}
