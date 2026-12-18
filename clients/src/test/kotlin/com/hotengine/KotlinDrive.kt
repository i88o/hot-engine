import com.hotengine.uniffi.hot_engine_uniffi.HotEngine
import com.hotengine.uniffi.hot_engine_uniffi.FfiError

const val ARTIFACTS = "/root/he-work/hot-engine/examples/wasm-plugin/artifacts/"

fun expectError(name: String, block: () -> Unit, check: (FfiError) -> Boolean) {
    try {
        block()
        throw RuntimeException("FAIL[$name]: expected error, none thrown")
    } catch (e: FfiError) {
        if (!check(e)) {
            throw RuntimeException("FAIL[$name]: wrong error variant ${e.javaClass.simpleName}: ${e.message}")
        }
        println("ok $name -> ${e.javaClass.simpleName}(${e.message})")
    }
}

fun main() {
    val t0 = System.nanoTime()

    // 1. 新建引擎
    val engine = HotEngine()
    check(engine.pluginCount() == 0) { "FAIL[new]: count != 0" }
    check(!engine.contains("coupon")) { "FAIL[new]: contains != false" }
    println("ok created; count=0 contains=false")

    // 2. 加载插件
    engine.loadPlugin("coupon", ARTIFACTS + "v1.wasm")
    check(engine.pluginCount() == 1) { "FAIL[load]: count != 1" }
    check(engine.contains("coupon")) { "FAIL[load]: contains != true" }
    println("ok loaded; count=1 contains=true")

    // 3. 业务调用
    val biz = String(engine.call("coupon", "BusinessDescription", ByteArray(0)))
    val ver = String(engine.call("coupon", "version", ByteArray(0)))
    val hc = String(engine.call("coupon", "health_check", ByteArray(0)))
    check(biz == "Coupon") { "FAIL[call]: BusinessDescription=$biz" }
    check(ver == "1") { "FAIL[call]: version=$ver" }
    check(hc == "ok") { "FAIL[call]: health_check=$hc" }
    println("ok call; BusinessDescription=$biz version=$ver health_check=$hc")

    // 4. 未知插件调用 → FfiError.NotFound（错误提升修复验证）
    expectError("unknown-plugin", {
        engine.call("nope", "version", ByteArray(0))
    }, { it is FfiError.NotFound && it.v1 == "nope" })

    // 5. 坏 wasm 加载 → 实例化失败拒绝
    expectError("broken-load", {
        engine.loadPlugin("coupon-bad", ARTIFACTS + "broken.wasm")
    }, { it is FfiError.Engine })

    // 6. 连续 3 次 broken reload → 快速拒绝（竞态修复验证：不再挂死）
    val t1 = System.nanoTime()
    for (i in 0 until 3) {
        expectError("broken-reload-$i", {
            engine.reloadPlugin("coupon", ARTIFACTS + "broken.wasm", "health_check", ByteArray(0))
        }, { it is FfiError.Engine })
    }
    val reloadMs = (System.nanoTime() - t1) / 1_000_000
    check(reloadMs < 5000) { "FAIL[race]: 3 reloads took ${reloadMs}ms (possible deadlock)" }
    println("ok broken-reload x3 rejected in ${reloadMs}ms (race fix verified)")

    // 7. 失败后旧版本仍服务
    check(String(engine.call("coupon", "version", ByteArray(0))) == "1") { "FAIL[serve]: version != 1 after rejected reloads" }
    println("ok still-serving after rejects; version=1")

    // 8. 正常热更 v2
    engine.reloadPlugin("coupon", ARTIFACTS + "v2.wasm", "health_check", ByteArray(0))
    check(String(engine.call("coupon", "version", ByteArray(0))) == "1") { "FAIL[swap]: version != 1 after v2" }
    println("ok hot-swap v2; version=1")

    // 9. 卸载 + 重复卸载拒绝
    engine.unloadPlugin("coupon")
    check(engine.pluginCount() == 0) { "FAIL[unload]: count != 0" }
    check(!engine.contains("coupon")) { "FAIL[unload]: contains != false" }
    expectError("double-unload", {
        engine.unloadPlugin("coupon")
    }, { it is FfiError.NotFound && it.v1 == "coupon" })
    println("ok unload; count=0 contains=false")

    engine.close()

    val totalMs = (System.nanoTime() - t0) / 1_000_000
    println("ALL-PASS kotlin native drive in ${totalMs}ms")
}
