// 提供二维码文档、图像、扫描和审阅接口，并管理Core受控签名资源。 / Provide QR code documents, images, scanning and review interfaces, and manage Core controlled signature resources.

part of '../citizen_sdk.dart';

final int _qrMessageBytes = CitizenQrTransport._readProfile(_api).messageBytes;

/// QR_V1已有动作数字常量；不携带UI标签，不决定业务资格或允许签名。 / QR_V1 already has an action digital constant; does not carry UI labels, does not determine business qualifications or allows signatures.
abstract final class CitizenQrActions {
  static const int login = 1;
  static const int contactsDelete = 20;
  static const int citizenIdentity = 2;
  static const int citizenOccupy = 10;
  static const int citizenRebind = 11;

  /// 原绑定账户的自助换绑授权；区别于注册局动作11及签名域0x11。 / The self-service binding authorization of the original binding account; it is different from the registry action 11 and the signature domain 0x11.
  static const int cidRebind = 19;
  static const int switchDefaultAccount = 12;
  static const int mlsDeviceBind = 13;
  static const int publish = 15;
  static const int onchinaConfirm = 3;
  static const int roleAccess = 5;
  static const int clearingDecrypt = 6;
  static const int runtimeUpgradeHash = 7;
  static const int squareAccountAction = 9;
  static const int transferWithRemark = 0x0400;
  static const int personalCreate = 0x0700;
  static const int personalClose = 0x0701;
  static const int personalAdminsChange = 0x0703;
  static const int resolutionIssuance = 0x0800;
  static const int finalizeProposal = 0x0903;
  static const int retryPassedProposal = 0x0904;
  static const int cancelPassedProposal = 0x0905;
  static const int proposeRuntimeUpgrade = 0x0c00;
  static const int developerDirectUpgrade = 0x0c02;
  static const int resolutionDestroy = 0x0d00;
  static const int grandpaKeyChange = 0x0f00;
  static const int multisigTransfer = 0x1100;
  static const int safetyFundTransfer = 0x1101;
  static const int sweepToMain = 0x1102;
  static const int bindClearingBank = 0x131e;
  static const int depositClearingBank = 0x131f;
  static const int withdrawClearingBank = 0x1320;
  static const int switchClearingBank = 0x1321;
  static const int registerClearingBank = 0x1332;
  static const int updateClearingBankEndpoint = 0x1333;
  static const int unregisterClearingBank = 0x1334;
  static const int internalVote = 0x1400;
  static const int jointVote = 0x1500;
  static const int castReferendum = 0x1501;
  static const int castPopularVote = 0x1602;
  static const int castMutualVote = 0x1603;
  static const int legislationEnact = 0x1900;
  static const int legislationAmend = 0x1901;
  static const int legislationRepeal = 0x1902;
  static const int legislationRepresentativeVote = 0x1a01;
  static const int legislationReferendum = 0x1a02;
  static const int legislationExecutiveSign = 0x1a03;
  static const int legislationOverrideSign = 0x1a04;
  static const int legislationGuardVote = 0x1a05;

  static bool isChainAction(int action) => action >= 0x0100;
  static bool isSelfAccountDomainAction(int action) =>
      action == citizenOccupy || action == citizenRebind;
}

/// 用途允许集由SDK判定；冷导入只允许账户码，不改变其它入口既有用途。 / The purpose allows the set to be determined by SDK; cold import only allows the account code and does not change the existing use of other entrances.
enum CitizenQrScanPurpose {
  coldAccountImport(1),
  transferRecipient(2),
  contact(3),
  externalSignature(4),
  signingRequest(5),
  generalScan(7),
  accountTarget(8);

  const CitizenQrScanPurpose(this.value);
  final int value;
}

final class CitizenQrScanResult {
  const CitizenQrScanResult({required this.purpose, required this.document});
  final CitizenQrScanPurpose purpose;
  final CitizenQrDocument document;
  String get canonicalText => document.canonicalText;
  String? get accountId => document.accountId;
  String? cc58Address(CitizenNetwork network) =>
      accountId == null ? null : citizenCc58FromAccountId(network, accountId!);
}

/// 相机尺寸与朝向是采集事实；裁剪、遮罩、提示和按钮仍由各App绘制。 / The size and orientation of the camera are to collect facts; cropping, masking, tips and buttons are still drawn by each App.
final class CitizenQrPreview {
  const CitizenQrPreview({
    required this.width,
    required this.height,
    required this.rotationDegrees,
  });
  final int width;
  final int height;
  final int rotationDegrees;
}

/// SDK创建的不可变审阅事实。只有SDK实现能把对应同实例资源提交给签名入口。 / The unchangeable review facts created by SDK. Only the SDK implementation can submit the corresponding instance resources to the signature entrance.

/// QR_V1码型仅1..5；宿主扫码用途与wire码型是两个独立闭集。 / QR_V1 code kinds range only from 1 through 5; host scanning purposes and wire code kinds are two independent closed sets.
enum CitizenQrKind {
  signRequest(1),
  signResponse(2),
  userContact(3),
  userTransfer(4),
  accountId(5);

  const CitizenQrKind(this.value);
  final int value;
}

/// Rust 已严格解析的统一公开二维码结构，不是可提交的授权凭证。 / The unified public QR code structure that has been strictly parsed by Rust is not an authorization certificate that can be submitted.
///
/// 不同 kind 只含所属字段：签名请求含 action/reviewPayload，响应含 signature， / Different kind only contains the field: the signature request contains action/reviewPayload, and the response contains signature,
/// 账户码只含 accountId。 / The account code only includes accountId.
/// 业务只读取这些公开字段，不自行解析 QR_V1 短键或构造待签字节。 / The business only reads these public fields and does not parse the QR_V1 short key or construct the pending signature section by itself.
final class CitizenQrDocument {
  CitizenQrDocument({
    required this.kind,
    required this.canonicalText,
    this.requestId,
    this.expiresAt,
    this.action,
    this.signerAccountId,
    Uint8List? reviewPayload,
    Uint8List? signature,
    this.accountId,
    this.signRequest,
    this.algorithmHint,
    required this.scanPurposeMask,
    this.cidNumber,
    this.amount,
    this.symbol,
    this.memo,
    this.bankCidNumber,
    this.currentAccountId,
    Uint8List? currentAccountSignature,
  }) : reviewPayload = reviewPayload == null
           ? null
           : Uint8List.fromList(reviewPayload).asUnmodifiableView(),
       signature = signature == null
           ? null
           : Uint8List.fromList(signature).asUnmodifiableView(),
       currentAccountSignature = currentAccountSignature == null
           ? null
           : Uint8List.fromList(currentAccountSignature).asUnmodifiableView();
  // 当前账户附加证明只作协议事实，不因解析成功就认为其已授权。 / The additional certificate of the current account is only the fact of the agreement, and it is not considered that it has been authorized because of the successful analysis.

  final CitizenQrKind kind;
  final String canonicalText;
  final String? requestId;
  final int? expiresAt;
  final int? action;
  final String? signerAccountId;
  final Uint8List? reviewPayload;
  final Uint8List? signature;
  final String? accountId;

  /// Core返回的只读用途事实；App不得自行拼表或更改导入允许集。 / The read-only use fact returned by Core; the App is not allowed to assemble the table or change the import permission set by itself.
  final int scanPurposeMask;
  final String? cidNumber;
  final String? amount;
  final String? symbol;
  final String? memo;
  final String? bankCidNumber;
  final int? algorithmHint;

  final String? currentAccountId;
  final Uint8List? currentAccountSignature;

  /// 安全签名结果中的原请求规范文本；普通 parse 文档不含此字段。 / The original request specification text in the security signature result; ordinary parse documents do not contain this field.
  final String? signRequest;
}

/// 展示配置仅从公共Rust核心读取；原始分片、播放间隔及主题色不在平台重复定义。 / The display configuration is only read from the public Rust kernel; the original fragmentation, playback interval and theme color are not duplicated on the platform.
final class CitizenQrProfile {
  CitizenQrProfile._(Map<String, Object?> value)
    : fragmentBytes = value['fragment_bytes'] as int,
      intervalMs = value['interval_ms'] as int,
      foreground =
          int.parse((value['foreground'] as String).substring(1), radix: 16) |
          0xff000000,
      background =
          int.parse((value['background'] as String).substring(1), radix: 16) |
          0xff000000,
      quietZone = value['quiet_zone'] as int,
      maxVersion = value['max_version'] as int,
      messageBytes = value['message_bytes'] as int;
  final int fragmentBytes,
      intervalMs,
      foreground,
      background,
      quietZone,
      maxVersion,
      messageBytes;
}

/// 同一数据包承载帧、接收进度或完整消息；只有complete为真才允许业务验签。 / The same packet carries the frame, receives the progress or the complete message; only when complete is true can the business signature verification be allowed.
final class CitizenQrFrame {
  const CitizenQrFrame(this.text, this.progress, this.animated, this.complete);
  final String text;
  final int progress;
  final bool animated, complete;
}

/// 原生与WASM共用的有界UR核心；每个窗口独立持有句柄，禁止缓存固定分帧数组。 / The bounded UR core shared by native and WASM; each window holds a handle independently, and it is forbidden to cache fixed frame arrays.
final class CitizenQrTransport {
  CitizenQrTransport._(this._api, this._handle, this.profile);
  final c.Bindings _api;
  int _handle;
  void Function()? _onClose;
  final CitizenQrProfile profile;

  static CitizenQrProfile _readProfile(c.Bindings api) {
    final bytes = _packet(api, 0, '');
    return CitizenQrProfile._(
      (jsonDecode(utf8.decode(bytes.sublist(2))) as Map)
          .cast<String, Object?>(),
    );
  }

  static CitizenQrTransport _open(c.Bindings api, int mode, String text) =>
      _withMemory((m) {
        final input = m.view(text, 2 * 1024 * 1024);
        final handle = api.citizensdk_qr_transport_open(
          mode,
          input.data,
          input.len,
        );
        if (handle == 0) {
          throw _failure(1);
        }
        try {
          final profile = _readProfile(api);
          return CitizenQrTransport._(api, handle, profile);
        } catch (_) {
          api.citizensdk_qr_transport_close(handle);
          rethrow;
        }
      });

  static Uint8List _packet(c.Bindings api, int handle, String raw) =>
      _withMemory((m) {
        final input = m.view(raw, 2048);
        var capacity = 2048;
        var out = m.alloc<Uint8>(capacity);
        var count = api.citizensdk_qr_transport_step(
          handle,
          input.data,
          input.len,
          out,
          capacity,
        );
        if (count < -1) {
          capacity = -count;
          if (capacity > 2 * 1024 * 1024 + 2048) {
            throw _failure(1);
          }
          out = m.alloc<Uint8>(capacity);
          count = api.citizensdk_qr_transport_step(
            handle,
            input.data,
            input.len,
            out,
            capacity,
          );
        }
        if (count < 2 || count > capacity) {
          throw _failure(9);
        }
        final result = Uint8List.fromList(out.asTypedList(count));
        if (result[0] == 255) {
          throw CitizenSdkException(
            code: CitizenSdkErrorCode.decode,
            message: utf8.decode(result.sublist(2)),
          );
        }
        return result;
      });

  CitizenQrFrame next([String raw = '']) {
    if (_handle == 0) {
      throw _failure(1);
    }
    final value = _packet(_api, _handle, raw);
    return CitizenQrFrame(
      utf8.decode(value.sublist(2)),
      value[1],
      value[0] == 1 && value[1] != 0,
      value[0] == 2,
    );
  }

  void close() {
    final handle = _handle;
    _handle = 0;
    if (handle != 0) {
      _api.citizensdk_qr_transport_close(handle);
      final callback = _onClose;
      _onClose = null;
      callback?.call();
    }
  }
}

/// ZXing-C++ 生成的 8 位灰度 QR Code Model 2 图像。 / 8-bit grayscale QR Code Model 2 image generated by ZXing-C++.
final class CitizenQrImage {
  CitizenQrImage({
    required this.width,
    required this.height,
    required Uint8List luminance,
  }) : luminance = Uint8List.fromList(luminance).asUnmodifiableView();

  final int width;
  final int height;
  final Uint8List luminance;

  /// 仅调用图像C接口，不打开Core、钱包、链连接或扫码协议会话。 / Only call the image C interface, do not open Core, wallet, chain connection or scanning protocol session.
  static List<String> decodeLuminance({
    required Uint8List data,
    required int width,
    required int height,
    required int rowStride,
  }) => _withMemory((m) {
    final pixels = m.view(data, 16 * 1024 * 1024);
    final count = m.alloc<Size>(sizeOf<Size>());
    int decode(Pointer<Uint8> output, int capacity) =>
        _api.citizensdk_qr_image_decode_luminance_all(
          pixels.data,
          pixels.len,
          _u32(width),
          _u32(height),
          _u32(rowStride),
          output,
          capacity,
          count,
        );
    const capacity = 4 + 64 * (4 + 2331);
    final output = m.alloc<Uint8>(capacity);
    final code = decode(output, capacity);
    if (code == 3) {
      return const <String>[];
    }
    _imageStatus(code);
    final size = count.value;
    if (size < 4 || size > capacity) {
      throw _failure(9);
    }
    final bytes = output.asTypedList(size);
    final view = ByteData.sublistView(bytes);
    final length = view.getUint32(0, Endian.little);
    if (length < 1 || length > 64) {
      throw _failure(9);
    }
    final values = <String>[];
    var offset = 4;
    for (var i = 0; i < length; i++) {
      if (offset + 4 > size) {
        throw _failure(9);
      }
      final textSize = view.getUint32(offset, Endian.little);
      offset += 4;
      if (textSize > 2331 || offset + textSize > size) {
        throw _failure(9);
      }
      values.add(utf8.decode(bytes.sublist(offset, offset + textSize)));
      offset += textSize;
    }
    if (offset != size) {
      throw _failure(9);
    }
    return List.unmodifiable(values);
  });

  /// RGB相机帧只做亮度投影；二维码定位和解码全部归同一ZXing-C++。 / RGB camera frames only do brightness projection; QR code positioning and decoding are all in the same ZXing-C++.
  static List<String> decodeRgb(
    Uint8List data, {
    required int width,
    required int height,
  }) {
    if (width < 1 ||
        height < 1 ||
        width > 4096 ||
        height > 4096 ||
        data.length != width * height * 3) {
      throw _failure(1);
    }
    final luminance = Uint8List(width * height);
    for (var i = 0; i < luminance.length; i++) {
      final offset = i * 3;
      luminance[i] =
          (306 * data[offset] +
              601 * data[offset + 1] +
              117 * data[offset + 2] +
              512) >>
          10;
    }
    return decodeLuminance(
      data: luminance,
      width: width,
      height: height,
      rowStride: width,
    );
  }

  /// 交付与测试读取真实链接版本，不根据包名推断C++版本。 / Delivery and test read the real link version, and do not infer the C++ version from the package name.
  static String get zxingVersion =>
      _api.citizensdk_qr_image_zxing_version().cast<Utf8>().toDartString();
}

/// 宿主确认同一SDK审阅资源并完成实际设备认证后的扫码签名结果。 / The host confirms the same SDK review resources and completes the scanning signature results after completing the actual device authentication.
/// 只交付规范响应；显示方通过qrEncoder创建独立播放会话，不把首帧误当完整响应。 / Only deliver the specification response; the display party creates an independent playback session through qrEncoder, and does not mistake the first frame for a complete response.
final class CitizenQrSigned {
  CitizenQrSigned({
    required this.canonicalText,
    required this.requestId,
    required this.signerAccountId,
    required Uint8List signature,
    required this.signRequest,
  }) : signature = Uint8List.fromList(signature).asUnmodifiableView();

  final String canonicalText;

  final String requestId;
  final String signerAccountId;
  final Uint8List signature;
  final String signRequest;
}

/// 规范字段输入，不是wire JSON；唯一wire编码与校验仍在Rust。 / Standard field input, not wire JSON; the only wire coding and verification is still in Rust.
final class CitizenQrContent {
  CitizenQrContent._(Map<String, Object?> fields)
    : inputJson = jsonEncode(fields);
  final String inputJson;

  factory CitizenQrContent.signRequest({
    String? requestId,
    String requestIdPrefix = '',
    required BigInt expiresAt,
    required int action,
    String? signerAccountId,
    required Uint8List reviewPayload,
  }) => CitizenQrContent._({
    'kind': 1,
    'request_id': requestId,
    'request_id_prefix': requestIdPrefix,
    'expires_at': expiresAt.toString(),
    'action': action,
    'signer_account_id': signerAccountId,
    'review_payload': _contentHex(reviewPayload),
  });
  factory CitizenQrContent.signResponse({
    required String requestId,
    required BigInt expiresAt,
    required String signerAccountId,
    required Uint8List signature,
    String? currentAccountId,
    Uint8List? currentAccountSignature,
  }) => CitizenQrContent._({
    'kind': 2,
    'request_id': requestId,
    'expires_at': expiresAt.toString(),
    'signer_account_id': signerAccountId,
    'signature': _contentHex(signature),
    'current_account_id': currentAccountId,
    'current_account_signature': currentAccountSignature == null
        ? null
        : _contentHex(currentAccountSignature),
  });
  factory CitizenQrContent.userContact({
    required String cidNumber,
    required String accountId,
  }) => CitizenQrContent._({
    'kind': 3,
    'cid_number': cidNumber,
    'account_id': accountId,
  });
  factory CitizenQrContent.userTransfer({
    required String requestId,
    required BigInt expiresAt,
    required String accountId,
    required String amount,
    required String symbol,
    String memo = '',
    required String bankCidNumber,
  }) => CitizenQrContent._({
    'kind': 4,
    'request_id': requestId,
    'expires_at': expiresAt.toString(),
    'account_id': accountId,
    'amount': amount,
    'symbol': symbol,
    'memo': memo,
    'bank_cid_number': bankCidNumber,
  });
}

/// 十六进制只是C ABI规范字段的字节投影，不构造QR短键或计算签名。 / Hexadecimal is only a byte projection of C ABI standard fields, and does not construct QR short keys or calculate signatures.
String _contentHex(Uint8List bytes) =>
    '0x${bytes.map((byte) => byte.toRadixString(16).padLeft(2, '0')).join()}';

enum CitizenQrAuthorizationReason {
  valid,
  invalidTemplate,
  invalidAccountId,
  sameAccount,
}

final class CitizenQrAuthorization {
  CitizenQrAuthorization({
    required this.reason,
    this.genesisHash,
    this.cidNumber,
    this.currentAccountId,
    this.expectedBindingRevision,
    this.expiresAt,
    Uint8List? materializedPayload,
  }) : materializedPayload = materializedPayload == null
           ? null
           : Uint8List.fromList(materializedPayload).asUnmodifiableView();
  final CitizenQrAuthorizationReason reason;
  final String? genesisHash;
  final String? cidNumber;
  final String? currentAccountId;
  final BigInt? expectedBindingRevision;
  final BigInt? expiresAt;
  final Uint8List? materializedPayload;
  bool get isValid => reason == CitizenQrAuthorizationReason.valid;
}

/// 唯一 QR_V1 协议、扫码会话及 ZXing-C++ 图像模块。 / Unique QR_V1 protocol, scanning session and ZXing-C++ image module.
///
/// QR-only 不创建钱包、金库或轻节点；所有过期判断由 Core 系统时钟完成。 / QR-only does not create wallets, vaults or light nodes; all expiration judgments are completed by the Core system clock.
/// 安全扫码签名使用signing的审阅资源；SDK核验事实和授权，用户确认UI归App。 / Securely scan the code to sign and use the review resources of signing; SDK verifications the facts and authorization, and the user confirms that the UI belongs to the App.

// QR文本由Core解释；图像只调用同一ZXing接口，系统采集只调用真实资源通道。 / QR text is interpreted by Core; images only call the same ZXing interface, and system acquisition only calls real resource channels.
extension Qr on CitizenSdk {
  Future<CitizenQrDocument> parseQr(String text) async {
    _requireOpen();
    return _withMemory(
      (m) => _document(
        m.text(
          (b, cap, n) => _api.citizensdk_qr_parse(
            _handle,
            m.view(text, _qrMessageBytes),
            0,
            b,
            cap,
            n,
          ),
        ),
      ),
    );
  }

  Future<CitizenQrScanResult> parseForPurpose(
    String text,
    CitizenQrScanPurpose purpose,
  ) async {
    _requireOpen();
    return _withMemory(
      (m) => CitizenQrScanResult(
        purpose: purpose,
        document: _document(
          m.text(
            (b, cap, n) => _api.citizensdk_qr_parse(
              _handle,
              m.view(text, _qrMessageBytes),
              purpose.value,
              b,
              cap,
              n,
            ),
          ),
        ),
      ),
    );
  }

  Future<CitizenQrDocument> encodeDocument(CitizenQrContent content) async {
    _requireOpen();
    return _withMemory(
      (m) => _document(
        m.text(
          (b, cap, n) => _api.citizensdk_qr_encode_document(
            _handle,
            m.view(content.inputJson, 3 * _qrMessageBytes),
            b,
            cap,
            n,
          ),
        ),
      ),
    );
  }

  Future<String> encodeAccountId(String accountId) async {
    _requireOpen();
    return _withMemory(
      (m) => m.text(
        (b, cap, n) => _api.citizensdk_qr_encode_account_id(
          _handle,
          m.account(accountId),
          b,
          cap,
          n,
        ),
        2331,
      ),
    );
  }

  Future<CitizenQrAuthorization> prepareAccountAuthorization({
    required int action,
    required Uint8List payload,
    required String accountId,
  }) async {
    _requireOpen();
    return _withMemory((m) {
      final json = _json(
        m.text(
          (b, cap, n) => _api.citizensdk_qr_prepare_account_authorization(
            _handle,
            _u32(action),
            m.view(payload, 1920),
            m.view(accountId, 1024),
            b,
            cap,
            n,
          ),
        ),
      );
      final reason = _enum(
        CitizenQrAuthorizationReason.values,
        _jsonInt(json['reason']),
      );
      return CitizenQrAuthorization(
        reason: reason,
        genesisHash: json['genesis_hash'] as String?,
        cidNumber: json['cid_number'] as String?,
        currentAccountId: json['current_account_id'] as String?,
        expectedBindingRevision: json['expected_binding_revision'] == null
            ? null
            : _jsonUnsigned(json['expected_binding_revision']),
        expiresAt: json['expires_at'] == null
            ? null
            : _jsonUnsigned(json['expires_at']),
        materializedPayload: json['materialized_payload'] == null
            ? null
            : _hexBytes(json['materialized_payload']! as String, 1920),
      );
    });
  }

  Future<String> createSignRequest({
    required int action,
    required String signerAccountId,
    required Uint8List reviewPayload,
    int ttlSeconds = 300,
  }) async {
    _requireOpen();
    return _withMemory(
      (m) => m.text(
        (b, cap, n) => _api.citizensdk_qr_create_sign_request(
          _handle,
          _u16(action),
          m.account(signerAccountId),
          m.view(reviewPayload, _qrMessageBytes),
          ttlSeconds,
          b,
          cap,
          n,
        ),
        65536,
      ),
    );
  }

  Future<void> validateSignResponse({
    required String sessionId,
    required String response,
  }) async {
    _requireOpen();
    _withMemory(
      (m) => _status(
        _api.citizensdk_qr_validate_sign_response(
          _handle,
          m.view(sessionId, 128),
          m.view(response, _qrMessageBytes),
        ),
      ),
    );
  }

  Future<Uint8List> consumeSignResponse(String response) async {
    _requireOpen();
    return _withMemory(
      (m) => m.copy(
        (buffer, capacity, required) =>
            _api.citizensdk_qr_consume_sign_response_bytes(
              _handle,
              m.view(response, _qrMessageBytes),
              buffer,
              capacity,
              required,
            ),
        5261,
      ),
    );
  }

  Future<bool> cancelSignRequest(String requestId) async {
    _requireOpen();
    return _withMemory((m) {
      final out = m.alloc<Uint8>(1);
      _status(
        _api.citizensdk_qr_cancel_sign_request(
          _handle,
          m.view(requestId, 128),
          out,
        ),
      );
      return _boolean(out.value);
    });
  }

  Future<CitizenQrImage> encodeQr(String text, {int scale = 4}) async {
    _requireOpen();
    return _withMemory((m) => _encodeQr(m, text, scale));
  }

  /// 公开消息的独立传输会话；播放或扫码窗口关闭时必须close，不涉及签名。 / Independent transmission session of public messages; it must be closed when the playback or scanning window is closed, which does not involve signatures.
  /// 普通静态码与签名播放器读取同一显示配置，不改变普通业务码的内容。 / Ordinary static code and signature player read the same display configuration without changing the content of ordinary business code.
  CitizenQrProfile get qrProfile {
    _requireOpen();
    return CitizenQrTransport._readProfile(_api);
  }

  /// 图库/文本输入的默认收帧上下文随扫码窗口清理，不影响待签请求和权限。 / The default frame context of the library/text input is cleaned up with the scanning window, which does not affect the pending requests and permissions.
  Future<void> resetQrScan() async {
    // SDK关闭流程会销毁整个实例上下文；清理不能反调已经归还的句柄。 / The SDK closing process will destroy the entire instance context; clean up the handle that cannot be reversed.
    if (_closed || _closing || _detached) {
      return;
    }
    _requireOpen();
    _status(_api.citizensdk_qr_reset_scan(_handle));
  }

  CitizenQrTransport qrEncoder(String text) {
    _requireOpen();
    return _ownQrTransport(CitizenQrTransport._open(_api, 1, text));
  }

  CitizenQrTransport qrDecoder() {
    _requireOpen();
    return _ownQrTransport(CitizenQrTransport._open(_api, 2, ''));
  }

  CitizenQrTransport _ownQrTransport(CitizenQrTransport resource) {
    Future<void> release() async {
      resource.close();
    }

    resource._onClose = () => _forget(release);
    _remember(release);
    return resource;
  }

  Future<CitizenQrScanResult> decodeLuminance({
    required Uint8List data,
    required int width,
    required int height,
    required int rowStride,
    required CitizenQrScanPurpose purpose,
  }) async {
    _requireOpen();
    return _withMemory((m) {
      final pixels = m.view(data, 16 * 1024 * 1024),
          count = m.alloc<Size>(sizeOf<Size>());
      final code = _api.citizensdk_qr_image_decode_luminance(
        pixels.data,
        pixels.len,
        _u32(width),
        _u32(height),
        _u32(rowStride),
        nullptr,
        0,
        count,
      );
      if (code != 6) {
        _imageStatus(code);
        throw _failure(9);
      }
      if (count.value < 1 || count.value > 2331) {
        throw _failure(9);
      }
      final size = count.value, out = m.alloc<Uint8>(size);
      _imageStatus(
        _api.citizensdk_qr_image_decode_luminance(
          pixels.data,
          pixels.len,
          width,
          height,
          rowStride,
          out,
          size,
          count,
        ),
      );
      if (count.value != size) {
        throw _failure(9);
      }
      final raw = utf8.decode(out.asTypedList(size));
      final document = _document(
        m.text(
          (b, cap, n) => _api.citizensdk_qr_parse(
            _handle,
            m.view(raw, 2331),
            purpose.value,
            b,
            cap,
            n,
          ),
        ),
      );
      return CitizenQrScanResult(purpose: purpose, document: document);
    });
  }

  Future<List<CitizenQrScanResult>> decodeImage(
    Uint8List encodedImage,
    CitizenQrScanPurpose purpose,
  ) async {
    _requireOpen();
    final value = await _resource('qrDecodeImage', [
      encodedImage,
      purpose.value,
    ]);
    if (value.length != 1 || value[0] is! List<Object?>) {
      throw _failure(9);
    }
    return List.unmodifiable(
      (value[0]! as List<Object?>).map(
        (raw) => CitizenQrScanResult(
          purpose: purpose,
          document: _document(raw! as String),
        ),
      ),
    );
  }

  Future<CitizenQrCapture> openQrCapture(CitizenQrScanPurpose purpose) {
    _requireOpen();
    return _ownUi(() async {
      final value = await _resource('openQrCapture', [purpose.value]);
      if (value.length != 5 || value[0] is! String || value[1] is! int) {
        throw _failure(9);
      }
      final capture = CitizenQrCapture._(
        this,
        value[0]! as String,
        value[1]! as int,
        _preview(value.sublist(2)),
        purpose,
      );
      try {
        await capture.resume();
        return capture;
      } on Object {
        await capture.close();
        rethrow;
      }
    });
  }

  Future<CitizenSdkPrivateKey> openPrivateKey(String accountId) {
    _requireOpen();
    return _ownUi(() async {
      final value = await _resource('openPrivateKey', [accountId]);
      if (value.length != 1 || value[0] is! String) {
        throw _failure(9);
      }
      return CitizenSdkPrivateKey._(this, value[0]! as String);
    });
  }

  CitizenSdkOperation<CitizenQrReview> reviewQrRequest(String signRequest) =>
      _operation(
        (m, out) => _api.citizensdk_review_qr_sign_request(
          _handle,
          m.view(signRequest, _qrMessageBytes),
          out,
        ),
        (m, result) {
          final json = _json(
            m.text(
              (b, cap, n) => _api.citizensdk_result_copy_qr(result, b, cap, n),
            ),
          );
          final document = _documentMap(json);
          if (document.kind != CitizenQrKind.signRequest ||
              document.signerAccountId == null ||
              document.requestId == null ||
              document.expiresAt == null) {
            throw _failure(9);
          }
          final review = CitizenQrReview._(
            this,
            result,
            document,
            _jsonString(json['pallet_name'], 256),
            _jsonString(json['call_name'], 256),
            _jsonString(json['call_arguments'], 65536),
          );
          _transferred.add(result);
          _remember(review.release);
          return review;
        },
      );
  CitizenSdkOperation<CitizenQrSigned> signQrRequest(CitizenQrReview review) {
    if (!identical(review._sdk, this) ||
        review._released ||
        review._submitted) {
      throw _failure(1);
    }
    final operation = _operation(
      (m, out) => _api.citizensdk_sign_qr_request(_handle, review._result, out),
      (m, result) {
        final document = _document(
          m.text(
            (b, cap, n) => _api.citizensdk_result_copy_qr(result, b, cap, n),
          ),
        );
        if (document.kind != CitizenQrKind.signResponse ||
            document.requestId == null ||
            document.signerAccountId == null ||
            document.signature == null ||
            document.signRequest == null) {
          throw _failure(9);
        }
        return CitizenQrSigned(
          canonicalText: document.canonicalText,
          requestId: document.requestId!,
          signerAccountId: document.signerAccountId!,
          signature: document.signature!,
          signRequest: document.signRequest!,
        );
      },
    );
    review._submitted = true;
    return operation;
  }
}

Map<String, Object?> _json(String text) {
  try {
    final value = jsonDecode(text);
    if (value is! Map<String, Object?>) {
      throw _failure(9);
    }
    return value;
  } on FormatException {
    throw _failure(9);
  }
}

String _jsonString(Object? value, int maximum) {
  if (value is! String || utf8.encode(value).length > maximum) {
    throw _failure(9);
  }
  return value;
}

int _jsonInt(Object? value) {
  if (value is! int || value < 0) {
    throw _failure(9);
  }
  return value;
}

BigInt _jsonUnsigned(Object? value) {
  final text = value is int ? value.toString() : value;
  if (text is! String || !RegExp(r'^(0|[1-9][0-9]{0,19})$').hasMatch(text)) {
    throw _failure(9);
  }
  final number = BigInt.parse(text);
  if (number.bitLength > 64) {
    throw _failure(9);
  }
  return number;
}

CitizenQrDocument _document(String text) => _documentMap(_json(text));
CitizenQrDocument _documentMap(Map<String, Object?> value) {
  String? string(String key, int maximum) =>
      value[key] == null ? null : _jsonString(value[key], maximum);
  Uint8List? bytes(String key, int maximum) => value[key] == null
      ? null
      : _hexBytes(_jsonString(value[key], maximum * 2 + 2), maximum);
  final kind = CitizenQrKind.values.firstWhere(
    (v) => v.value == _jsonInt(value['kind']),
    orElse: () => throw _failure(9),
  );
  final mask = _jsonInt(value['scan_purpose_mask']);
  if (mask > 255) {
    throw _failure(9);
  }
  final expiry = value['expires_at'] == null
      ? null
      : _jsonUnsigned(value['expires_at']);
  if (expiry != null && expiry > BigInt.from(0x7fffffffffffffff)) {
    throw _failure(9);
  }
  final result = CitizenQrDocument(
    kind: kind,
    canonicalText: _jsonString(value['canonical_text'], _qrMessageBytes),
    requestId: string('request_id', 128),
    expiresAt: expiry?.toInt(),
    action: value['action'] == null ? null : _jsonInt(value['action']),
    signerAccountId: string('signer_account_id', 66),
    reviewPayload: bytes('review_payload', _qrMessageBytes),
    algorithmHint: value['algorithm_hint'] as int?,
    signature: bytes('signature', 5261),
    accountId: string('account_id', 66),
    signRequest: string('sign_request', _qrMessageBytes),
    scanPurposeMask: mask,
    cidNumber: string('cid_number', 256),
    amount: string('amount', 2331),
    symbol: string('symbol', 2331),
    memo: string('memo', 2331),
    bankCidNumber: string('bank_cid_number', 256),
    currentAccountId: string('current_account_id', 66),
    currentAccountSignature: bytes('current_account_signature', 64),
  );
  if (result.canonicalText.isEmpty) {
    throw _failure(9);
  }
  switch (kind) {
    case CitizenQrKind.signRequest:
      if (result.algorithmHint == null ||
          result.algorithmHint! < 0 ||
          result.algorithmHint! > 2 ||
          result.requestId == null ||
          result.expiresAt == null ||
          result.action == null ||
          result.reviewPayload == null) {
        throw _failure(9);
      }
    case CitizenQrKind.signResponse:
      if (result.requestId == null ||
          result.expiresAt == null ||
          result.signerAccountId == null ||
          (result.signature?.length != 64 &&
              result.signature?.length != 5261)) {
        throw _failure(9);
      }
    case CitizenQrKind.userContact:
      if (result.accountId == null || result.cidNumber == null) {
        throw _failure(9);
      }
    case CitizenQrKind.userTransfer:
      if (result.accountId == null ||
          result.requestId == null ||
          result.expiresAt == null ||
          result.amount == null ||
          result.symbol == null ||
          result.bankCidNumber == null) {
        throw _failure(9);
      }
    case CitizenQrKind.accountId:
      if (result.accountId == null) {
        throw _failure(9);
      }
  }
  return result;
}

CitizenQrPreview _preview(List<Object?> fields) {
  if (fields.length != 3 || fields.any((v) => v is! int)) {
    throw _failure(9);
  }
  final width = fields[0]! as int,
      height = fields[1]! as int,
      rotation = fields[2]! as int;
  if (width < 1 ||
      width > 4096 ||
      height < 1 ||
      height > 4096 ||
      ![0, 90, 180, 270].contains(rotation)) {
    throw _failure(9);
  }
  return CitizenQrPreview(
    width: width,
    height: height,
    rotationDegrees: rotation,
  );
}

void _imageStatus(int code) {
  if (code != 0) {
    throw _failure(switch (code) {
      1 || 2 => 1,
      3 => 7,
      4 => 8,
      5 => 16,
      _ => 20,
    });
  }
}

CitizenQrImage _encodeQr(_Memory m, String text, int scale) {
  final width = m.alloc<Uint32>(4),
      height = m.alloc<Uint32>(4),
      count = m.alloc<Size>(sizeOf<Size>()),
      value = m.view(text, _qrMessageBytes);
  final code = _api.citizensdk_qr_image_encode_text(
    value.data,
    value.len,
    _u32(scale),
    nullptr,
    0,
    width,
    height,
    count,
  );
  if (code != 6) {
    _imageStatus(code);
    throw _failure(9);
  }
  if (count.value < 1 ||
      count.value > 16 * 1024 * 1024 ||
      width.value * height.value != count.value) {
    throw _failure(9);
  }
  final size = count.value,
      w = width.value,
      h = height.value,
      out = m.alloc<Uint8>(size);
  _imageStatus(
    _api.citizensdk_qr_image_encode_text(
      value.data,
      value.len,
      scale,
      out,
      size,
      width,
      height,
      count,
    ),
  );
  if (count.value != size || width.value != w || height.value != h) {
    throw _failure(9);
  }
  return CitizenQrImage(width: w, height: h, luminance: out.asTypedList(size));
}

final class CitizenQrReview {
  CitizenQrReview._(
    this._sdk,
    this._result,
    this.document,
    this.palletName,
    this.callName,
    this.callArguments,
  );
  final CitizenSdk _sdk;
  final int _result;
  bool _released = false, _submitted = false;
  final CitizenQrDocument document;
  final String palletName;
  final String callName;
  final String callArguments;
  String get requestId => document.requestId!;
  String get signerAccountId => document.signerAccountId!;
  int get expiresAt => document.expiresAt!;
  Future<void> release() async {
    if (_released) {
      return;
    }
    if (!_sdk._closed && !_sdk._detached) {
      _status(_api.citizensdk_result_release(_result));
    }
    _released = true;
    _sdk._forget(release);
  }
}

final class CitizenQrCapture {
  CitizenQrCapture._(
    this._sdk,
    this._id,
    this.textureId,
    this._preview,
    this._purpose,
  ) {
    _events = _sdk.events.listen((event) {
      if (event is! CitizenSdkQrCaptureEvent ||
          event.resourceId != _id ||
          _closed) {
        return;
      }
      if (event.preview != null) {
        _preview = event.preview!;
        _previews.add(_preview);
      }
      if (event.progress != null) {
        _progress.add(event.progress!);
      }
      if (event.result != null && !_closingRequested) {
        if (event.result!.purpose != _purpose) {
          _errors.add(
            const CitizenSdkException(
              code: CitizenSdkErrorCode.integrity,
              message: '采集用途与资源不一致',
            ),
          );
          unawaited(close());
        } else {
          _results.add(event.result!);
        }
      }
      if (event.error != null) {
        _errors.add(event.error!);
      }
      if (event.closed) {
        unawaited(
          close().catchError((Object error) {
            if (!_closed && error is CitizenSdkException) {
              _errors.add(error);
            }
          }),
        );
      }
    });
    _sdk._remember(close);
    if (_sdk._resourceClosed(_id)) {
      unawaited(close());
    }
  }
  final CitizenSdk _sdk;
  final String _id;
  final CitizenQrScanPurpose _purpose;
  final int textureId;
  CitizenQrPreview _preview;
  CitizenQrPreview get preview => _preview;
  final _results = StreamController<CitizenQrScanResult>.broadcast();
  final _errors = StreamController<CitizenSdkException>.broadcast();
  final _previews = StreamController<CitizenQrPreview>.broadcast();
  final _progress = StreamController<int>.broadcast();
  late final StreamSubscription<CitizenSdkEvent> _events;
  bool _closed = false;
  bool _closingRequested = false;
  Future<void>? _closing;
  Stream<CitizenQrScanResult> get results => _results.stream;
  Stream<CitizenSdkException> get errors => _errors.stream;
  Stream<CitizenQrPreview> get previewChanges => _previews.stream;
  Stream<int> get progressChanges => _progress.stream;
  Future<void> setTorch(bool enabled) async {
    await _sdk._resource('setQrCaptureTorch', [_id, enabled]);
  }

  Future<void> pause() async {
    await _sdk._resource('pauseQrCapture', [_id]);
  }

  Future<void> resume() async {
    if (_closingRequested) {
      throw const CitizenSdkException(
        code: CitizenSdkErrorCode.cancelled,
        message: '采集资源已关闭',
      );
    }
    await _sdk._resource('resumeQrCapture', [_id]);
  }

  Future<void> close() {
    if (_closed) {
      return Future<void>.value();
    }
    _closingRequested = true;
    return _closing ??= _close();
  }

  Future<void> _close() async {
    try {
      if (!_sdk._closed) {
        await _sdk._resource('closeQrCapture', [_id]);
      }
      _closed = true;
      _sdk._forget(close);
      _sdk._acknowledge(_id);
      await _events.cancel();
      // 暂停的宿主Stream订阅不能阻塞已真实排空的相机/纹理释放。 / Paused host Stream subscriptions must not block release of camera/texture resources that have actually drained.
      unawaited(_results.close());
      unawaited(_errors.close());
      unawaited(_previews.close());
      unawaited(_progress.close());
    } on Object {
      _closing = null;
      rethrow;
    }
  }
}

final class CitizenSdkPrivateKey {
  CitizenSdkPrivateKey._(this._sdk, this._id) {
    _events = _sdk.events.listen((event) {
      if (event is CitizenSdkPrivateKeyClosed && event.resourceId == _id) {
        _closeRequested = true;
        _bytes?.fillRange(0, _bytes!.length, 0);
        unawaited(
          close().catchError((Object _) {
            /* 调用方仍可重试close，秘密已经清零。 / The caller can still try to close again, and the secret has been cleared. */
          }),
        );
      }
    });
    _sdk._remember(close);
    if (_sdk._resourceClosed(_id)) {
      _closeRequested = true;
      unawaited(
        close().catchError((Object _) {
          /* 原生关闭早于资源接管。 / Native shutdown predes resource takeover. */
        }),
      );
    }
  }
  final CitizenSdk _sdk;
  final String _id;
  final Completer<void> _closed = Completer<void>();
  Future<Uint8List>? _revealing;
  Future<void>? _closing;
  Uint8List? _bytes;
  bool _closeRequested = false;
  late final StreamSubscription<CitizenSdkEvent> _events;
  Future<void> get closed => _closed.future;
  Future<Uint8List> reveal() {
    if (_closeRequested || _revealing != null) {
      return Future<Uint8List>.error(
        const CitizenSdkException(
          code: CitizenSdkErrorCode.invalidState,
          message: '私钥资源只允许一次显式查看',
        ),
      );
    }
    return _revealing = _reveal();
  }

  Future<Uint8List> _reveal() async {
    final value = await _sdk._resource('revealPrivateKey', [_id]);
    if (value.length != 1 || value[0] is! Uint8List) {
      throw _failure(9);
    }
    final raw = value[0]! as Uint8List;
    try {
      if (_closeRequested) {
        throw const CitizenSdkException(
          code: CitizenSdkErrorCode.cancelled,
          message: '私钥显示已取消',
        );
      }
      if (raw.length != 32) {
        throw const CitizenSdkException(
          code: CitizenSdkErrorCode.decode,
          message: '私钥显示结果长度无效',
        );
      }
      _bytes = Uint8List.fromList(raw);
      return _bytes!.asUnmodifiableView();
    } finally {
      raw.fillRange(0, raw.length, 0);
    }
  }

  Future<void> close() {
    if (_closed.isCompleted) {
      return _closed.future;
    }
    return _closing ??= _close();
  }

  Future<void> _close() async {
    _closeRequested = true;
    _bytes?.fillRange(0, _bytes!.length, 0);
    try {
      if (!_sdk._closed) {
        await _sdk._resource('closePrivateKey', [_id]);
      }
      try {
        await _revealing;
      } on Object {
        /* 已请求关闭，不再显示迟到结果。 / It has been requested to be closed, and the late result will no longer be displayed. */
      }
      _bytes?.fillRange(0, _bytes!.length, 0);
      _sdk._forget(close);
      _sdk._acknowledge(_id);
      await _events.cancel();
      _closed.complete();
    } on Object {
      _closing = null;
      rethrow;
    }
  }

  @override
  String toString() => 'CitizenSdkPrivateKey(redacted)';
}

/// 同一热账户的统一扫码签名会话。准备仅审阅公开数据；sign只在用户明确确认后调用。
/// Unified incoming QR signing session. Preparation reads public facts; callers invoke sign only after user confirmation.
final class CitizenQrSigningSession {
  CitizenQrSigningSession._(
    this._sdk,
    this._request,
    this.accountId,
    this._translate,
  ) {
    _sdk._requireOpen();
    _sdk._remember(close);
    ready = _prepare();
  }
  final CitizenSdk _sdk;
  final CitizenQrDocument _request;
  final String accountId;
  final protocol.ReviewTranslation? _translate;
  String _text(String copy) => _translate?.call(copy, const []) ?? copy;
  late final Future<protocol.OfflineSignVerification> ready;
  protocol.OfflineSignVerification? _review;
  CitizenQrDocument? _canonical;
  CitizenSdkOperation<Object?>? _active;
  bool _closed = false, _submitted = false;
  Future<void>? _closeFuture;
  static final _claims = Expando<Map<String, int>>();

  void _ensureCurrent() {
    _sdk._requireOpen();
    if (_closed) {
      throw _failure(22, _text('扫码签名已取消'));
    }
    final expires = _canonical?.expiresAt ?? _request.expiresAt;
    final now = DateTime.now().millisecondsSinceEpoch ~/ 1000;
    if (expires == null || expires <= now || expires - now > 300) {
      throw _failure(17, _text('签名请求已过期，请重新扫描'));
    }
  }

  protocol.SignReviewRequest _input(CitizenQrDocument document) =>
      protocol.SignReviewRequest(
        action: document.action!,
        payloadBytes: document.reviewPayload!,
        signerAccountId: document.signerAccountId ?? '',
        expiresAt: document.expiresAt,
        requestId: document.requestId,
        algorithmHint: document.algorithmHint!,
      );

  Future<protocol.OfflineSignVerification> _prepare() async {
    try {
      _ensureCurrent();
      final document = await _sdk.parseQr(_request.canonicalText);
      _canonical = document;
      if (document.kind != CitizenQrKind.signRequest ||
          document.action == null ||
          document.reviewPayload == null) {
        throw _failure(1, _text('请扫描签名请求二维码'));
      }
      _ensureCurrent();
      final wallet = await _account();
      if (wallet.signMode != CitizenWalletSignMode.hot) {
        throw _failure(3, _text('所选账户没有本机签名私钥'));
      }
      final countries = CitizenSdk.networks();
      protocol.ReviewNetwork? byGenesis(String? hash) {
        if (hash == null) {
          return null;
        }
        for (final country in countries) {
          if (country.genesisHash == hash) {
            return country;
          }
        }
        return null;
      }

      final context = protocol.ReviewContext(
        networkByGenesis: byGenesis,
        encodeAddress: protocol.encodeCc58Address,
        translate: _translate,
      );
      final review = protocol.QrReviewService(
        context: context,
      ).verifyPayload(_input(document), accountId: accountId);
      if (!review.canSign) {
        throw _failure(16, review.rejectReason ?? _text('签名请求已拒绝'));
      }
      _ensureCurrent();
      final decoded = review.decoded;
      _review = protocol.OfflineSignVerification(
        status: review.status,
        actionLabel: review.actionLabel,
        rejectReason: review.rejectReason,
        network: review.network,
        recipientNetwork: review.recipientNetwork,
        decoded: decoded == null
            ? null
            : protocol.DecodedPayload(
                action: decoded.action,
                summary: decoded.summary,
                fields: Map.unmodifiable(decoded.fields),
                reviewFields: Map.unmodifiable(decoded.reviewFields),
              ),
      );
      return _review!;
    } catch (_) {
      await close();
      rethrow;
    } finally {
      _active = null;
    }
  }

  Future<CitizenWalletStateAccount> _account() async {
    final operation = _sdk.getWalletState();
    _active = operation;
    final state = await operation.result;
    _ensureCurrent();
    for (final account in state.accounts) {
      if (account.accountId == accountId) {
        return account;
      }
    }
    throw _failure(7, _text('此签名请求的账户不在本机'));
  }

  List<(String, String)> get reviewEntries {
    final review = _review ?? (throw _failure(3, _text('签名审阅尚未完成')));
    final prefix = review.network?.cc58Format;
    final signer = prefix == null
        ? accountId
        : protocol.encodeCc58Address([
            for (var i = 2; i < 66; i += 2)
              int.parse(accountId.substring(i, i + 2), radix: 16),
          ], prefix);
    final result = <(String, String)>[(_text('签名账户'), signer)];
    for (final field
        in review.decoded?.reviewFields.entries ??
            const <MapEntry<String, String>>[]) {
      final label = protocol.GeneratedQrActionRegistry.fieldLabelForKey(
        field.key,
      );
      if (label == null) {
        throw _failure(9, _text('签名字段缺少中文名称'));
      }
      var value = field.value;
      final network = field.key == 'recipient_account_id'
          ? review.recipientNetwork ?? review.network
          : review.network;
      if (field.key == 'approve') {
        value = _text(value == 'true' ? '赞成' : '反对');
      }
      if ((field.key == 'account_id' || field.key.endsWith('_account_id')) &&
          RegExp(r'^0x[0-9a-f]{64}$').hasMatch(value) &&
          network?.cc58Format != null) {
        value = protocol.encodeCc58Address([
          for (var i = 2; i < 66; i += 2)
            int.parse(value.substring(i, i + 2), radix: 16),
        ], network!.cc58Format!);
      }
      result.add((_text(label), value));
    }
    return List.unmodifiable(result);
  }

  Future<CitizenQrSigned> sign() async {
    await ready;
    _ensureCurrent();
    if (_submitted) {
      throw _failure(8, _text('该签名请求已处理'));
    }
    _submitted = true;
    final document = _canonical!;
    final wallet = await _account();
    if (wallet.signMode != CitizenWalletSignMode.hot) {
      throw _failure(3, _text('所选账户没有本机签名私钥'));
    }
    try {
      final claims = _claims[_sdk] ??= <String, int>{};
      final now = DateTime.now().millisecondsSinceEpoch ~/ 1000;
      claims.removeWhere((_, expires) => expires <= now);
      if (claims.containsKey(document.requestId)) {
        throw _failure(8, _text('该签名请求已处理'));
      }
      if (claims.length >= 1024) {
        throw _failure(19, _text('扫码签名会话已满'));
      }
      claims[document.requestId!] = document.expiresAt!;
      final bytes = protocol.qrSigningBytes(
        _input(document),
        accountId: accountId,
      );
      final signature = await _signBytes(accountId, bytes, document.action!);
      if (!_input(document).acceptsAlgorithm(signature.length == 64 ? 1 : 2)) {
        throw _failure(8, _text('签名算法与二维码要求不一致'));
      }
      _ensureCurrent();
      String? currentId;
      Uint8List? currentSignature;
      if (document.action == protocol.QrActions.citizenRebind) {
        final template =
            protocol.PayloadDecoder.readCidRebindAuthorizationTemplate(
              document.reviewPayload!,
            );
        final candidate = template?.currentAccountId;
        if (candidate != null) {
          final operation = _sdk.getWalletState();
          _active = operation;
          final state = await operation.result;
          _ensureCurrent();
          if (state.accounts.any(
            (account) =>
                account.accountId == candidate &&
                account.signMode == CitizenWalletSignMode.hot,
          )) {
            final accountBytes = Uint8List.fromList([
              for (var i = 2; i < 66; i += 2)
                int.parse(accountId.substring(i, i + 2), radix: 16),
            ]);
            final payload =
                template!.materialize(accountBytes) ??
                (throw _failure(9, _text('换绑授权模板无效')));
            final current = protocol.SignReviewRequest(
              action: protocol.QrActions.cidRebind,
              payloadBytes: payload,
              signerAccountId: candidate,
              expiresAt: document.expiresAt,
              requestId: document.requestId,
            );
            final proof = await _signBytes(
              candidate,
              protocol.qrSigningBytes(current, accountId: candidate),
              protocol.QrActions.cidRebind,
            );
            if (proof.length == 64) {
              currentId = candidate;
              currentSignature = proof;
            }
          }
        }
      }
      _ensureCurrent();
      final response = await _sdk.encodeDocument(
        CitizenQrContent.signResponse(
          requestId: document.requestId!,
          expiresAt: BigInt.from(document.expiresAt!),
          signerAccountId: accountId,
          signature: signature,
          currentAccountId: currentId,
          currentAccountSignature: currentSignature,
        ),
      );
      _ensureCurrent();
      return CitizenQrSigned(
        canonicalText: response.canonicalText,
        requestId: document.requestId!,
        signerAccountId: accountId,
        signature: signature,
        signRequest: document.canonicalText,
      );
    } finally {
      _active = null;
    }
  }

  Future<Uint8List> _signBytes(
    String account,
    Uint8List bytes,
    int action,
  ) async {
    _ensureCurrent();
    final operation = _sdk.beginSigning(
      CitizenSigningIntent(
        accountId: account,
        payload: bytes,
        // Runtime hash-only载荷已经是最终待签摘要；普通链交易仍只转换一次。
        // Runtime hash-only payloads are final signing digests; transform ordinary chain reviews once.
        transform:
            protocol.QrActions.isChainAction(action) &&
                !protocol.QrActions.isRuntimeHashOnly(action)
            ? CitizenSigningTransform.substrateSigningPayload()
            : CitizenSigningTransform.raw(),
        opaqueAction: action,
        externalSignerTransport: CitizenExternalSignerTransport.qrV1,
        ttlSeconds:
            _canonical!.expiresAt! -
            DateTime.now().millisecondsSinceEpoch ~/ 1000,
      ),
    );
    _active = operation;
    final result = await operation.result;
    if (result is CitizenExternalSigningPending) {
      await _sdk.cancelSigning(result.sessionId);
      throw _failure(3, _text('所选账户没有本机签名私钥'));
    }
    return Uint8List.fromList((result as CitizenSigningCompleted).signature);
  }

  Future<void> close() => _closeFuture ??= () async {
    _closed = true;
    final operation = _active;
    if (operation != null) {
      await operation.cancel();
      try {
        await operation.result;
      } on Object {
        /* 原操作交付自己的错误。 / Original operation owns its error. */
      }
    }
    _sdk._forget(close);
  }();
}

extension CitizenQrSigning on CitizenSdk {
  CitizenQrSigningSession openQrSigning(
    CitizenQrDocument request, {
    required String accountId,
    protocol.ReviewTranslation? translate,
  }) => CitizenQrSigningSession._(this, request, accountId, translate);
}
