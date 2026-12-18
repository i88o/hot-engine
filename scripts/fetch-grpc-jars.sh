#!/usr/bin/env bash
# 下载 Java gRPC 运行时依赖 JAR（Maven Central）。
# 输出目录：clients/third-party/jars/
set -uo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="$ROOT/clients/third-party/jars"
mkdir -p "$OUT"

BASE="https://repo1.maven.org/maven2"

# groupId 路径 : artifactId : version
DEPS=(
  "com/google/protobuf : protobuf-java : 4.27.3"
  "io/grpc : grpc-api : 1.62.2"
  "io/grpc : grpc-core : 1.62.2"
  "io/grpc : grpc-context : 1.62.2"
  "io/grpc : grpc-protobuf : 1.62.2"
  "io/grpc : grpc-stub : 1.62.2"
  "io/grpc : grpc-netty-shaded : 1.62.2"
  "io/grpc : grpc-util : 1.62.2"
  "com/google/guava : guava : 33.0.0-android"
  "com/google/guava : failureaccess : 1.0.1"
  "com/google/code/findbugs : jsr305 : 3.0.2"
  "org/checkerframework : checker-qual : 3.37.0"
  "com/google/errorprone : error_prone_annotations : 2.21.1"
  "com/google/j2objc : j2objc-annotations : 2.8"
  "com/google/code/gson : gson : 2.10.1"
  "io/opencensus : opencensus-api : 0.31.1"
  "io/opencensus : opencensus-contrib-http-util : 0.31.1"
  "io/perfmark : perfmark-api : 0.26.0"
  "org/codehaus/mojo : animal-sniffer-annotations : 1.23"
  "com/google/guava : listenablefuture : 9999.0-empty-to-avoid-conflict-with-guava"
)

FAILED=0
for dep in "${DEPS[@]}"; do
  dep="${dep// /}"
  IFS=':' read -r path artifact version <<< "$dep"
  file_name="${artifact}-${version}.jar"
  target="$OUT/$file_name"
  if [ -s "$target" ]; then
    echo "SKIP  $file_name"
    continue
  fi
  url="$BASE/$path/$artifact/$version/$file_name"
  if curl -fsSL --retry 3 --connect-timeout 20 -o "$target" "$url"; then
    echo "OK    $file_name"
  else
    echo "FAIL  $url"
    rm -f "$target"
    FAILED=1
  fi
done

if [ "$FAILED" -ne 0 ]; then
  echo "部分依赖下载失败" >&2
  exit 1
fi
echo "全部依赖就绪：$(ls "$OUT" | wc -l) 个 jar"
