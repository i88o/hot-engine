/*
 * hot_engine.h — Hot Engine C ABI 兜底通道声明文件（完整版）
 *
 * 角色说明：
 *   消费端（Kotlin / Python / Java）优先使用 UniFFI 绑定；
 *   本 C ABI 是单独的兜底通道，用于 UniFFI 无法覆盖的平台
 *   （极老平台、嵌入式、非 JVM 脚本宿主等）。
 *
 * 语义速览：
 *   - 错误码：0 = 成功；-1..-7 为负错误码（见 HOT_ENGINE_ERR_* 常量）；
 *   - 详细错误文本通过 hot_engine_last_error 读取；
 *   - hot_engine_call 的输出缓冲区必须用 hot_engine_free_buffer 释放；
 *   - 句柄 hot_engine_new / hot_engine_free 必须配对；
 *   - 所有字符串均为 UTF-8 编码、NUL 结尾；
 *   - 所有函数线程安全级别：句柄级并发调用安全（引擎内部有操作锁），
 *     但同一句柄的 hot_engine_free 只能调用一次且不得与其他调用并发。
 *
 * 典型调用序列：
 *   hot_engine_new(&engine);
 *   hot_engine_load(engine, "coupon", "plugins/coupon/1.0.0/plugin.wasm");
 *   hot_engine_call(engine, "coupon", "health_check", NULL, 0, &out, &out_len);
 *   hot_engine_free_buffer(out, out_len);
 *   hot_engine_reload(engine, "coupon", "plugins/coupon/1.0.1/plugin.wasm",
 *                     "health_check", NULL, 0);
 *   hot_engine_free(engine);
 */
#ifndef HOT_ENGINE_H
#define HOT_ENGINE_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* --------------------------------------------------
 * 错误码常量（与 Rust 侧 hot-engine-cabi 保持一致）
 * -------------------------------------------------- */

#define HOT_ENGINE_OK              0   /* 成功 */
#define HOT_ENGINE_ERR_NULL_ARG   -1   /* 必填指针参数为 NULL */
#define HOT_ENGINE_ERR_INVALID_INPUT -2 /* 参数不合法（空 ID、空路径、非法长度） */
#define HOT_ENGINE_ERR_ALREADY_EXISTS -3 /* 插件已存在（重复加载） */
#define HOT_ENGINE_ERR_NOT_FOUND  -4   /* 插件不存在（未加载 / 已卸载） */
#define HOT_ENGINE_ERR_HEALTH_CHECK -5 /* 健康检查失败（热更候选被拒绝） */
#define HOT_ENGINE_ERR_RUNTIME    -6   /* WASM 运行时错误 */
#define HOT_ENGINE_ERR_INTERNAL   -7   /* 内部错误（panic、锁中毒等） */

/* 引擎句柄（不透明结构，由 hot_engine_new 创建） */
typedef struct HotEngineC HotEngineC;

/* --------------------------------------------------
 * 生命周期
 * -------------------------------------------------- */

/*
 * 创建引擎句柄。
 * 成功时把新句柄写入 *out_handle 并返回 HOT_ENGINE_OK。
 * 失败返回负错误码，*out_handle 保持不变。
 */
int32_t hot_engine_new(HotEngineC **out_handle);

/*
 * 释放引擎句柄。
 * 自动销毁内部 Tokio 运行时与全部已注册插件的 WASM 实例。
 * 只能调用一次；调用后不得再使用该句柄。
 */
int32_t hot_engine_free(HotEngineC *handle);

/* --------------------------------------------------
 * 插件操作
 * -------------------------------------------------- */

/*
 * 加载插件（注册进引擎）。
 * plugin_id / wasm_path 均为 UTF-8 NUL 结尾字符串。
 * 同一 plugin_id 重复加载返回 HOT_ENGINE_ERR_ALREADY_EXISTS。
 */
int32_t hot_engine_load(HotEngineC *handle,
                        const char *plugin_id,
                        const char *wasm_path);

/*
 * 热更新插件。
 * 流程：加载候选 Wasm → 执行健康检查 → 通过则原子切换；
 * 健康检查失败返回 HOT_ENGINE_ERR_HEALTH_CHECK，旧版本继续服务。
 *
 * health_check_input / health_check_input_len：健康检查输入缓冲区与长度；
 * 允许 health_check_input = NULL 且 health_check_input_len = 0（空输入）。
 */
int32_t hot_engine_reload(HotEngineC *handle,
                          const char *plugin_id,
                          const char *wasm_path,
                          const char *health_check_function,
                          const uint8_t *health_check_input,
                          int64_t health_check_input_len);

/*
 * 调用插件导出函数。
 * 成功时把输出缓冲区写入 *out_data（引擎分配）、字节长度写入 *out_len；
 * 调用方随后必须调用 hot_engine_free_buffer(*out_data, *out_len) 释放。
 * 允许 input = NULL 且 input_len = 0（空输入）。
 */
int32_t hot_engine_call(HotEngineC *handle,
                        const char *plugin_id,
                        const char *function,
                        const uint8_t *input,
                        int64_t input_len,
                        uint8_t **out_data,
                        int64_t *out_len);

/*
 * 释放 hot_engine_call 输出的缓冲区。
 * data 为 NULL 且 len = 0 时为合法空操作（返回 HOT_ENGINE_OK）。
 * 只能释放一次；不得使用 free()/delete 直接释放。
 */
int32_t hot_engine_free_buffer(uint8_t *data, int64_t len);

/*
 * 卸载插件并释放其资源。
 */
int32_t hot_engine_unload(HotEngineC *handle, const char *plugin_id);

/* --------------------------------------------------
 * 查询
 * -------------------------------------------------- */

/*
 * 插件是否已注册。
 * 返回 1（已注册）/ 0（未注册）；参数非法返回负错误码。
 */
int32_t hot_engine_contains(HotEngineC *handle, const char *plugin_id);

/*
 * 已注册插件数量。
 * 成功返回非负数量；失败返回负错误码。
 */
int32_t hot_engine_count(HotEngineC *handle);

/* --------------------------------------------------
 * 诊断
 * -------------------------------------------------- */

/*
 * 读取最近一次错误文本（UTF-8）。
 * 把最多 buffer_len - 1 字节复制到 buffer 并 NUL 结尾；
 * 返回完整文本长度（不含 NUL），无错误返回 0。
 * 缓冲区过小时内容被截断但保证 NUL 结尾；调用方可按返回值重试更大缓冲区。
 */
int64_t hot_engine_last_error(HotEngineC *handle,
                              char *buffer,
                              int64_t buffer_len);

/*
 * 返回 C ABI 版本字符串（静态存储，无需释放）。
 * 形如 "hot-engine-cabi 0.1.0"。
 */
const char *hot_engine_version(void);

#ifdef __cplusplus
} /* extern "C" */
#endif

#endif /* HOT_ENGINE_H */
