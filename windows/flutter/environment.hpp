// 定义Windows原生身份、资源路径和窗口观察的环境接口。 / Define the environment interface of Windows native identity, resource path and window observation.

#ifndef WINDOWS_ENVIRONMENT_HPP
#define WINDOWS_ENVIRONMENT_HPP

#include <windows.h>

#include <filesystem>
#include <memory>
#include <string>

#include "../../core/cpp/environment.hpp"

namespace citizen_sdk::flutter {

// 原生装配输入，不是 channel 参数。应用身份只来自已批准的编译声明。 / Native assembly input, not channel parameters. The application identity only comes from the approved compilation declaration.
struct Inputs final {
  std::filesystem::path executable;
  std::filesystem::path user_data;
  std::string application_id;
};

struct OpenEnvironment final {
  Config config;
  // 仅保持 HWND 销毁观察者，不延长操作系统窗口寿命；Host 再次验证并接管观察。 / Only keep HWND destroys the observer and does not extend the life of the operating system window; Host verifies again and takes over the observation.
  std::shared_ptr<void> ui_parent_lease;
};

class Environment final {
 public:
  explicit Environment(HWND view);
  ~Environment();
  Environment(const Environment &) = delete;
  Environment &operator=(const Environment &) = delete;

  OpenEnvironment open(uint32_t modules = CITIZENSDK_MODULE_FULL) const;
  // 私有原生夹具入口，复用同一窗口/路径检查；正式注册只传递模块选择。 / Private native fixtures entrance, reuse the same window/path check; official registration only passes module selection.
  OpenEnvironment open(const Inputs &inputs,
                       uint32_t modules = CITIZENSDK_MODULE_FULL) const;
  void detach() noexcept;
  static Config resolve(const Inputs &inputs,
                        uint32_t modules = CITIZENSDK_MODULE_FULL);

 private:
  struct State;
  std::shared_ptr<State> state_;
};

}  // namespace citizen_sdk::flutter
#endif
