// 声明Linux随包链资产的持有和读取接口。 / Declare the holding and reading interface of Linux package chain assets.

#ifndef LINUX_HOST_HPP
#define LINUX_HOST_HPP

#include <filesystem>
#include "../../core/cpp/input.hpp"

namespace citizen_sdk::linux {

struct Assets final {
  Bytes network_config;

  static Assets load(const std::filesystem::path &root,const std::string &country);
};

}  // namespace citizen_sdk::linux

#endif
