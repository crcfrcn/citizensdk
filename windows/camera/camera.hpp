// 声明Windows相机帧、像素转换、灯光及捕获生命周期接口。 / Declare the Windows camera frame, pixel conversion, lighting and capture lifecycle interface.

#ifndef WINDOWS_CAMERA_HPP
#define WINDOWS_CAMERA_HPP
#include <cstdint>
#include <cstddef>
#include <functional>
#include <memory>
#include <string>
#include <vector>
#include "../../include/citizensdk_types.h"
#include "../../include/citizensdk_host.h"
namespace citizen_sdk::windows {
// 相机输出同帧RGBA8与识别用亮度；不创建预览窗口、不解释QR协议。 / The camera outputs the same frame RGBA8 and recognition brightness; does not create a preview window and does not interpret the QR protocol.
struct QrFrame final {
  uint32_t width{};
  uint32_t height{};
  uint32_t rotation_degrees{};
  std::vector<uint8_t> luminance;
  std::vector<uint8_t> rgba;
};
// 只做平台像素格式/行跨度投影；识别继续由同一ZXing实现，不在此解析二维码。 / Only do platform pixel format/row span projection; recognition continues to be realized by the same ZXing, and the QR code is not resolved here.
QrFrame copy_qr_frame(const uint8_t *data, std::size_t size, uint32_t width,
                      uint32_t height, int64_t stride, bool bgrx);
class QrCamera final {
 public:
  using Frame = std::function<void(QrFrame)>;
  using Failure = std::function<void(citizensdk_error_code_t, std::string)>;
  QrCamera(Frame frame, Failure failure);
  QrCamera(const QrCamera &) = delete;
  QrCamera &operator=(const QrCamera &) = delete;
  ~QrCamera();
  void start();
  // 只对当前实际设备查询/设置torch；不支持时返回事实，不伪造成功。 / Only query/set torch for the current actual device; return the fact when it is not supported, and do not fake success.
  citizensdk_error_code_t set_torch(bool enabled) noexcept;
  // 必须在 SDK 清理 worker 调用：停止真实采集、等待回调和线程排空后返回。 / Call only on the SDK cleanup worker: stop actual capture and return only after callbacks and threads drain.
  void stop() noexcept;
 private:
  struct Impl;
  std::unique_ptr<Impl> impl_;
};

// 采集资源仅协调平台设备与真实回调；不包含窗口、布局、App文案或第二二维码算法。 / The collection of resources only coordinates the platform device with the real callback; it does not include windows, layouts, App copywriting or the second QR code algorithm.
class QrCapture final : public std::enable_shared_from_this<QrCapture> {
 public:
  struct Device {
    std::function<void()> start;
    std::function<void()> stop; // 不抛异常，返回时设备线程与回调必须已排空。 / Do not throw; device threads and callbacks must have drained before return.
    std::function<citizensdk_error_code_t(bool)> torch;
  };
  using Factory = std::function<Device(QrCamera::Frame, QrCamera::Failure)>;
  using Terminal = std::function<void(uint64_t)>;
  QrCapture(citizensdk_handle_t sdk, uint64_t resource_id, uint32_t purpose,
            citizensdk_qr_capture_callbacks_v1_t callbacks, std::shared_ptr<void> owner, Terminal terminal);
  QrCapture(citizensdk_handle_t sdk, uint64_t resource_id, uint32_t purpose,
            citizensdk_qr_capture_callbacks_v1_t callbacks, std::shared_ptr<void> owner, Terminal terminal, Factory factory);
  ~QrCapture();
  void start();
  citizensdk_error_code_t control(uint64_t operation_id, uint32_t action, uint8_t enabled);
  void request_close() noexcept;
  bool closed() const noexcept;
 private:
  struct Impl;
  std::unique_ptr<Impl> impl_;
  void run() noexcept;
  void receive(uint64_t generation, QrFrame frame) noexcept;
  void fail(uint64_t generation, citizensdk_error_code_t code) noexcept;
};
// 有限平台解码：只用OS图像解码器和同一ZXing/Core，不创建临时目录或第二协议实现。 / Limited platform decoding: only use the OS image decoder and the same ZXing/Core, and do not create a temporary directory or a second protocol implementation.
QrFrame decode_qr_image_pixels(citizensdk_bytes_view_t encoded);
std::vector<uint8_t> decode_qr_image_documents(citizensdk_handle_t sdk,
                                             citizensdk_bytes_view_t encoded, uint32_t purpose);
}  // namespace citizen_sdk::windows
#endif
