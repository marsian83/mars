#!/bin/bash
# Auto framing's face finder: YuNet from opencv_zoo (MIT), pinned by commit and sha256 in
# face-model, downloaded into build/ beside the camera's programs as face-finder.onnx, the one
# name the service reads, so moving the pin touches nothing else. root/apply.sh checks the
# sha256 again and installs it into /usr/lib/mars-camera. Nothing to do when the file there
# already matches.
set -uo pipefail
cd "$(dirname "$(readlink -f "$0")")" || exit 1
read -r sha256 url <face-model
model=build/face-finder.onnx
mkdir -p build
find build -maxdepth 1 -name '*.onnx' ! -name face-finder.onnx -delete 2>/dev/null
sha256sum -c --status <<<"$sha256  $model" 2>/dev/null && exit 0
curl -fsSL --retry 3 --max-time 60 -o "$model.part" "$url" || { rm -f "$model.part"; exit 1; }
if ! sha256sum -c --status <<<"$sha256  $model.part"; then
  echo "$url isn't the file face-model pins"
  rm -f "$model.part"
  exit 1
fi
mv "$model.part" "$model"
