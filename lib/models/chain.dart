// 表示SDK生命周期、验证区块、同步状态及System事件。 / Indicates SDK lifecycle, verification block, synchronization status and System event.

part of '../citizen_sdk.dart';

/// CitizenSDK 实例的稳定生命周期。 / The stable lifecycle of CitizenSDK instance.
enum CitizenSdkLifecycle {
  created,
  importingState,
  starting,
  running,
  startFailed,
  stopped,
  disposed,
}

enum CitizenBlockFinality { best, finalized }

/// 已由 Core 验证的块引用。 / Block references that have been verified by Core.
final class CitizenBlockRef {
  const CitizenBlockRef({
    required this.hash,
    required this.number,
    required this.finality,
  });

  final String hash;
  final BigInt number;
  final CitizenBlockFinality finality;
}

/// 同一个轻节点快照中的同步、可用性和链头事实。 / Synchronization, availability and chain head facts in the same light node snapshot.
final class CitizenChainSyncStatus {
  const CitizenChainSyncStatus({
    required this.peerCount,
    required this.isSyncing,
    required this.isUsable,
    required this.best,
    required this.finalized,
  });

  final BigInt peerCount;
  final bool isSyncing;
  final bool isUsable;
  final CitizenBlockRef best;
  final CitizenBlockRef finalized;
}

/// 一个准确块的已验证 Header；digest 是完整 SCALE Digest，不承载应用业务语义。 / A verified Header of an accurate block; digest is a complete SCALE Digest and does not carry application business semantics.
final class CitizenBlockHeader {
  CitizenBlockHeader({
    required this.block,
    required this.parentHash,
    required this.stateRoot,
    required this.extrinsicsRoot,
    required Uint8List digest,
  }) : digest = Uint8List.fromList(digest).asUnmodifiableView();

  final CitizenBlockRef block;
  final String parentHash;
  final String stateRoot;
  final String extrinsicsRoot;
  final Uint8List digest;
}

/// 一个准确块中保持顺序的 opaque SCALE extrinsic 字节。 / An opaque SCALE extrinsic byte that maintains the order in an accurate block.
final class CitizenBlockBody {
  CitizenBlockBody({required this.block, required List<Uint8List> extrinsics})
    : extrinsics = List<Uint8List>.unmodifiable(
        extrinsics.map(
          (value) => Uint8List.fromList(value).asUnmodifiableView(),
        ),
      );

  final CitizenBlockRef block;
  final List<Uint8List> extrinsics;

  /// 仅使用本块已验证正文中该索引的完整 SCALE extrinsic。 / Only use the complete SCALE extrinsic of the index in the verified body of this block.
  String transactionHashAt(int index) {
    if (index < 0 || index >= extrinsics.length) {
      throw const FormatException('事件交易索引超出已验证区块正文');
    }
    return _withMemory((m) {
      final hash = m.alloc<Uint8>(32);
      _status(
        _api.citizensdk_hash_extrinsic(
          m.view(extrinsics[index], 64 * 1024 * 1024),
          hash,
        ),
      );
      return _payloadHex(hash.asTypedList(32));
    });
  }
}

/// 一个已解码的 System.Events 记录。空 extrinsicIndex 表示区块级阶段。 / A decoded System.Events record. Empty extrinsicIndex indicates the block-level stage.
final class CitizenSystemEvent {
  const CitizenSystemEvent({
    required this.eventIndex,
    required this.extrinsicIndex,
    required this.pallet,
    required this.name,
    required this.fields,
  });

  final int eventIndex;
  final int? extrinsicIndex;
  final String pallet;
  final String name;

  /// 按 metadata 保留字段名和容器。SCALE 整数采用十进制字符串。 / Keep the field name and container by metadata. SCALE integers use decimal strings.
  final Object? fields;

  Object? _field(String name) {
    final values = fields;
    if (values is! Map<String, Object?> || !values.containsKey(name)) {
      throw FormatException('$pallet.${this.name} 缺少命名字段 $name');
    }
    return values[name];
  }

  /// 按透明包装读取 metadata 字节序列，拒绝超出 u8 的字段。 / Read the metadata byte sequence according to the transparent package, and reject the field beyond u8.
  Uint8List fieldBytes(String name) {
    var value = _field(name);
    while (value is List<Object?> &&
        value.length == 1 &&
        value.single is List<Object?>) {
      value = value.single;
    }
    if (value is! List<Object?>) throw FormatException('$name 不是字节序列');
    return Uint8List.fromList([
      for (final item in value) _eventByte(item, name),
    ]);
  }

  BigInt fieldUnsigned(String name) {
    var value = _field(name);
    while (value is List<Object?> && value.length == 1) {
      value = value.single;
    }
    final number = value is String ? BigInt.tryParse(value) : null;
    if (number == null || number.isNegative || number.bitLength > 128) {
      throw FormatException('$name 不是 u128');
    }
    return number;
  }

  static int _eventByte(Object? value, String name) {
    final number = value is String ? int.tryParse(value) : null;
    if (number == null || number < 0 || number > 255) {
      throw FormatException('$name 含非 u8 字段');
    }
    return number;
  }
}

/// 同一准确块上的 Runtime 版本与完整 SCALE metadata。 / Runtime version and complete SCALE metadata on the same accurate block.
final class CitizenRuntimeContext {
  CitizenRuntimeContext({
    required this.block,
    required this.specVersion,
    required this.transactionVersion,
    required Uint8List metadata,
  }) : metadata = Uint8List.fromList(metadata).asUnmodifiableView();

  final CitizenBlockRef block;
  final int specVersion;
  final int transactionVersion;
  final Uint8List metadata;

  /// 从本块 metadata 读取无符号整数常量。缺失或类型不符时失败。 / Read unsigned integer constants from the metadata of this block. Failure when missing or the type does not match.
  BigInt unsignedConstant(String pallet, String name) => BigInt.parse(
    utf8.decode(
      _chainCodec({
        'op': 'unsigned_constant',
        'pallet': pallet,
        'name': name,
      }, metadata),
    ),
  );

  Uint8List storageKey(
    String pallet,
    String entry, [
    List<Object> keys = const [],
  ]) => _chainCodec({
    'op': 'storage',
    'pallet': pallet,
    'entry': entry,
    'keys': keys.map(_scaleField).toList(),
  }, metadata);

  Object? decodeStorage(String pallet, String entry, Uint8List value) =>
      jsonDecode(
        utf8.decode(
          _chainCodec({
            'op': 'decode_storage',
            'pallet': pallet,
            'entry': entry,
            'value': value,
          }, metadata),
        ),
      );

  /// 纯解码使用此 context 的 metadata，链上来源由 getFinalizedEvents 核验。 / Pure decoding uses the metadata of this context, and the on-chain source is verified by getFinalizedEvents.
  List<CitizenSystemEvent> decodeSystemEvents(Uint8List bytes) =>
      _withMemory((m) {
        final context = m.view(metadata, 8 * 1024 * 1024);
        final input = m.view(bytes, 16 * 1024 * 1024);
        final decoded =
            jsonDecode(
                  m.text(
                    (out, capacity, count) =>
                        _api.citizensdk_decode_system_events(
                          context,
                          input,
                          out,
                          capacity,
                          count,
                        ),
                    64 * 1024 * 1024,
                  ),
                  reviver: (_, Object? value) => switch (value) {
                    final List<Object?> values => List<Object?>.unmodifiable(
                      values,
                    ),
                    final Map<String, Object?> values =>
                      Map<String, Object?>.unmodifiable(values),
                    _ => value,
                  },
                )
                as List<Object?>;
        return List.unmodifiable(
          decoded.map((raw) {
            final event = raw as Map<String, Object?>;
            return CitizenSystemEvent(
              eventIndex: event['event_index'] as int,
              extrinsicIndex: event['extrinsic_index'] as int?,
              pallet: event['pallet'] as String,
              name: event['name'] as String,
              fields: event['fields'],
            );
          }),
        );
      });

  Uint8List encodeCall(String pallet, String method, Object args) =>
      _chainCodec({
        'op': 'call',
        'pallet': pallet,
        'method': method,
        'args': _scaleField(args),
      }, metadata);
}

/// 已验证的 EVM 地址映射及其准确 finalized 块。 / Verified EVM address mapping and its accurate finalized block.
typedef CitizenEvmAccount = ({
  String accountId,
  String cc58Address,
  CitizenBlockRef block,
});

/// 可显式导入/导出的 smoldot finalized database；不是旧 App 钱包迁移格式。 / Smoldot finalized database that can be explicitly imported/exported; not the old App wallet migration format.
final class CitizenChainState {
  CitizenChainState({
    required this.formatVersion,
    required this.finalized,
    required Uint8List database,
  }) : database = Uint8List.fromList(database).asUnmodifiableView();

  final int formatVersion;
  final CitizenBlockRef finalized;
  final Uint8List database;
}

/// finalized 块上的账户余额，单位均为整数分。 / The account balance on the finalized block is in integer points.
final class CitizenAccountBalance {
  const CitizenAccountBalance({
    required this.accountId,
    required this.block,
    required this.freeFen,
    required this.reservedFen,
    required this.totalFen,
  });

  final String accountId;
  final CitizenBlockRef block;
  final BigInt freeFen;
  final BigInt reservedFen;
  final BigInt totalFen;
}

/// best 块 Runtime 的精确账户 nonce；它不是交易池 nonce 租约。 / The exact account of the best block Runtime is none; it is not a trading pool nonce lease.
final class CitizenAccountNonce {
  const CitizenAccountNonce({
    required this.accountId,
    required this.bestBlock,
    required this.nonce,
  });

  final String accountId;
  final CitizenBlockRef bestBlock;
  final BigInt nonce;
}

/// 同一 best 块读取的链上费率、最低费用、共享 FLAT_FEE 和存续金额，单位为分。 / The on-chain rate, minimum fee, shared FLAT_FEE and remaining amount read by the same best block, in points.
final class CitizenFeeSnapshot {
  const CitizenFeeSnapshot({
    required this.bestBlock,
    required this.feeRateParts,
    required this.minimumFeeFen,
    required this.existentialDepositFen,
    required this.FLAT_FEE,
    required this.feeFen,
    required this.minimumSelfPayFen,
  });

  final CitizenBlockRef bestBlock;
  final int feeRateParts;
  final BigInt minimumFeeFen;
  final BigInt existentialDepositFen;
  // ignore: non_constant_identifier_names
  final BigInt FLAT_FEE;
  final BigInt feeFen;
  final BigInt minimumSelfPayFen;
}

final _fenScale = BigInt.from(100);
final _maxFen = (BigInt.one << 128) - BigInt.one;
final _amountPattern = RegExp(
  r'^(-?)(\d{1,3}(?:,\d{3})+|\d*)(?:\.(\d{0,2}))?$',
);
final _thousands = RegExp(r'\B(?=(\d{3})+(?!\d))');

/// 解析公民链金额文本，精确返回分。无效格式、超精度和溢出返回空。 / Parse the CitizenChain amount text and return the score accurately. Invalid format, super precision and overflow return empty.
BigInt? parseFen(String text) {
  final match = _amountPattern.firstMatch(text.trim());
  if (match == null) return null;
  final whole = match.group(2)!.replaceAll(',', '');
  final fraction = match.group(3) ?? '';
  if (whole.isEmpty && fraction.isEmpty) return null;
  final fen = BigInt.parse('$whole${fraction.padRight(2, '0')}');
  if (fen > _maxFen) return null;
  return match.group(1)!.isEmpty ? fen : -fen;
}

/// 按整数分展示公民链金额。单位由调用方附加。 / Display the amount of CitizenChain in whole numbers. The unit is attached by the caller.
String formatFen(BigInt fen, {bool group = true, bool trimZeros = false}) {
  final value = fen.abs();
  final whole = (value ~/ _fenScale).toString();
  final digits = group ? _groupAmount(whole) : whole;
  final fraction = (value % _fenScale).toString().padLeft(2, '0');
  final suffix = trimZeros
      ? fraction.replaceFirst(RegExp(r'0+$'), '')
      : fraction;
  final sign = fen.isNegative ? '-' : '';
  return suffix.isEmpty ? '$sign$digits' : '$sign$digits.$suffix';
}

/// 对金额输入的整数部分分组，保留编辑中的小数点和尾零。 / Group the integer part of the amount entered, and keep the decimal point and the last zero in the editing.
String? groupAmountInput(String text) {
  final match = _amountPattern.firstMatch(text.replaceAll(',', ''));
  if (match == null || match.group(1)!.isNotEmpty) return null;
  final whole = _groupAmount(match.group(2)!);
  final fraction = match.group(3);
  return fraction == null ? whole : '$whole.$fraction';
}

String _groupAmount(String digits) =>
    digits.replaceAllMapped(_thousands, (_) => ',');

/// 按清算协议使用收款方基点费率计算费用，乘积遵循 u128 检查。 / The fee is calculated according to the liquidation agreement using the base point rate of the payee, and the product follows the u128 check.
BigInt clearingFeeFen(BigInt amountFen, int rateBp, int minFeeFen) {
  if (amountFen <= BigInt.zero ||
      rateBp <= 0 ||
      rateBp > 0xffffffff ||
      minFeeFen <= 0) {
    throw ArgumentError('清算金额、费率或最低费无效');
  }
  final numerator = amountFen * BigInt.from(rateBp);
  if (numerator > _maxFen) throw ArgumentError('清算费用计算超出 u128');
  final rounded = (numerator + BigInt.from(5000)) ~/ BigInt.from(10000);
  final minimum = BigInt.from(minFeeFen);
  return rounded < minimum ? minimum : rounded;
}

typedef CitizenScaleEncoded = ({Uint8List scale});
typedef CitizenScaleVariant = ({String variant, List<Object> fields});

Map<String, Object> _scaleField(Object value) {
  final (kind, data) = switch (value) {
    Uint8List() => ('bytes', value),
    (scale: final Uint8List bytes) => ('encoded', bytes),
    BigInt() || int() => ('integer', value.toString()),
    bool() => ('bool', value),
    String() => ('text', value),
    (variant: final String name, fields: final List<Object> fields) => (
      'variant',
      [name, fields.map(_scaleField).toList()],
    ),
    List<Object>() => ('sequence', value.map(_scaleField).toList()),
    _ => throw ArgumentError('不支持的 SCALE 值'),
  };
  return {'kind': kind, 'value': data};
}

/// 不含业务字段的 SCALE 原语，交易和存储共享同一实现。 / The SCALE original language does not include business fields, and transactions and storage sharing are implemented in the same way.
abstract final class CitizenScale {
  static Uint8List twox128(String value) =>
      _chainCodec({'op': 'twox128', 'value': value});
  static Uint8List blake2b128(List<int> value) =>
      _chainCodec({'op': 'blake2b128', 'value': value});
  static Uint8List blake2b256(List<int> value) =>
      _chainCodec({'op': 'blake2b256', 'value': value});

  static Uint8List compact(Object value) {
    if (value is! int && value is! BigInt) throw ArgumentError('需要 SCALE 整数');
    return _chainCodec({'op': 'compact', 'value': value.toString()});
  }

  static (int, int) readCompact(Uint8List input, int offset) {
    if (offset < 0 || offset >= input.length) {
      throw const FormatException('Compact 缺少输入');
    }
    final end = offset + 17 < input.length ? offset + 17 : input.length;
    try {
      final value =
          jsonDecode(
                utf8.decode(
                  _chainCodec({
                    'op': 'read_compact',
                    'value': Uint8List.sublistView(input, offset, end),
                  }),
                ),
              )
              as List;
      final number = BigInt.parse(value.first as String);
      if (!number.isValidInt) throw const FormatException('Compact 超出整数范围');
      return (number.toInt(), value.last as int);
    } on CitizenSdkException {
      throw const FormatException('Compact SCALE 无效');
    }
  }

  static Uint8List unsigned(BigInt value, int width) {
    if (width <= 0 ||
        width > 16 ||
        value.isNegative ||
        value.bitLength > width * 8) {
      throw ArgumentError('SCALE 无符号整数超出范围');
    }
    return Uint8List.fromList(
      List.generate(width, (i) => (value >> (8 * i)).toUnsigned(8).toInt()),
    );
  }

  static BigInt readUnsigned(Uint8List input, int offset, int width) {
    if (offset < 0 ||
        width <= 0 ||
        width > 16 ||
        width > input.length - offset) {
      throw const FormatException('SCALE 无符号整数长度无效');
    }
    var value = BigInt.zero;
    for (var i = width - 1; i >= 0; i--) {
      value = (value << 8) | BigInt.from(input[offset + i]);
    }
    return value;
  }

  static Uint8List storagePrefix(String pallet, String entry) =>
      Uint8List.fromList([...twox128(pallet), ...twox128(entry)]);
}

/// 宿主按业务顺序交付字段；字节和固定宽度规则归 SDK。 / The host delivers fields in business order; bytes and fixed width rules belong to SDK.
final class CitizenScaleWriter {
  final _bytes = BytesBuilder(copy: false);
  void write(List<int> bytes) => _bytes.add(bytes);
  void pushByte(int value) {
    if (value < 0 || value > 255) throw ArgumentError('SCALE 字节超出范围');
    _bytes.addByte(value);
  }

  Uint8List toBytes() => _bytes.toBytes();
  CitizenScaleEncoded get fields => (scale: toBytes());
}

typedef CitizenCallBuilder =
    Future<Uint8List> Function(String pallet, String method, Object fields);

// 网络快照只由Core校验；实例始终持有自己的不可变国家文件。 / Only Core validates network snapshots; each instance always owns its immutable country file.
String _networkText(int Function(Pointer<Uint8>, int, Pointer<Uint64>) copy) =>
    _withMemory((m) => utf8.decode(m.copy(copy)));

final class CitizenCountry implements protocol.ReviewNetwork {
  CitizenCountry._(Map<String, dynamic> info)
    : id = info['id'] as String,
      name = info['name'] as String,
      genesisHash = info['genesisHash'] as String?,
      cc58Format = info['cc58Format'] as int?,
      tokenSymbol = info['tokenSymbol'] as String?,
      tokenDecimals = info['tokenDecimals'] as int?,
      countryCode = info['countryCode'] as String,
      countryName = Map.unmodifiable(
        Map<String, String>.from(info['countryName'] as Map),
      ),
      enabled = info['enabled'] as bool,
      status = info['status'] as String;
  @override
  final String id;
  @override
  final String name;
  @override
  final String? genesisHash;
  @override
  final int? cc58Format;
  @override
  final String? tokenSymbol;
  @override
  final int? tokenDecimals;
  @override
  String get title => '${countryName['short_name_zh']}公民链';
  @override
  final String countryCode;

  /// 本国语言、中文、英文的全称和简称，六字段名与登记表一致。 / Native, Chinese and English full/short names use the registry's six keys.
  @override
  final Map<String, String> countryName;
  final bool enabled;
  final String status;
}

final class CitizenNetwork {
  CitizenNetwork._(this.countryCode, this.configurationData, this._info);
  factory CitizenNetwork.fromConfiguration(
    String countryCode,
    Uint8List data, {
    int modules = CitizenSdkModules.full,
  }) {
    CitizenSdk._checkAbi();
    final bytes = Uint8List.fromList(data).asUnmodifiableView();
    final info =
        _withMemory(
              (m) => jsonDecode(
                _networkText(
                  (out, cap, n) => _api.citizensdk_validate_network(
                    m.view(countryCode),
                    m.view(bytes),
                    modules,
                    out,
                    cap,
                    n,
                  ),
                ),
              ),
            )
            as Map<String, dynamic>;
    return CitizenNetwork._(countryCode, bytes, Map.unmodifiable(info));
  }
  final String countryCode;
  final Uint8List configurationData;
  final Map<String, dynamic> _info;
  String get chainId => _info['chainId'] as String;
  Map<String, String> get countryName =>
      Map.unmodifiable(Map<String, String>.from(_info['countryName'] as Map));
  String get protocolId => _info['protocolId'] as String;
  String get genesisHash => _info['genesisHash'] as String;
  int get cc58Prefix => _info['cc58Format'] as int;
  String get tokenSymbol => _info['tokenSymbol'] as String;
  int get tokenDecimals => _info['tokenDecimals'] as int;
  String? get bootstrapUrl => _info['bootstrapUrl'] as String?;
  String get apiUrl => _info['apiUrl'] as String;
  String get mediaUrl => _info['mediaUrl'] as String;
  String get _scope => '$chainId-${genesisHash.replaceFirst("0x", "")}';
}

/// 网络身份和持久空间共同限定缓存与异步结果的归属。 / Network identity and persistent space jointly constrain ownership of caches and asynchronous results.
final class CitizenStorageScope {
  CitizenStorageScope(this.network, this.value) {
    if (!value.startsWith('${network._scope}/')) {
      throw ArgumentError('存储空间不属于所选网络');
    }
    final id = value.substring(network._scope.length + 1);
    if (!(id == 'legacy' && network.countryCode == 'CN') &&
        !RegExp(r'^[0-9a-f]{32}$').hasMatch(id)) {
      throw ArgumentError('存储空间标识无效');
    }
  }
  final CitizenNetwork network;
  final String value;
  bool get _legacyChina =>
      network.countryCode == 'CN' && value.endsWith('/legacy');
}
