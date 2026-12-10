# Shared by build-root, build-image and build-iso (sourced, not run).
#
# One argument convention for the three: what a step is made from is positional (the bundle,
# the release key, the MOK pair), and where the build lives comes from the environment:
#   MARS_ISO_WORK   the build's folder (/var/lib/mars-iso/work)
#   MARS_ISO_OUT    where build-iso writes the ISO (/var/lib/mars-iso/out)
# Inside WORK:
#   src/            the bundle's commit, checked out once by build-root: live/, release.pub,
#                   image-packages, the installer's programs and the seal tool all come from
#                   here, never from the checkout these scripts run from, so one ISO is one commit
#   x86_64/airootfs the build root (mkarchiso's name for it)

work=${MARS_ISO_WORK:-/var/lib/mars-iso/work}
out=${MARS_ISO_OUT:-/var/lib/mars-iso/out}
src=$work/src
root=$work/x86_64/airootfs
user=mars
script=${0##*/}

# Every date the build writes is the commit's time (mkarchiso, xorriso, mksquashfs and the file
# times in the image read SOURCE_DATE_EPOCH), and every id it would make up comes from the build's
# hash (derived_id): the commit and the root's package versions, so two builds of one commit on
# days the mirrors served other packages get other ids and another ISO name
if [ -d "$src/.git" ]; then
  commit=$(git -C "$src" rev-parse --verify HEAD)
  SOURCE_DATE_EPOCH=$(git -C "$src" log -1 --format=%ct HEAD)
  export SOURCE_DATE_EPOCH
fi

# build_hash: 64 hex digits from the commit and `pacman -Q` of the root
build_hash() {
  [ -n "${commit:-}" ] || die "no checked-out commit in $src"
  local packages
  packages=$(pacman -Q --root "$root") || die "no package database in $root"
  printf '%s\n%s\n' "$commit" "$packages" | sha256sum | cut -c1-64
}

# derived_id WHAT: 64 hex digits, the same for the same build and WHAT
derived_id() {
  local hash
  hash=$(build_hash)
  printf '%s %s' "$hash" "$1" | sha256sum | cut -c1-64
}

# derived_uuid WHAT: a version 4 UUID made from derived_id WHAT
derived_uuid() {
  local id
  id=$(derived_id "$1")
  echo "${id:0:8}-${id:8:4}-4${id:13:3}-8${id:17:3}-${id:20:12}"
}

# no_extract: the root's pacman.conf NoExtract patterns, one a line: what the image and the live
# layer leave out, and what pacman keeps out on every later update
no_extract() {
  local patterns pattern
  patterns=$(in_root --read-only --pipe /usr/bin/pacman-conf NoExtract) || die "pacman-conf failed in the root"
  [ -n "$patterns" ] || die "the root's pacman.conf has no NoExtract: it is not Mars's"
  while read -r pattern; do
    [[ $pattern =~ ^[A-Za-z0-9._*+@-][A-Za-z0-9._/*+@-]*$ ]] || die "a NoExtract pattern this build can't apply: $pattern"
  done <<<"$patterns"
  echo "$patterns"
}

die() {
  echo "$script: $*" >&2
  exit 1
}

need_root() {
  [ "$EUID" = 0 ] || die "run as root"
}

need_tools() {
  local tool
  for tool in "$@"; do
    command -v "$tool" >/dev/null || die "$tool missing"
  done
}

# Commands run in the root run in a container, where an absolute link in it leads there and not
# to the builder (a guard against mistakes: the root's own code already ran as root here while
# setup.sh did; a release starts from a fresh builder)
in_root() {
  systemd-nspawn --quiet --register=no --timezone=off --resolv-conf=off --link-journal=no -D "$root" "$@"
}

# The kernel version the root has, from its one modules folder
kernel_version() {
  local kernels=("$root"/usr/lib/modules/*/vmlinuz)
  [ "${#kernels[@]}" = 1 ] && [ -f "${kernels[0]}" ] || die "the root has no single kernel: ${kernels[*]}"
  local dir=${kernels[0]%/vmlinuz}
  echo "${dir##*/}"
}

# wait_for SECONDS WHAT COMMAND...: runs COMMAND every second until it succeeds; dies after
# SECONDS naming WHAT
wait_for() {
  local seconds=$1 what=$2
  shift 2
  local i
  for ((i = 0; i < seconds; i++)); do
    "$@" && return 0
    sleep 1
  done
  die "$what (gave up after ${seconds}s)"
}

# on_exit COMMAND: run at exit, the last added first, whether the script ends well or not
exit_commands=()
on_exit() {
  exit_commands+=("$1")
}
run_exit_commands() {
  local i
  for ((i = ${#exit_commands[@]} - 1; i >= 0; i--)); do
    eval "${exit_commands[i]}" || true
  done
}
trap run_exit_commands EXIT
