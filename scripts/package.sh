#!/usr/bin/env bash
# 打包整个工程为 tar.gz 交付：源码 + 三端客户端 + 生成桩/声明 + 脚本 + 文档。
# 排除构建产物（target、缓存、.git），保留 clients/generated 与第三方 jars，
# 保证拿到包后无需 protoc / Maven 也能直接编译消费端。
#
# 用法：package.sh [输出文件.tar.gz]（默认输出到工程同级目录，带时间戳）
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
STAMP="$(date +%Y%m%d-%H%M%S)"
DEFAULT_OUT="$(dirname "$ROOT")/hot-engine-$STAMP.tar.gz"
OUT="${1:-$DEFAULT_OUT}"

cd "$(dirname "$ROOT")"
PKG="$(basename "$ROOT")"

tar \
  --exclude="$PKG/target" \
  --exclude="*/target" \
  --exclude="target" \
  --exclude="$PKG/.git" \
  --exclude="__pycache__" \
  --exclude=".pytest_cache" \
  --exclude="*.pyc" \
  --exclude="$PKG/clients/.out" \
  -czf "$OUT" "$PKG"

echo "PACKAGE=$OUT"
ls -lh "$OUT"
sha256sum "$OUT" | awk '{print "SHA256="$1}'
