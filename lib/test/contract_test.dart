// 验证唯一Dart主库的公开接口及第一方源码布局。 / Verify the public interface and first-party source code layout of the unique Dart main library.

// ignore_for_file: depend_on_referenced_packages

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

void main() {
  test('主库只公开同一Sdk，旧包装实现和旧包根已删除', () {
    for (final name in [
      'ffi',
      'types',
      'store',
      'qr',
      'sign',
      'net',
      'test',
      'tests',
    ]) {
      expect(Directory(name).existsSync(), isFalse, reason: name);
    }
    for (final name in [
      'lib/platform/ffi.dart',
      'lib/platform/result.dart',
      'lib/platform/citizen_sdk_platform.dart',
      'lib/platform/citizen_sdk_flutter_sessions.dart',
      'lib/platform/citizen_sdk_flutter_codec.dart',
      'include/citizen_sdk.hpp',
      'darwin/src/CitizenSDKNative.swift',
      'darwin/src/CitizenSDK-Bridging-Header.h',
      'android/src/CitizenSdkNative.kt',
    ]) {
      expect(File(name).existsSync(), isFalse, reason: name);
    }
    final library = File('lib/citizen_sdk.dart').readAsStringSync();
    expect(library, contains("part 'api/sdk.dart'"));
    final sources = Directory('lib')
        .listSync(recursive: true)
        .whereType<File>()
        .where(
          (f) => f.path.endsWith('.dart') && !f.path.startsWith('lib/test/'),
        )
        .map((f) => f.readAsStringSync())
        .join();
    for (final name in [
      'CitizenSdkPlatform',
      'CitizenSdkFlutterSessions',
      'CitizenSdkFlutterCodec',
      'FfiCitizenSdkPlatform',
      'CitizenChain {',
      'CitizenSdkWallet {',
    ]) {
      expect(sources.contains(name), isFalse, reason: name);
    }
  });
  test('第一方源码目录不超过三级，lib仅保留一级功能目录', () {
    const excluded = {
      '.git',
      '.github', // GitHub工具配置在下方按四个平台工作流单独检查。 / Check the four platform workflows separately below.
      'target',
      'build',
      '.dart_tool',
      '.gradle',
      'node_modules',
      'Pods',
      'smoldot',
      '.DS_Store',
    };
    const fixedNames = {
      'Cargo.toml', 'Cargo.lock', 'CMakeLists.txt', 'AndroidManifest.xml',
      'analysis_options.yaml',
      'PrivacyInfo.xcprivacy', 'Package.swift', 'citizen_sdk.podspec',
      'citizen_sdk.dart', 'citizen_sdk_plugin.h', 'citizensdk.h',
      'citizensdk_types.h', 'citizensdk_host.h', 'citizensdk_qr.h', 'citizensdk_dart.h',
      'README.md',
      'CitizenSDK.md', 'LICENSE', 'LICENSE-MIT', 'LICENSE-GPL-3.0',
      '.pubignore', '.gitignore', '.gitattributes',
    };
    void visit(Directory at, int level) {
      final children = at.listSync(followLinks: false).where((entry) {
        final name = entry.uri.pathSegments.where((v) => v.isNotEmpty).last;
        return !excluded.contains(name);
      }).toList();
      expect(children.length, greaterThanOrEqualTo(2), reason: at.path);
      for (final entry in children) {
        final name = entry.uri.pathSegments.where((v) => v.isNotEmpty).last;
        if (excluded.contains(name)) continue;
        if (entry is File && !fixedNames.contains(name) && !(at.path == './chains' && RegExp(r'^citizenchain-[a-z]{2}\.json$').hasMatch(name))) {
          final stem = name.split('.').first;
          expect(RegExp(r'^[a-z]+(?:_test)?$').hasMatch(stem), isTrue,
              reason: entry.path);
        }
        if (entry is Directory) {
          expect(RegExp(r'^(?:[a-z]+|[0-9]+)$').hasMatch(name), isTrue, reason: entry.path);
          expect(level + 1, lessThanOrEqualTo(3), reason: entry.path);
          visit(entry, level + 1);
        }
      }
    }

    final workflows =
        Directory('.github/workflows')
            .listSync(followLinks: false)
            .map(
              (entry) => entry.uri.pathSegments.where((v) => v.isNotEmpty).last,
            )
            .toList()
          ..sort();
    expect(workflows, ['android.yml', 'apple.yml', 'linuxarm.yml', 'windows.yml']);
    visit(Directory('.'), 0);
    for (final name in ['api', 'models', 'platform']) {
      expect(Directory('lib/test/$name').existsSync(), isFalse);
    }
    final directories = Directory('lib')
        .listSync(followLinks: false)
        .whereType<Directory>()
        .map((entry) => entry.uri.pathSegments.where((v) => v.isNotEmpty).last)
        .toList()
      ..sort();
    expect(directories, ['api', 'models', 'platform', 'test']);
    for (final name in directories) {
      expect(Directory('lib/$name').listSync(followLinks: false).whereType<Directory>(), isEmpty);
    }
    for (final name in ['api_test.dart', 'contract_test.dart', 'models_test.dart', 'bind_test.dart', 'ffi_test.dart', 'fixture.dart', 'assets_test.dart', 'build.test.mjs', 'cpp.cc']) {
      expect(File('lib/test/$name').existsSync(), isTrue, reason: name);
    }
  });
}
