// 声明Flutter官方注册器使用的Windows插件注册入口。 / Declare the Windows plug-in registration portal used by the official registrar of Flutter.

#ifndef WINDOWS_PLUGIN_H
#define WINDOWS_PLUGIN_H

#include <flutter_plugin_registrar.h>

#ifdef FLUTTER_PLUGIN_IMPL
#define FLUTTER_PLUGIN_EXPORT __declspec(dllexport)
#else
#define FLUTTER_PLUGIN_EXPORT __declspec(dllimport)
#endif

#ifdef __cplusplus
extern "C" {
#endif

// 仅供 Flutter 官方 generated registrant；不是另一套 Host 或钱包接口。 / Only for Flutter official generated registrant; not another set of Host or wallet interface.
FLUTTER_PLUGIN_EXPORT void CitizenSdkPluginRegisterWithRegistrar(
    FlutterDesktopPluginRegistrarRef registrar);

#ifdef __cplusplus
}
#endif

#endif
