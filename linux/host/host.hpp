// 声明Linux随包链资产的持有和读取接口。

#ifndef LINUX_HOST_HPP
#define LINUX_HOST_HPP

#include <filesystem>
#include "../../core/cpp/input.hpp"

namespace citizen_sdk::linux {

struct Assets final {
  Bytes manifest;
  Bytes chain_spec;
  Bytes light_sync_state;

  static Assets load(const std::filesystem::path &root);
};

}  // namespace citizen_sdk::linux

#endif
