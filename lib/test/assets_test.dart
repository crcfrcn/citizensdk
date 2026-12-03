// 验证Flutter链信任资产闭集及启动清单公开协议。 / Verify the Flutter chain trust asset closed set and start the list public agreement.

// 主包测试位于lib/test，测试依赖沿用pubspec的dev_dependencies，不进入运行依赖。 / The master packet test is located in lib/test, and the test dependency follows the dev_dependencies of pubspec, and does not enter the running dependency.
// ignore_for_file: depend_on_referenced_packages

import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

// Flutter 只验证安装包资产投影；信任验证、#0 锚和运行时注入由原生 Core 测试覆盖。 / Flutter only verifies the installation package asset projection; trust verification, #0 anchor and runtime injection are covered by native Core tests.
void main() {
  test('Flutter安装包包含195国单文件，CN保留冻结锚，其余禁用', () async {
    const root = 'chains';
    expect(Directory('assets').existsSync(), isFalse);
    final files = Directory(root).listSync();
    expect(files.length, 195);
    final countries = <String>{};
    for (final file in files) {
      final name = file.uri.pathSegments.last;
      expect(name, matches(r'^citizenchain-[a-z]{2}\.json$'));
      final spec = jsonDecode(await File(file.path).readAsString()) as Map<String, dynamic>;
      final properties = spec['properties'] as Map<String, dynamic>;
      final country = properties['countryCode'] as String;
      expect(countries.add(country), isTrue);
      expect(name, 'citizenchain-${country.toLowerCase()}.json');
      expect(spec['id'], 'citizenchain-${country.toLowerCase()}');
      expect(properties['enabled'], country == 'CN');
      if (country != 'CN') {
        expect(properties['status'], '待完善');
        expect(spec['genesis'], isNull);
        expect(properties['cc58Format'], isNotNull);
        continue;
      }
      expect(spec['protocolId'], 'citizenchain-cn');
      expect(properties['genesisHash'], '0x18847a5dfd263272f2e7727836fe6582f8c4463ff48609df7b96d5e4d9dd24dd');
      expect(spec['genesis']['runtimeGenesis']['code'], startsWith('0x'));
      expect(
        spec['genesis']['runtimeGenesis']['patch'],
        isA<Map<String, Object?>>(),
      );
      expect(spec.keys.first, 'description');
      expect(spec['lightSyncState']['finalizedBlockHeader'], isNotEmpty);
      expect(spec['lightSyncState']['grandpaAuthoritySet'], isNotEmpty);
      expect(properties['cc58Format'], 2027);
      expect(properties['tokenSymbol'], 'GMB');
      expect(properties['tokenDecimals'], 2);
      final nodes = (spec['bootNodes'] as List).cast<String>();
      expect(nodes, isNotEmpty);
      expect(nodes.toSet().length, nodes.length);
      for (final node in nodes) {
        expect(node, matches(r'^/(dns|dns4|dns6)/[^/]+/tcp/[0-9]+/wss/p2p/[^/]+$'));
      }
    }
    expect(File('pubspec.yaml').readAsStringSync(), contains('- chains/'));
  });

  test('金标metadata来源指向同目录真实文件及JSON字段', () {
    for (final name in ['balance.json', 'transfer.json']) {
      final vector =
          jsonDecode(File('core/tests/$name').readAsStringSync())
              as Map<String, dynamic>;
      final source = vector['source'] as Map<String, dynamic>;
      final reference = (source['runtime_metadata'] as String).split('#');
      final metadata = File('core/tests/${reference.first}');
      expect(metadata.existsSync(), isTrue, reason: name);
      expect(metadata.lengthSync(), greaterThan(0), reason: name);
      if (reference.length == 2) {
        final fields =
            jsonDecode(metadata.readAsStringSync()) as Map<String, dynamic>;
        expect(fields.containsKey(reference[1]), isTrue, reason: name);
      }
    }
  });

  test('启动清单 fixture 保持服务端共同消费的原有 wire 合同', () async {
    final wire =
        jsonDecode(await File('core/tests/abi/bootstrap.json').readAsString())
            as Map<String, dynamic>;
    expect(wire['schema'], 'citizensdk.chain.bootstrap');
    final spec =
        jsonDecode(await File('chains/citizenchain-cn.json').readAsString())
            as Map<String, dynamic>;
    final chain = wire['chain'] as Map<String, dynamic>;
    chain.addAll({
      'chain_id': spec['id'],
      'protocol_id': spec['protocolId'],
      'genesis_hash': spec['properties']['genesisHash'],
      'state_root': '0x${((spec['lightSyncState'] as Map<String, dynamic>)['finalizedBlockHeader'] as String).substring(68, 132)}',
      'cc58_format': spec['properties']['cc58Format'],
      'token_symbol': spec['properties']['tokenSymbol'],
      'token_decimals': spec['properties']['tokenDecimals'],
    });
    expect(chain['genesis_hash'], spec['properties']['genesisHash']);
    expect(
      chain['state_root'],
      '0x${((spec['lightSyncState'] as Map<String, dynamic>)['finalizedBlockHeader'] as String).substring(68, 132)}',
    );
    final client = wire['light_client'] as Map<String, dynamic>;
    expect(client['api_is_truth'], isFalse);
    expect(client['truth_source'], 'p2p_finalized_storage');
    expect(
      (wire['security'] as Map<String, dynamic>).values,
      everyElement(isFalse),
    );
  });
}
