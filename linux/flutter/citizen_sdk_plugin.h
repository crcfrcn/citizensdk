// 声明Flutter官方注册器使用的Linux插件注册入口。 / Declare the Linux plug-in registration entrance used by the Flutter official registrar.

#ifndef LINUX_PLUGIN_H
#define LINUX_PLUGIN_H

#include <flutter_linux/flutter_linux.h>

G_BEGIN_DECLS

// 仅供 Flutter 官方 generated registrant 注册通道，不构成第二套 Core ABI。
// Flutter's generated Linux registrant calls this C entry point. It only
// registers the official CitizenSDK v2 channels; it is not another Core ABI.
G_MODULE_EXPORT
void citizen_sdk_plugin_register_with_registrar(FlPluginRegistrar *registrar);

G_END_DECLS

#endif
