#!/usr/bin/env bash
# 编译三端客户端（生成桩 → Kotlin → Java → Java 测试），产物在本地盘加速。
# 用法：build-clients.sh [outDir]
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="${1:-/root/kt-build}"
JARS="$(ls "$ROOT"/clients/third-party/jars/*.jar | tr '\n' ':')"
JNA=/opt/tools/jna.jar
JUNIT=/opt/tools/junit-console.jar
CP_ALL="$OUT/gen-classes:$JARS$JNA:/opt/tools/kotlinc/lib/kotlin-stdlib.jar"

# JDK（javac）
JDK_DIR="$(ls -d /opt/tools/jdk-11* 2>/dev/null | head -1)"
export JAVA_HOME="$JDK_DIR"
export PATH="$JAVA_HOME/bin:/opt/tools/kotlinc/bin:$PATH"

mkdir -p "$OUT"

echo "== [1/4] javac: gRPC 生成桩 =="
javac -nowarn -d "$OUT/gen-classes" -cp "$JARS" \
  $(find "$ROOT/clients/generated/java" -name '*.java') 2>&1 | head -20

echo "== [2/4] kotlinc: Kotlin 消费端 + 测试 =="
kotlinc -nowarn -jvm-target 11 -d "$OUT/kotlin-classes" -cp "$CP_ALL:$JUNIT" \
  "$ROOT/clients/src/main/kotlin" \
  "$ROOT/clients/src/test/kotlin" 2>&1 | grep -v "^warning:" | head -40 || true

echo "== [3/4] javac: Java 门面 + Java 测试 =="
javac -nowarn -encoding UTF-8 -d "$OUT/java-classes" \
  -cp "$OUT/kotlin-classes:$CP_ALL:$JUNIT" \
  $(find "$ROOT/clients/src/main/java" "$ROOT/clients/src/test/java" -name '*.java') 2>&1 | head -30

echo "== [4/4] done =="
echo "KOTLIN_CLASSES=$OUT/kotlin-classes"
echo "JAVA_CLASSES=$OUT/java-classes"
