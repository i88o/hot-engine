#!/usr/bin/env bash
# Hot Engine gRPC/Protobuf 桩代码生成脚本。
#
# 输入：protos/hot_update.proto
# 输出：
#   clients/generated/java/    Java protobuf + gRPC 桩（Kotlin/Java 共用）
#   clients/generated/python/  Python protobuf + gRPC 桩（含 .pyi 声明文件）
#
# 工具依赖（见 docs/TOOLCHAIN.md）：
#   - protoc 27.3           /opt/tools/protoc/bin/protoc
#   - protoc-gen-grpc-java  /opt/tools/grpc-java/protoc-gen-grpc-java
#   - grpcio-tools          pip install grpcio grpcio-tools
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
PROTO_DIR="$ROOT/protos"
PROTO_FILE="$PROTO_DIR/hot_update.proto"

JAVA_OUT="$ROOT/clients/generated/java"
PY_OUT="$ROOT/clients/generated/python"

mkdir -p "$JAVA_OUT" "$PY_OUT"

echo "[1/2] Java 桩（Kotlin 与 Java 共用同一组类）..."
PROTOC_BIN="${PROTOC_BIN:-/opt/tools/protoc/bin/protoc}"
GRPC_JAVA_PLUGIN="${GRPC_JAVA_PLUGIN:-/opt/tools/grpc-java/protoc-gen-grpc-java}"

"$PROTOC_BIN" \
  -I "$PROTO_DIR" \
  --plugin=protoc-gen-grpc-java="$GRPC_JAVA_PLUGIN" \
  --java_out="$JAVA_OUT" \
  --grpc-java_out="$JAVA_OUT" \
  "$PROTO_FILE"

echo "[2/2] Python 桩（含 .pyi 类型声明）..."
python3 -m grpc_tools.protoc \
  -I "$PROTO_DIR" \
  --python_out="$PY_OUT" \
  --pyi_out="$PY_OUT" \
  --grpc_python_out="$PY_OUT" \
  "$PROTO_FILE"

echo "完成。生成文件："
find "$JAVA_OUT" "$PY_OUT" -type f | sort
