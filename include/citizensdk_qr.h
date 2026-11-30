// 声明二维码图像编解码的C接口及输入跨度和字节输出合同。 / Declare the C interface and input span and byte output contract for QR code image coding and decoding.

#ifndef CITIZENSDK_QR_H
#define CITIZENSDK_QR_H

#include <stddef.h>
#include <stdint.h>

#if defined(__GNUC__) || defined(__clang__)
#define CITIZENSDK_QR_API __attribute__((visibility("default")))
#else
#define CITIZENSDK_QR_API
#endif

#ifdef __cplusplus
extern "C" {
#endif

/** 固定32位C ABI状态；避免C enum底层类型由编译器决定。 / Fix the 32-bit C ABI state; avoid the underlying type of C enum being determined by the compiler. */
typedef int32_t citizensdk_qr_image_status_t;
#define CITIZENSDK_QR_IMAGE_OK 0
#define CITIZENSDK_QR_IMAGE_INVALID_ARGUMENT 1
#define CITIZENSDK_QR_IMAGE_CAPACITY_EXCEEDED 2
#define CITIZENSDK_QR_IMAGE_NO_CODE 3
#define CITIZENSDK_QR_IMAGE_MULTIPLE_CODES 4
#define CITIZENSDK_QR_IMAGE_INVALID_UTF8 5
#define CITIZENSDK_QR_IMAGE_BUFFER_TOO_SMALL 6
#define CITIZENSDK_QR_IMAGE_LIBRARY_ERROR 7

/**
 * 从单平面 8 位亮度图像识别唯一 QR Code Model 2。 / Identify the unique QR Code Model 2 from the single-plane 8-bit brightness image.
 *
 * `row_stride` 可以大于 `width`，但不得越过 `data_size`。输出不附加 NUL 终止字节； / `row_stride` can be greater than `width`, but must not cross `data_size`. The output does not attach NUL termination bytes;
 * 原文中的嵌入 NUL 由准确长度保留。失败时清零输出长度，不改写输出缓冲。 / Preserve embedded NUL bytes in the original text through exact lengths. On failure, set the output length to zero without modifying the output buffer.
 * `output == NULL && output_capacity == 0` 可先查询 `output_size`。 / `output == NULL && output_capacity == 0` can query `output_size` first.
 */
CITIZENSDK_QR_API citizensdk_qr_image_status_t
citizensdk_qr_image_decode_luminance(
    const uint8_t *data, size_t data_size, uint32_t width, uint32_t height,
    uint32_t row_stride, uint8_t *output, size_t output_capacity,
    size_t *output_size);

/** SDK内部多码结果：小端u32数量，随后逐个小端u32字节长度和UTF-8原文。 / SDK internal multi-code results: the number of small-end u32, followed by the small-end u32 byte length and the original text of UTF-8.
 * 最多64个码，每码最多2331字节；不暴露图像库对象或添加QR_V1字段。 / Up to 64 codes, up to 2331 bytes per code; do not expose image library objects or add QR_V1 fields.
 * 参数/输出所有权与单码入口相同，未识别返回NO_CODE，失败不部分写输出。 / The ownership of the parameter/output is the same as that of the single code entrance. If it is not recognized, NO_CODE will be returned. If it fails, the output will not be partially written. */
CITIZENSDK_QR_API citizensdk_qr_image_status_t
citizensdk_qr_image_decode_luminance_all(
    const uint8_t *data, size_t data_size, uint32_t width, uint32_t height,
    uint32_t row_stride, uint8_t *output, size_t output_capacity,
    size_t *output_size);

/**
 * 把 UTF-8 文本编码为纠错等级 M、含 quiet zone 的 QR Code Model 2 亮度图。 / Encode the UTF-8 text into a QR Code Model 2 brightness map with error correction level M and quiet zone.
 *
 * `scale` 固定允许 1..16。成功时像素为 8 位灰度；查询调用仍返回最终宽、高和字节数。 / `scale` fixed permission 1..16. When successful, the pixel is 8-bit grayscale; the query call still returns the final width, height and number of bytes.
 */
CITIZENSDK_QR_API citizensdk_qr_image_status_t
citizensdk_qr_image_encode_text(
    const uint8_t *text, size_t text_size, uint32_t scale, uint8_t *output,
    size_t output_capacity, uint32_t *output_width, uint32_t *output_height,
    size_t *output_size);

/** 返回实际链接的 ZXing-C++ 版本，只用于版本核验。 / Return the ZXing-C++ version of the actual link, which is only for version verification. */
CITIZENSDK_QR_API const char *citizensdk_qr_image_zxing_version(void);



#ifdef __cplusplus
}
#endif

#undef CITIZENSDK_QR_API

#endif
