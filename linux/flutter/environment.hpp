// 定义Linux Flutter原生装配输入、资源路径和宿主环境接口。 / Define Linux Flutter native assembly input, resource path and host environment interface.

#ifndef LINUX_ENVIRONMENT_HPP
#define LINUX_ENVIRONMENT_HPP

#include <gtk/gtk.h>

#include <filesystem>
#include <memory>
#include <string>
#include <thread>

#include "../../core/cpp/environment.hpp"

namespace citizen_sdk::flutter {

// 环境参数只在原生装配层存在，不能通过公共 channel 覆盖身份、路径或窗口。
// Native-only environment values. No platform-channel method accepts this
// structure, an application identifier, a filesystem path or a GTK pointer.
struct Inputs {
  std::filesystem::path executable;
  std::filesystem::path user_data;
  std::string application_id;
};

// Host 安装自己的弱引用前，保持临时父对象强引用存活。Sessions 必须在捕获的 UI 线程构造 Host，之后才能释放这个短时、仅原生使用的快照。
// Keep the temporary strong parent reference alive until Host has installed
// its own weak reference. Sessions must construct Host on the captured UI
// thread before releasing this short-lived native-only snapshot.
struct OpenEnvironment {
  Config config;
  std::shared_ptr<void> ui_parent_lease;
};

class Environment final {
 public:
  explicit Environment(GtkWidget *view);
  ~Environment();
  Environment(const Environment &) = delete;
  Environment &operator=(const Environment &) = delete;

  OpenEnvironment open(uint32_t modules = CITIZENSDK_MODULE_FULL) const;
  void detach() noexcept;

  // Open（）使用的相同验证，只是分开，以便合同测试可以 在不改变全球环境状态的情况下提供原生工艺夹具。
  // The same validation used by open(), separated only so contract tests can
  // supply native process fixtures without altering global environment state.
  static Config resolve(const Inputs &inputs,
                        uint32_t modules = CITIZENSDK_MODULE_FULL);

 private:
  GWeakRef view_{};
  std::thread::id ui_thread_;
  bool detached_ = false;
};

}  // namespace citizen_sdk::flutter

#endif
