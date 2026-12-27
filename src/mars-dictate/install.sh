#!/bin/bash
# mars-dictate's install, run by mars-dictate-install.service: enabled while dictation is
# switched on (Settings > Activity, the Dictation window, the Welcome), so it runs then, at
# every login and on every setup.sh run while it is on. The venv, the models (~5 GB), and one
# compile of both for the GPU (or the CPU), so the first dictation doesn't wait ~40 s. Each
# part is skipped when already done, so a rerun takes a second. Its progress is
# ~/.cache/mars-dictate/install.json, which mars-core shows in the Dictation window
# (dictate.setup); everything is logged to ~/.cache/mars-dictate/install.log.
set -uo pipefail
here=$(cd "$(dirname "$(readlink -f "$0")")" && pwd)
data=${XDG_DATA_HOME:-$HOME/.local/share}/mars-dictate
cache=${XDG_CACHE_HOME:-$HOME/.cache}/mars-dictate
venv=$data/venv
progress=$cache/install.json
mkdir -p "$data/models" "$cache"

# progress PHASE [MESSAGE]: what the Dictation window shows (download, convert, compile, done
# or failed), written whole and renamed over the last, so mars-core never reads half of one
progress() {
  printf '{"phase": "%s", "done": 0, "total": 0, "message": "%s"}\n' "$1" "${2:-}" >"$progress.new" &&
    mv "$progress.new" "$progress"
}
# The Dictation window shows a failure while dictation isn't ready; while it is, the window
# shows dictation itself, so a failure then (new model pins) comes as a notification
fail() {
  echo "$1"
  progress failed "$1"
  [ -e "$data/ready" ] && notify-send -h boolean:x-mars-own:true -u critical "Dictation: $1" "See ~/.cache/mars-dictate/install.log"
  exit 1
}
# Stopped part way (switched off, or the session ended): no notification, the window offers to
# try again, and the next run (the next login) resumes the download where it stopped
stopped() {
  echo "stopped"
  progress failed "Stopped before it finished."
  exit 1
}

# Not under 8 GB of RAM (such a machine reports about 7.5): its two models hold about 3 GB
# while it runs. Nor on a CPU without AVX2: the slowest AVX2 chip tried (a 2-core i5-7Y54)
# hears in a third of the time it took to say, and one without would fall behind. mars-core
# says so and doesn't offer to turn it on there.
[ "$(awk '/^MemTotal/ { print int($2 / 1048576) }' /proc/meminfo)" -ge 7 ] || exit 0
grep -qw avx2 /proc/cpuinfo || exit 0
exec 9>"$cache/install.lock"
flock -n 9 || exit 0 # one at a time; the one running finishes the job
progress download
exec >"$cache/install.log" 2>&1
trap stopped TERM INT

# The venv: rebuilt when the pins change, or the system Python (a new Python breaks a venv)
want="$(sha1sum <"$here/requirements.txt") $(python3 --version)"
rebuilt=0
if [ "$(cat "$data/venv.stamp" 2>/dev/null)" != "$want" ]; then
  echo "building the venv"
  # not ready while it has no venv: a run killed part way must not leave "ready" behind
  rm -f "$data/ready"
  rm -rf "$venv"
  python3 -m venv "$venv" &&
    "$venv/bin/pip" install -q --disable-pip-version-check -r "$here/requirements.txt" ||
    fail "Couldn't install its Python packages."
  echo "$want" >"$data/venv.stamp"
  rebuilt=1
fi

# OpenVINO reports usage to Google Analytics on every import (and can wait seconds on the
# network doing it) unless opted out, which it records in ~/intel
[ "$(cat "$HOME/intel/openvino_telemetry" 2>/dev/null)" = 0 ] ||
  "$venv/bin/python" -c 'import sys; from openvino_telemetry.opt_in_out import main; sys.argv[1:] = ["--opt_out"]; main()' >/dev/null

# The models. The first download needs room for the fp32 speech encoder as well (dropped
# once converted to 8-bit).
first=0
[ -e "$data/ready" ] || first=1
if [ $first = 1 ] && [ "$(df --output=avail -BM "$data" | tail -1 | tr -dc 0-9)" -lt 9000 ]; then
  fail "Dictation needs about 9 GB of free space."
fi
# Asks the model host only when something's missing or fetch.py's pins changed, so a
# setup.sh run (which runs this every time) doesn't need the network. A model's folder is
# there only once all of it is (fetch.py).
# The cleanup model goes where a kept measurement says it's too slow (mars_dictate/device.py:
# by prepare below, or by the daemon since): deleted here only, under the lock, not fetched
# again while that holds, and fetched again once it doesn't (`mars-dictate retest`, another
# GPU). kept-off: 0 off, 1 not, 2 couldn't tell (then neither).
qwen_name=qwen3.5-4b-int4
qwen=$data/models/$qwen_name
kept_off() {
  PYTHONPATH=$here "$venv/bin/python" -m mars_dictate kept-off
}
drop_cleanup_model() {
  [ -e "$qwen" ] || [ -e "$qwen.part" ] || return 0
  echo "cleanup is too slow on this machine: its model goes"
  rm -rf "$qwen" "$qwen.part"
}
kept_off
cleanup=$?
[ $cleanup = 0 ] && drop_cleanup_model
without=()
[ $cleanup = 1 ] || without=("$qwen_name")
models_want=$(sha1sum <"$here/fetch.py")
fetched=0
if [ $first = 1 ] || [ "$(cat "$data/models.stamp" 2>/dev/null)" != "$models_want" ] ||
  { [ ! -d "$qwen" ] && [ $cleanup = 1 ]; }; then
  python3 "$here/fetch.py" "$data/models" "$progress" "${without[@]}"
  case $? in
    0) fetched=1 ;;
    4) ;; # nothing was missing
    3) fail "Dictation needs more free space to download its models." ;;
    *) fail "Couldn't download its models." ;;
  esac
  echo "$models_want" >"$data/models.stamp"
fi

# The speech encoder with 8-bit weights (mars_dictate/quantize.py: half of fp16's 1.2 GB,
# the same transcripts), from the download, or from the fp16 one an older install made
parakeet=$data/models/parakeet-tdt-0.6b-v3
converted=0
if [ ! -e "$parakeet/encoder-int8.xml" ]; then
  echo "converting the speech encoder to 8-bit weights"
  progress convert
  src=$parakeet/encoder-model.onnx
  [ -e "$parakeet/encoder-fp16.xml" ] && src=$parakeet/encoder-fp16.xml
  PYTHONPATH=$here "$venv/bin/python" -m mars_dictate.quantize "$src" "$parakeet/encoder-new.xml" ||
    fail "Couldn't convert the speech model."
  mv "$parakeet/encoder-new.bin" "$parakeet/encoder-int8.bin"
  mv "$parakeet/encoder-new.xml" "$parakeet/encoder-int8.xml"
  converted=1
fi
rm -f "$parakeet/encoder-model.onnx" "$parakeet/encoder-model.onnx.data" \
  "$parakeet/encoder-fp16.xml" "$parakeet/encoder-fp16.bin"
# the cleanup model runs text-only (cleanup.py): an older install's vision parts can go
rm -f "$qwen"/openvino_vision_* "$qwen"/openvino_mtp_*

# OpenVINO reaches a GPU through Intel's OpenCL driver (intel-compute-runtime), which comes only
# when the Dictation window's Install asks for it; mars-core starts this run once it has. Intel's
# driver arriving or going means compiling again for the device used now; another maker's
# OpenCL driver changes nothing here. A stamp missing on an earlier install takes the drivers
# there as its own.
gpu_drivers=$(ls /etc/OpenCL/vendors 2>/dev/null | grep '^intel')
[ -e "$data/gpu.stamp" ] || echo "$gpu_drivers" >"$data/gpu.stamp"
gpu_changed=0
[ "$(cat "$data/gpu.stamp")" = "$gpu_drivers" ] || gpu_changed=1

# Compile both once (cached in ~/.cache/mars-dictate) and measure whether cleanup is quick
# enough here (mars_dictate/device.py): on first install, when the venv (OpenVINO) changed,
# when models came, and when the GPU driver changed
if [ $first = 1 ] || [ $rebuilt = 1 ] || [ $fetched = 1 ] || [ $gpu_changed = 1 ]; then
  echo "compiling the models"
  progress compile
  PYTHONPATH=$here "$venv/bin/python" -m mars_dictate prepare || fail "Couldn't load its models."
  kept_off && drop_cleanup_model
  echo "$gpu_drivers" >"$data/gpu.stamp"
fi

touch "$data/ready"
progress done
# The service waits for "ready". One already running restarts if it's on an old venv's
# libraries, a model changed under it, or it would now run on another device: setup.sh
# restarts it for new code at once, and that code may want a model this run only now made.
if [ $rebuilt = 1 ] || [ $converted = 1 ] || [ $fetched = 1 ] || [ $gpu_changed = 1 ]; then
  systemctl --user restart mars-dictate.service
else
  systemctl --user start mars-dictate.service
fi
[ $first = 1 ] && notify-send -h boolean:x-mars-own:true "Dictation is ready" "Hold the Copilot key and talk; let go and it's typed."
echo "done"
