#!/usr/bin/env bash
# 运行三端客户端测试套件（不含需要真引擎 so 的 IT；带参数 --with-native 可全量）。
set -uo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="${KT_BUILD_DIR:-/root/kt-build}"
JARS="$(ls "$ROOT"/clients/third-party/jars/*.jar | tr '\n' ':')"
JNA=/opt/tools/jna.jar
JUNIT=/opt/tools/junit-console.jar
NATIVE_DIR="${NATIVE_DIR:-$ROOT/target/release}"

if [ ! -d "$OUT/kotlin-classes" ]; then
  echo "[run-client-tests] 先执行 build-clients.sh"; exit 1
fi

JAVA_BIN="$(ls -d /opt/tools/jdk-11*/bin/java 2>/dev/null | head -1)"
[ -x "$JAVA_BIN" ] || JAVA_BIN=java

run_junit() {
  local report_dir="$1"; shift
  mkdir -p "$report_dir"
  (
    cd "$ROOT" && "$JAVA_BIN" -jar "$JUNIT" \
      -cp "$OUT/kotlin-classes:$OUT/java-classes:$OUT/gen-classes:$JARS$JNA:$NATIVE_DIR:/opt/tools/kotlinc/lib/kotlin-stdlib.jar" \
      "$@" \
      --reports-dir "$report_dir" 2>&1 | tail -25
  )
}

echo "== Kotlin/Java 单元测试（fake 引擎端口） =="
run_junit /root/kt-test-unit \
  --select-class com.hotengine.client.UnitPrimitivesTest \
  --select-class com.hotengine.client.ClientFlowsTest \
  --select-class com.hotengine.client.java.JavaFacadeTest

echo "== 跨语言 gRPC 集成（Kotlin ↔ Python 参考服务端） =="
run_junit /root/kt-test-grpc \
  --select-class com.hotengine.client.transport.GrpcTransportIT

if [ "${WITH_NATIVE:-0}" = "1" ] && [ -f "$NATIVE_DIR/libhot_engine_uniffi.so" ]; then
  echo "== 真引擎集成（UniFFI / C ABI） =="
  run_junit /root/kt-test-native \
    --select-class com.hotengine.client.integration.NativeEngineIT
fi

echo "== Python 测试 =="
cd "$ROOT/clients/python"
python3 -m unittest discover -s tests -v 2>&1 | tail -20
