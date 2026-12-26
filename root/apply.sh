#!/usr/bin/env bash
# The system-wide half of setup.sh: packages.txt and the root-owned files under root/etc
# (and root/usr/share, for what is read only from there).
#   root/apply.sh check [pkg-file...]   as the user: prints what's pending, exits 1 if anything is
#                                       (2 or more: it couldn't check)
#   root/apply.sh apply [pkg-file...]   as root (setup.sh runs it through pkexec, or sudo in a terminal)
# pkg-files are AUR packages setup.sh just built (packages.txt "aur:" lines), to install.
# Everything is idempotent, so setup.sh only asks for a password when check finds work.
cd "$(dirname "$(readlink -f "$0")")/.." || exit 2
mode=${1:-check}
shift
aur_built=("$@")

# packages.txt for this machine (root/packages reads it). A list that can't be read stops
# here, in both modes: going on would find nothing to install and report nothing.
packages=$(root/packages repo) || exit 2
# the package that owns the kernel whose modules are in DIR (/usr/lib/modules/VERSION)
kernel_owner() { pacman -Qqo "$1/vmlinuz" 2>/dev/null; }
# DKMS builds against the running kernel's headers, whichever kernel package that is
kernel_package=$(kernel_owner "/usr/lib/modules/$(uname -r)") &&
  packages+=" $kernel_package-headers"
# shellcheck disable=SC2086  # word-splitting the package list is the point
missing=$(pacman -T $packages | tr '\n' ' ')
# listed packages pacman holds as another package's dependency (that package installed them
# first): removing it with -Rns would take them along, so they're marked explicitly installed
# shellcheck disable=SC2086
as_deps=$(comm -12 <(printf '%s\n' $packages | sed 's/[<>=].*//' | sort -u) <(pacman -Qqd | sort) | tr '\n' ' ')
# packages.txt "gone:" lines: replaced, so removed where they're still installed ("name?":
# only while it's an orphaned dependency)
gone=""
for p in $(root/packages gone); do
  if [[ $p == *\? ]]; then
    pacman -Qdtq "${p%\?}" >/dev/null 2>&1 && gone+="${p%\?} "
  else
    pacman -Qq "$p" >/dev/null 2>&1 && gone+="$p "
  fi
done
# Printing's sockets are turned on once (listed in the file mars-system's install script keeps for
# this), so one turned off later stays off
print_sockets=(cups.socket avahi-daemon.socket)
turned_on_once=/var/lib/mars/system-preset-done
changed() { [ -f "$1" ] && ! cmp -s "$1" "/${1#root/}"; }  # files only: not a stray __pycache__
# sbctl's keys, GUID and lists of files to sign (root/etc/sbctl/sbctl.conf) live on the
# installer's @boot-state subvolume, which an undo never rolls back, so they keep matching the
# firmware's platform key (root/etc/mars/sbctl-home, which moves sbctl's earlier state there)
sbctl_conf=root/etc/sbctl/sbctl.conf
# The boot image settings of a disk the installer wrote (sd-encrypt, Plymouth, the undo's hook):
# only where the installer left its mark on @boot-state, and while those hooks are installed, so
# no other machine's way of unlocking its disk changes. The boot splash's settings name Mars's
# theme: only where it is installed (src/mars-plymouth). A machine with no time zone gets UTC.
installed_hooks=root/etc/mkinitcpio.conf.d/00-mars-installed.conf
# read when the graphics driver loads, which can be in the boot image
graphics_pool=root/etc/modprobe.d/mars-graphics-pool.conf
installed_layout() {
  [ -f /var/lib/mars-boot/installer-layout ] && [ -e /usr/lib/initcpio/install/mars-undo ] && [ -e /usr/lib/initcpio/install/plymouth ]
}
not_here() { [ "$1" = $installed_hooks ] && ! installed_layout; }
plymouth_conf=root/etc/plymouth/plymouthd.conf
plymouth_ours() { [ -d /usr/share/plymouth/themes/mars ]; }
# plymouthd.conf is the admin's file (the package ships it all comments): written only while it
# sets nothing, and the boot image, which carries it, is rebuilt then
# FILE holds no setting: only comments, section headers and blank lines (or isn't there, or
# can't be read)
sets_nothing() { ! grep -qsv '^[[:space:]]*\([#;[]\|$\)' "$1"; }
plymouth_unset() { sets_nothing "/${plymouth_conf#root/}"; }
no_time_zone() { [ ! -e /etc/localtime ] && [ ! -L /etc/localtime ]; }
# fwupd's settings (root/etc/fwupd/fwupd.conf) are the admin's file, which fwupd's package ships
# setting nothing, root-only (fwupd keeps it 0640): Mars's while it sets nothing or is still the
# version apply last decided on, and only where fwupd put it there (a file of no package's in its
# place stops pacman installing fwupd). That version is recorded whether apply wrote it or left
# an admin's file alone, and check, which can't read the file, compares Mars's with the record.
# fwupd's hourly check of LVFS runs as its own user; a timer the admin masked stays masked.
fwupd_conf=root/etc/fwupd/fwupd.conf
fwupd_conf_undecided() { [ -e "/${fwupd_conf#root/}" ] && changed_hidden $fwupd_conf; }
fwupd_conf_ours() { sets_nothing "/${fwupd_conf#root/}" || cmp -s "/${fwupd_conf#root/}" "$(record $fwupd_conf)"; }
fwupd_refresh=fwupd-refresh.timer
fwupd_refresh_off() { [ "$(systemctl is-enabled $fwupd_refresh 2>/dev/null)" = disabled ]; }
# Undo points (src/mars-undo) are snapshots of snapper's root config: it keeps 2 to 10 of them,
# down to 2 while the disk runs short (src/mars-undo/CONTEXT.md, "Undo points and disk space").
# Only where that config exists, and once: $snapper_limits_set notes it (readable by check, which
# may not read snapper's root-only config), so an admin's later values and the config's other
# settings stay. Other values take a new marker name, to be set once more.
snapper_conf=/etc/snapper/configs/root
snapper_limits=(NUMBER_LIMIT=2-10 SPACE_LIMIT=0.3 FREE_LIMIT=0.2)
snapper_limits_set=/var/lib/mars/snapper-limits-1
system_bus=/run/dbus/system_bus_socket
snapper_limits_pending() { [ -e $snapper_conf ] && [ ! -e $snapper_limits_set ]; }
# through snapperd, which D-Bus starts when it isn't running, so its copy of the config is the
# one changed; into the file itself only without a system bus (a chroot), and no snapperd to miss it
set_snapper_limits() {
  if [ -S $system_bus ] && ! systemd-detect-virt -q --chroot; then
    snapper -c root set-config "${snapper_limits[@]}"
  elif ! pgrep -x snapperd >/dev/null; then
    snapper --no-dbus -c root set-config "${snapper_limits[@]}"
  else
    echo "snapper's limits: snapperd runs but can't be reached over D-Bus" >&2
    return 1
  fi
}
# The touch-offered flags' folder (root/etc/tmpfiles.d/mars-fingerprint.conf) as it must be,
# tested the same way by check and apply
fingerprint_dir_ready() { [ "$(stat -c '%F %a %u' /run/mars-fingerprint 2>/dev/null)" = "directory 700 0" ]; }
# /etc/sudoers.d and /etc/polkit-1/rules.d are root-only, so check (as the user) can't read
# them: apply keeps a readable copy of each file it installed there under /var/lib/mars, and
# that's what gets compared.
record() { echo "/var/lib/mars/${1#root/etc/}"; }
changed_hidden() { ! cmp -s "$1" "$(record "$1")"; }
# With systemd-resolved, /etc/resolv.conf should be its stub (127.0.0.53): then a VPN's DNS
# (wg-quick -> resolvconf -> resolved) takes every lookup. Pointing it at resolved's upstream
# list instead hands programs the Wi-Fi's DNS servers directly, past the tunnel.
stub_resolv() {
  ! systemctl is-enabled -q systemd-resolved 2>/dev/null ||
    [ "$(readlink /etc/resolv.conf)" = /run/systemd/resolve/stub-resolv.conf ]
}
# The repo's owner is the user, whether check runs as them or apply through pkexec or sudo.
owner=$(stat -c %U .)
# Mars used to add people to the input group, which lets any program of theirs read every key.
# Nothing needs it now (docs/PRIVILEGE-RULES.md), so everyone leaves it, once: who joins it again
# stays. An open session keeps it until a restart.
input_retired() { grep -q '"input"' /var/lib/mars-tripwire/retired.json 2>/dev/null; }
# iwd's D-Bus policy lets root, wheel and its own network group use it: network is the one
# that gives Wi-Fi and nothing else, for an owner who isn't an admin.
in_network() { id -nG "$owner" | tr ' ' '\n' | grep -qx 'network\|wheel'; }
# The terminal's shell is zsh: zsh/.zshrc carries the prompt Settings picks and the aliases
# Settings > Commands lists, and bash reads none of it. A new account has bash and is switched.
# The first apply notes in $shell_kept that the shell was looked at: any other shell stays,
# and so does bash picked later. A checkout that is root's is not looked at.
shell_kept=/var/lib/mars/shell-kept
shell_unseen() { [ ! -e $shell_kept ] && [ "$owner" != root ]; }
has_bash() { [[ $(getent passwd "$owner" | cut -d: -f7) == */bash ]]; }
to_zsh() { ! has_bash || { [ -x /usr/bin/zsh ] && usermod -s /usr/bin/zsh "$owner"; }; }
# The desktop starts at boot, at the lock screen, with no login prompt
# (root/etc/systemd/system/mars-session@.service, for the owner; a checkout that is root's
# gets none). Enabled once, noted in $session_kept so a later `systemctl disable` stays. A
# machine with a display manager keeps it, by the test the unit's own conditions make: systemd's
# name for one, or ly, whose unit can't take that name.
session_kept=/var/lib/mars/session-at-boot
has_display_manager() {
  [ -e /etc/systemd/system/display-manager.service ] || compgen -G '/etc/systemd/system/*.wants/ly@*.service' >/dev/null
}
session_at_boot() { [ ! -e $session_kept ] && [ "$owner" != root ] && ! has_display_manager; }
# Hibernation, for mars-sleep's suspend-then-hibernate: a swap file of half the RAM (what
# memory compresses to, typically; systemd falls back to suspend when it can't hold it). The
# systemd initramfs resumes from the HibernateLocation EFI variable systemd writes when it
# hibernates, so the kernel command line and the bootloader stay as they are. Only where that
# works (EFI, a systemd initramfs, an ext4 root) and where the disk keeps 10 GiB free besides,
# lowering ext4's root reserve (5%, for servers) to 1% if that's what makes room. Elsewhere
# mars-sleep just suspends.
swapfile=/swapfile
# Nothing runs the Wi-Fi helper through pkexec any more, so its rule goes
old_wifi_rule=root/etc/polkit-1/rules.d/50-mars-wifi.rules
# The Wi-Fi helper's name before it served mars-wifi-network.socket as /usr/lib/mars/root/wifi-network
old_wifi_helper=/etc/mars/wifi-address
# The root helpers (root/etc/mars here) live where the mars-system package puts them, root's and
# read-only to everyone else, parents included (docs/INSTALL-LAYOUT.md, "The system side"). They
# were copies in /etc/mars before: those go at the end of apply, once nothing in /etc names them
# (a PAM stack's first line keeps its old marker text, a comment that names no program).
helpers=/usr/lib/mars/root
old_helpers=/etc/mars
helper_changed() { [ -f "$1" ] && ! cmp -s "$1" "$helpers/${1##*/}"; }
# Only lines that run a program count, so a comment naming an old path never keeps the copies
old_helpers_named() {
  grep -rsqE '^[[:space:]]*Exec[A-Za-z]*[[:space:]]*=.*/etc/mars/' /etc/systemd/system /etc/pacman.d/hooks ||
    grep -rsqE '^[^#]*(RUN|PROGRAM|IMPORT\{program\})\+?=[^#]*/etc/mars/' /etc/udev/rules.d ||
    grep -rsqE '^[[:space:]]*[^#[:space:]][^#]*pam_exec\.so[^#]*/etc/mars/' /etc/pam.d ||
    grep -rsqE 'exec\.path"?>[[:space:]]*/etc/mars/' /usr/share/polkit-1/actions ||
    grep -rsqE '^[[:space:]]*[^#/*[:space:]].*/etc/mars/' /etc/polkit-1/rules.d /etc/sudoers /etc/sudoers.d \
      /etc/default/grub.d
}
old_helpers_left() { [ -d $old_helpers ] && ! old_helpers_named; }
# The Store's polkit actions under the apps' old id prefix
old_store_policy=/usr/share/polkit-1/actions/dev.marsian.store.policy
# keyd's config from when it turned the Copilot key into F24 (keyd is a "gone:" package now)
old_keyd_config=/etc/keyd/default.conf
# systemd-oomd rules installed by hand before this repo held them: the one on user@.service let
# it kill anything in the session, Hyprland and the shell included. root/etc/systemd/oomd.conf.d
# and the slices' ManagedOOM settings replace them.
old_oomd_files=(/etc/systemd/system/user@.service.d/90-oomd-hangfix.conf
  /etc/systemd/system/-.slice.d/90-oomd-hangfix.conf)
# /usr/lib/mars/root/sleep-hook (the sleep log; Bluetooth and the card reader off while asleep), linked where
# systemd-sleep looks
sleep_hook=/usr/lib/systemd/system-sleep/mars
# read by systemd at the start of every boot, from /etc too
desktops_generator=/etc/systemd/system-generators/mars-desktops
# The system's logo, named by LOGO= in root/etc/os-release and found in /usr/share/pixmaps, where
# Arch keeps its own
os_logo=mars/.local/share/mars/brand/mars-mark.svg
os_logo_dest=/usr/share/pixmaps/mars-logo.svg
# Until fastfetch has Mars among its built-in logos (ID=mars picks it then, with no setting): the
# logo where a named lookup finds it (fetch asks for "mars"), and a system-wide default naming it
# for fastfetch's own choice. Both go once a fastfetch release carries the logo. fetch reads the
# logo through `fastfetch -c none`, which skips that default, so the copy carries its colours
# itself: $1 becomes the sky's, $2 the ground's
fetch_logo_text=$(sed -e 's/\$1/\x1b[38;2;244;122;77m/g' -e 's/\$2/\x1b[38;2;185;52;27m/g' \
  mars/.local/share/mars/brand/mars-mark.txt)
fetch_logo_dest=/usr/share/fastfetch/logos/mars
# Each theme's first wallpaper (a scheme's default_wallpaper, owner/repo/path in a wallpaper
# repo on GitHub, at its default_wallpaper_commit), kept at that path here: mars-theme links it
# until one is picked, and an image carries it, so a new machine shows it with no network
default_wallpapers=/usr/share/mars/wallpapers
wallpaper_max_bytes=$((64 * 1024 * 1024))
scheme_value() { sed -n "s/^$2 *= *[\"']\([^\"']*\)[\"'] *\(#.*\)\?$/\1/p" "$1"; }
# one line per wallpaper, or depth map beside one, not yet in place: PICTURE COMMIT SHA256
missing_wallpapers() {
  local scheme picture commit sha256 depth_sha256 depth
  for scheme in theme/schemes/*.toml; do
    picture=$(scheme_value "$scheme" default_wallpaper)
    [ -n "$picture" ] || continue
    commit=$(scheme_value "$scheme" default_wallpaper_commit)
    sha256=$(scheme_value "$scheme" default_wallpaper_sha256)
    depth_sha256=$(scheme_value "$scheme" default_wallpaper_depth_sha256)
    if [[ ! $picture =~ ^[A-Za-z0-9._-]+/[A-Za-z0-9._-]+/[A-Za-z0-9._/-]+$ || /$picture/ == */../* ||
      /$picture/ == *//* || ! $commit =~ ^[0-9a-f]{40}$ || ! $sha256 =~ ^[0-9a-f]{64}$ || ! $depth_sha256 =~ ^[0-9a-f]{64}$ ]]; then
      echo "$scheme: default_wallpaper needs owner/repo/path, its commit, its sha256 and its depth map's" >&2
      return 1
    fi
    [ -f "$default_wallpapers/$picture" ] || echo "$picture $commit $sha256"
    depth=${picture%.*}-depth.png
    [ -f "$default_wallpapers/$depth" ] || echo "$depth $commit $depth_sha256"
  done
}
# Mars's own sound theme (theme/sounds/mars-belen.toml, played from the folder its dir names): the
# files of shipped_from at shipped_commit, each checked against theme/sounds/mars-belen.sha256.
# Every event falls back to it, so a new machine has it with no network
mars_sounds=/usr/share/sounds/mars-belen
mars_sounds_catalog=theme/sounds/mars-belen.toml
mars_sounds_sums=theme/sounds/mars-belen.sha256
sound_max_bytes=$((8 * 1024 * 1024))
# one line per file of it missing or different: PATH URL SHA256
missing_mars_sounds() {
  local from commit sum path
  from=$(scheme_value $mars_sounds_catalog shipped_from)
  commit=$(scheme_value $mars_sounds_catalog shipped_commit)
  if [[ ! $from =~ ^[A-Za-z0-9._-]+/[A-Za-z0-9._-]+/[A-Za-z0-9._/-]+$ || /$from/ == */../* ||
    ! $commit =~ ^[0-9a-f]{40}$ ]]; then
    echo "$mars_sounds_catalog: shipped_from needs owner/repo/folder, and shipped_commit a commit" >&2
    return 1
  fi
  while read -r sum path; do
    if [[ ! $sum =~ ^[0-9a-f]{64}$ || ! $path =~ ^[A-Za-z0-9._/-]+$ || /$path/ == */../* ]]; then
      echo "$mars_sounds_sums: each line needs a sha256 and a path inside the theme" >&2
      return 1
    fi
    sha256sum -c --status <<<"$sum  $mars_sounds/$path" 2>/dev/null ||
      echo "$path https://raw.githubusercontent.com/${from%%/*}/$(cut -d/ -f2 <<<"$from")/$commit/${from#*/*/}/$path $sum"
  done <$mars_sounds_sums
}
# files in it that the sums no longer list
stale_mars_sounds() {
  [ -d $mars_sounds ] || return 0
  comm -23 <(cd $mars_sounds && find . -type f -printf '%P\n' | sort) \
    <(awk '{print $2}' $mars_sounds_sums | sort)
}
# the boot menu settings (root/etc/default/grub.d), only where GRUB is the bootloader
grub_here() { command -v grub-mkconfig >/dev/null && [ -f /boot/grub/grub.cfg ]; }
# The Hyprland session's default apps are Mars's own list in a data folder
# ($MARS_PREFIX/share/applications/hyprland-mimeapps.list, made by tools/mimeapps through
# tools/install: dev-install here, the package elsewhere). /etc/xdg is the admin's, and its
# list is read above every data folder, so the one an older apply.sh wrote there would hide
# the new one: it goes, only while every line of it is one that apply.sh wrote.
mimeapps_old=/etc/xdg/hyprland-mimeapps.list
mimeapps_old_ours() {
  [ -f $mimeapps_old ] || return 1
  [ "$(head -n1 $mimeapps_old)" = '[Default Applications]' ] &&
    ! tail -n +2 $mimeapps_old |
      grep -qvE '^[^=[:space:]]+=(com\.marslinux\.(files|viewer)|mpv)\.desktop;$'
}
# Docker, where it's installed, starts with the first `docker` command (docker.socket) and
# not at every boot: docker.service was the one unit that made boot wait for the network
# (network-online.target: 5.4 s of systemd-networkd-wait-online, then 1.7 s of its own), and
# dockerd + containerd stayed in memory for something used now and then. Left as it is
# where a container has a restart policy and so expects the daemon at boot; apply notes
# that decision in $docker_kept so check stops asking.
docker_kept=/var/lib/mars/docker-at-boot
docker_at_boot() { systemctl is-enabled -q docker.service 2>/dev/null && [ ! -e $docker_kept ]; }
# The boot partition (the EFI one: vfat on /boot, /efi or /boot/efi) is mounted when something
# first reads it and let go two minutes after the last use, where /etc/fstab mounted it at
# every boot; that is how systemd mounts one fstab doesn't list. Nothing reads it
# while the system starts, and everything else waited for its check and its mount (0.7 s
# where the driver for it loaded late). Unmounted, a power cut can't damage it either. A
# kernel update still finds the driver: kernel-modules-hook keeps the running kernel's.
# Done once, noted in $boot_part_kept, so a line changed back by hand stays;
# /etc/fstab.mars-old is the file as it was. Only the rewritten lines are checked (findmnt
# fails the whole file for any disk that isn't plugged in), and the new file takes the old
# one's place in one rename.
boot_part_kept=/var/lib/mars/boot-partition-on-demand
boot_part_line='^[^#[:space:]]+[[:space:]]+/(boot|efi|boot/efi)/?[[:space:]]+vfat[[:space:]]+[^[:space:]]+'
boot_part_lazy='noauto|x-systemd\.automount'
boot_part_at_boot() {
  [ ! -e $boot_part_kept ] &&
    grep -E "$boot_part_line" /etc/fstab 2>/dev/null | grep -qvE "$boot_part_lazy"
}
boot_part_on_demand() {
  local new=/etc/fstab.mars-new ok=0
  sed -E "/$boot_part_lazy/!s@($boot_part_line)@\\1,noauto,x-systemd.automount,x-systemd.idle-timeout=2min@" /etc/fstab >$new &&
    grep -E "$boot_part_line" $new >$new.lines && findmnt --verify --tab-file $new.lines >/dev/null &&
    chmod --reference=/etc/fstab $new && cp -p /etc/fstab /etc/fstab.mars-old &&
    mv $new /etc/fstab && systemctl daemon-reload || ok=1
  rm -f $new $new.lines
  return $ok
}
# What the last boot left in /tmp is set aside in one rename at boot and deleted a minute in;
# emptying it in place held every boot (root/etc/systemd/system/mars-tmp.service)
tmp_units=(mars-tmp.service mars-tmp-old.timer)
# Networks: networkd asks for an address on every cable, Wi-Fi card and modem, preferring a
# cable over Wi-Fi over a modem (root/etc/systemd/network/*.network, the installer's files with
# our header). Only where networkd is enabled and /etc/systemd/network holds no .network file
# but these: a machine whose networking was set up another way keeps it.
# Wi-Fi privacy: each network sees its own hardware address (root/etc/iwd/main.conf), and the
# hostname and the machine-wide DHCP identity stay off the networks the laptop joins
# (the .network files' drop-ins). Networks saved
# before this keep seeing the real address: /usr/lib/mars/root/wifi-network keep-saved pins them
# once, noted in $address_kept (its name from before the helper's), and main.conf goes in
# only after that. A saved network's own addresses and DNS servers (Settings > Wi-Fi) are
# /etc/systemd/network/10-mars-wifi-*.network, which /usr/lib/mars/root/wifi-network makes from
# 20-wlan.network and its drop-ins: made again on every apply (it changes only what is out of
# date), and not counted as a sign that networking was set up another way. Whether networkd is
# ours is decided here and recorded in $networkd_mark, which lists the .network files installed
# here; the helper sets its files up only while /etc/systemd/network holds nothing but those and
# its own. mars-wifi-network-tidy.path drops a network's when iwd forgets it, and every apply
# does again what it may have missed.
# The firewall (ufw): nothing comes in but what Mars allows, and everything goes out. Every
# change to it goes through /usr/lib/mars/root/firewall, under its lock: Mars's allowances (the profiles
# in root/etc/ufw/applications.d/mars), ufw turned on the first time only, the rules naming a
# changed profile updated, and ufw.service enabled so its rules come back at every boot.
ufw_profiles=root/etc/ufw/applications.d/mars
# one of Mars's repositories (/usr/lib/mars/root/repos) whose package list was never downloaded
lists_incomplete() {
  local repo dbpath
  dbpath=$(pacman-conf DBPath) || return 1
  for repo in $(pacman-conf --repo-list); do
    case $repo in core | extra | multilib) [ -e "${dbpath%/}/sync/$repo.db" ] || return 0 ;; esac
  done
  return 1
}
address_kept=/var/lib/mars/wifi-address-kept
networkd_mark=/var/lib/mars/networkd-ours
tidy_path=mars-wifi-network-tidy.path
# /usr/lib/mars/root/tripwire: a person is asked about each group their account gains (Confirm or
# Undo). The path unit starts a scan when /etc/group or /etc/gshadow change, the socket takes the
# answers, the scan service also runs at boot and after every apply; its first run records what is
# there and asks nothing
tripwire_units=(mars-tripwire.socket mars-tripwire-scan.path)
tripwire_known=/var/lib/mars-tripwire/known.json
# /usr/lib/mars/root/firewall: what each app may be reached on. The boot service makes every network
# public before one is up, the path unit starts the other when a network is joined or left, which
# also runs once at boot
firewall_path=mars-firewall-networks.path
firewall_services=(mars-firewall-boot.service mars-firewall-networks.service)
networkd_is_ours() {
  systemctl is-enabled -q systemd-networkd 2>/dev/null || return 1
  local f
  for f in /etc/systemd/network/*.network; do
    [ -e "$f" ] || continue
    [[ ${f##*/} =~ ^10-mars-wifi-([0-9a-f]{2}){1,32}\.network$ ]] && continue
    [ -f "root$f" ] || return 1
  done
}
networkd_names() {
  local f
  for f in root/etc/systemd/network/*.network; do echo "${f##*/}"; done
}
networkd_marked() {
  if networkd_is_ours; then
    [ "$(cat $networkd_mark 2>/dev/null)" = "$(networkd_names)" ]
  else
    [ ! -e $networkd_mark ]
  fi
}
network_files() {
  networkd_is_ours || return 0
  printf '%s\n' root/etc/systemd/network/*.network root/etc/systemd/network/*.network.d/*.conf
}
# The swap file: half the RAM, and with 8 GB or less all of it, up to 4 GiB (on 4 GB the
# first builds alone put 2.4 GB in swap)
mem_kb=$(awk '/^MemTotal/{print $2}' /proc/meminfo)
swap_gib=$(((mem_kb + 2097151) / 2097152))
small_gib=$(((mem_kb + 1048575) / 1048576))
[ $small_gib -gt 4 ] && small_gib=4
[ $swap_gib -lt $small_gib ] && swap_gib=$small_gib
# In a container (building an image) the kernel and its devices are the host's: files and
# units are put in place, and what would apply them to the running kernel waits for the first boot
own_kernel() { ! systemd-detect-virt -q --container; }
# MODULE loads after the restart, not now: an upgrade (this run's or an earlier one) replaced the
# running kernel, so no package owns its files any more (kept, vmlinuz too: a kernel built by
# hand puts none there), and a kernel a package owns here has the module (DKMS built it for that
# one only).
loads_after_restart() {
  local running=/usr/lib/modules/$(uname -r) kernel
  [ -e "$running/vmlinuz" ] && ! kernel_owner "$running" >/dev/null || return 1
  for kernel in /usr/lib/modules/*/vmlinuz; do
    kernel=${kernel%/vmlinuz}
    [ "$kernel" != "$running" ] && kernel_owner "$kernel" >/dev/null &&
      modinfo -k "${kernel##*/}" "$1" >/dev/null 2>&1 && return 0
  done
  return 1
}
# v4l2loopback (the cameras apps see) can't load now and loads after the restart
loopback_waits() { ! modprobe -nq v4l2loopback && loads_after_restart v4l2loopback; }
# an Intel IPU7 camera on this machine (its driver is loaded)
camera_here() { own_kernel && [ -d /sys/module/intel_ipu7 ]; }
can_hibernate() {
  own_kernel && [ -d /sys/firmware/efi ] && grep -qw disk /sys/power/state &&
    [ "$(findmnt -no FSTYPE /)" = ext4 ] &&
    [[ " $(root/etc/mars/boot-image-hooks) " == *" systemd "* ]]
}
# 0: the swap file fits, 2: it fits once the root reserve is 1%, 1: it doesn't
swap_room() {
  local size used avail reserve_over
  read -r size used avail < <(df --output=size,used,avail -B1G / | tail -1)
  reserve_over=$((size - used - avail - size / 100))
  [ $((avail - swap_gib)) -ge 10 ] && return 0
  [ $reserve_over -gt 0 ] && [ $((avail + reserve_over - swap_gib)) -ge 10 ] && return 2
  return 1
}
shopt -s nullglob
# The camera's drivers (src/mars-camera/kernel, the mars-camera-dkms repo as a submodule that
# setup.sh checks out on machines with an IPU7): one DKMS package
# that rebuilds itself for each kernel it allows (BUILD_EXCLUSIVE_KERNEL in its dkms.conf),
# copied to /usr/src again whenever its source changes here
camera_src=src/mars-camera/kernel
camera_version=$(sed -n 's/^PACKAGE_VERSION="\(.*\)"/\1/p' $camera_src/dkms.conf 2>/dev/null)
camera_kernels=$(sed -n 's/^BUILD_EXCLUSIVE_KERNEL="\(.*\)"/\1/p' $camera_src/dkms.conf 2>/dev/null)
camera_dkms=/usr/src/mars-camera-$camera_version
# The kernel its drivers are for: the installed one of the running kernel's kind, which is a newer
# one when an update has replaced it and the machine hasn't restarted yet. The running one's DKMS
# record is gone by then, while its modules stay (kernel-modules-hook), so DKMS refuses to install
# for it.
camera_kernel() {
  local running kind modules
  running=$(uname -r)
  kind=$(cat "/usr/lib/modules/$running/pkgbase" 2>/dev/null) || kind=
  for modules in /usr/lib/modules/*; do
    [ -n "$kind" ] && [ "$(cat "$modules/pkgbase" 2>/dev/null)" = "$kind" ] && kernel_owner "$modules" >/dev/null &&
      { echo "${modules##*/}"; return; }
  done
  echo "$running"
}
camera_kernel_pending() {
  camera_here && [ -n "$camera_version" ] && [[ $(camera_kernel) =~ $camera_kernels ]] || return 1
  ! diff -rq -x .git $camera_src $camera_dkms >/dev/null 2>&1 ||
    ! dkms status -m mars-camera -v "$camera_version" -k "$(camera_kernel)" 2>/dev/null | grep -q installed
}
# What the Galaxy Book fixes project installed for the camera, which this replaces: its
# copy of ipu-bridge (DKMS), and module files whose loopback options would win over ours.
# Also our own modules-load.d file, which loaded the loopback on every machine: it now loads
# with the IPU7's driver (softdep in root/etc/modprobe.d/mars-camera.conf).
old_camera_dkms() { dkms status -m ipu-bridge-fix 2>/dev/null | cut -d, -f1 | sort -u; }
old_camera_files=(/etc/modprobe.d/99-camera-relay-loopback.conf /etc/modprobe.d/intel-ipu7-camera.conf
  /etc/modules-load.d/intel-ipu7-camera.conf /etc/modules-load.d/v4l2loopback.conf
  /etc/modules-load.d/mars-camera.conf)
# and its own libcamera build over the package's (its gstreamer plugin stops pacman installing
# gst-plugin-libcamera) and its camera relay, which mars-camera replaces. Only files no package
# owns.
old_camera_build() {
  local f
  for f in /usr/lib/gstreamer-1.0/libgstlibcamera.so /usr/lib/libcamera.so.0.7.0 \
    /usr/lib/libcamera-base.so.0.7.0 /usr/libexec/libcamera/ipu3_ipa_proxy \
    /usr/libexec/libcamera/soft_ipa_proxy /usr/libexec/libcamera/v4l2-compat.so \
    /usr/bin/libcamera-bug-report /usr/local/bin/camera-relay /usr/local/bin/camera-relay-monitor \
    /usr/local/bin/camera-relay-gst /usr/local/share/camera-relay/camera-relay-systray.py \
    /usr/share/applications/camera-relay-systray.desktop \
    /etc/xdg/autostart/camera-relay-systray.desktop; do
    [ -e "$f" ] && ! pacman -Qqo "$f" >/dev/null 2>&1 && echo "$f"
  done
  return 0
}
# The camera service (root/etc/systemd/system/mars-camera.service) runs as the mars-camera user
# (root/etc/sysusers.d), whose group owns every real camera (73-mars-camera.rules). Its programs
# are the ones setup.sh built (make, into src/mars-camera/build), and where there's an IPU7 the
# Intel stack intel.sh built as the owner into ~/.local/opt/mars-camera: both copied here,
# root-owned, at the next apply, so the service never runs anything from a home folder.
camera_lib=/usr/lib/mars-camera
camera_built=src/mars-camera/build
camera_programs=(mars-camerad mars-camera-stream)
intel_built=$(getent passwd "$owner" | cut -d: -f6)/.local/opt/mars-camera
camera_user() { getent group mars-camera >/dev/null && getent passwd mars-camera >/dev/null; }
# The owner's files are read as the owner (apply runs as root)
as_owner() {
  if [ "$EUID" -eq 0 ] && [ "$owner" != root ]; then runuser -u "$owner" -- "$@"; else "$@"; fi
}
# A built program counts only as a plain file of the owner's (no link, which root would follow),
# and is read as them
camera_program_ok() {
  [ -n "$(as_owner find "$camera_built/$1" -maxdepth 0 -type f -user "$owner" 2>/dev/null)" ]
}
camera_program() { camera_program_ok "$1" && as_owner cat -- "$camera_built/$1"; }
camera_programs_pending() {
  local p
  for p in "${camera_programs[@]}"; do
    camera_program_ok "$p" && ! as_owner cat -- "$camera_built/$p" 2>/dev/null | cmp -s - "$camera_lib/$p" &&
      echo "$p"
  done
  return 0
}
# install_camera_file NAME MODE [SHA256]: build/NAME copied in root-owned, only when it is
# the file SHA256 pins if one is given
install_camera_file() {
  local temporary
  temporary=$(mktemp) || return 1
  if camera_program "$1" >"$temporary" && [ -s "$temporary" ] &&
    { [ -z "${3:-}" ] || sha256sum -c --status <<<"$3  $temporary"; } &&
    install -D -m"$2" -o root -g root "$temporary" "$camera_lib/$1"; then
    rm -f "$temporary"
  else
    rm -f "$temporary"
    return 1
  fi
}
# Auto framing's face finder, which src/mars-camera/face-model.sh downloaded into the build
# folder as face-finder.onnx: installed only as the file src/mars-camera/face-model pins (its
# sha256), read as the owner like the programs. Without it the streams run as before, with
# Auto framing unavailable. Each file is hashed at most once: the installed one first, the
# built one only when that differs. A finder under another name is an earlier pin's.
face_model=face-finder.onnx
read -r face_model_sha _ 2>/dev/null <src/mars-camera/face-model
face_model_pending() {
  [ -n "$face_model_sha" ] && camera_program_ok "$face_model" &&
    ! sha256sum -c --status <<<"$face_model_sha  $camera_lib/$face_model" 2>/dev/null &&
    [ "$(camera_program "$face_model" | sha256sum)" = "$face_model_sha  -" ]
}
stale_face_models() { find "$camera_lib" -maxdepth 1 -name '*.onnx' ! -name "$face_model" 2>/dev/null; }
# .built is the last thing intel.sh writes: a folder without it is mid-build. The stamp is its
# content and a list of every file (path, type, size, time, link target), recorded at install:
# the copy differs from the owner's folder (links out are dropped), so the two aren't compared
intel_stamp() {
  as_owner test -f "$intel_built/.built" || return 1
  as_owner cat -- "$intel_built/.built" &&
    as_owner find "$intel_built" -printf '%P\t%y\t%s\t%T@\t%l\n' | LC_ALL=C sort | sha1sum
}
intel_pending() {
  local stamp
  stamp=$(intel_stamp 2>/dev/null) || return 1
  [ "$stamp" != "$(cat "$camera_lib/.intel-stamp" 2>/dev/null)" ]
}
# A copy of the owner's folder, read as them through tar and written by root into a new folder
# beside the old one, then swapped in. Only plain files, folders and links inside the folder
# itself stay (a link out, to /dev/shm say, would load whatever the owner puts there later);
# nothing is writable but by root, and no file is setuid.
install_intel() {
  local new=$camera_lib/.intel-new old=$camera_lib/.intel-old link target stamp
  stamp=$(intel_stamp 2>/dev/null) || return 1
  rm -rf "$new" "$old"
  install -d -m755 "$camera_lib" "$new"
  (set -o pipefail; umask 022
    as_owner tar -C "$intel_built" -cf - . | tar -C "$new" -xf - --no-same-owner --no-same-permissions) &&
    [ -f "$new/.built" ] || { rm -rf "$new"; return 1; }
  find "$new" ! -type f ! -type d ! -type l -delete
  while IFS= read -r -d '' link; do
    target=$(readlink "$link")
    [[ $target == /* || /$target/ == */../* ]] && rm "$link"
  done < <(find "$new" -type l -print0)
  chown -hR root:root "$new"
  chmod -R u-s,g-sw,o-w "$new"
  [ -d "$camera_lib/intel" ] && mv "$camera_lib/intel" "$old"
  mv "$new" "$camera_lib/intel"
  rm -rf "$old"
  printf '%s\n' "$stamp" >"$camera_lib/.intel-stamp"
}
# Cameras the service owns (73-mars-camera.rules gave them its group) with a seat user's ACL
# left from before the rule (it stops new ones; one already on a node stays until it goes), or
# not the rule's 0660: taking an ACL off (setfacl -b) leaves the group its bits from before it
camera_acl_nodes() {
  local node
  for node in /dev/video* /dev/media* /dev/v4l-subdev* /dev/ipu7-psys*; do
    [ -c "$node" ] && [ "$(stat -c %G "$node")" = mars-camera ] || continue
    [[ $(udevadm info -q path -n "$node" 2>/dev/null) == /devices/virtual/* ]] && continue
    { getfacl -cp "$node" 2>/dev/null | grep -q '^user:[^:]' || [ "$(stat -c %a "$node")" != 660 ]; } &&
      echo "$node"
  done
  return 0
}

if [ "$mode" = check ]; then
  pending=()
  [ -n "${missing// }" ] && pending+=("install: $missing")
  [ -n "${as_deps// }" ] && pending+=("keep when other apps are removed: $as_deps")
  [ -n "${gone// }" ] && pending+=("remove: $gone")
  [ ${#aur_built[@]} -gt 0 ] && pending+=("install (AUR): ${aur_built[*]##*/}")
  for f in root/etc/udev/rules.d/*.rules root/etc/udev/hwdb.d/*.hwdb \
    root/etc/pacman.d/hooks/*.hook root/etc/systemd/system/* root/etc/systemd/system/*.d/*.conf \
    root/etc/systemd/networkd.conf.d/*.conf root/etc/systemd/sleep.conf.d/*.conf \
    root/etc/systemd/oomd.conf.d/*.conf \
    root/etc/sysctl.d/*.conf root/etc/modprobe.d/*.conf root/etc/modules-load.d/*.conf \
    root/etc/tmpfiles.d/*.conf root/etc/sysusers.d/*.conf root/etc/pam.d/* \
    root/usr/share/polkit-1/actions/*.policy; do
    [ -d "$f" ] && continue
    changed "$f" && pending+=("${f#root}")
  done
  for f in root/etc/mars/*; do
    helper_changed "$f" && pending+=("$helpers/${f##*/}")
  done
  old_helpers_left && pending+=("remove $old_helpers (the helpers' old copies; $helpers replaces them)")
  changed $ufw_profiles && pending+=("/${ufw_profiles#root/} (the firewall's allowances for Mars Link, the hotspot and LocalSend)")
  changed root/etc/os-release && pending+=("/etc/os-release (the system names itself Mars)")
  cmp -s $os_logo $os_logo_dest || pending+=("$os_logo_dest (the logo os-release names)")
  [[ $(cat $fetch_logo_dest 2>/dev/null) == "$fetch_logo_text" ]] ||
    pending+=("$fetch_logo_dest (the logo fetch tools show)")
  wallpapers=$(missing_wallpapers) || exit 2
  [ -n "$wallpapers" ] && pending+=("$default_wallpapers (each theme's first wallpaper)")
  sounds=$(missing_mars_sounds) || exit 2
  [ -n "$sounds$(stale_mars_sounds)" ] && pending+=("$mars_sounds (Mars's own sound theme)")
  changed root/etc/xdg/fastfetch/config.jsonc && pending+=("/etc/xdg/fastfetch/config.jsonc (fastfetch shows the Mars logo)")
  changed root/etc/xdg/xdg-terminals.list && pending+=("/etc/xdg/xdg-terminals.list (Ghostty is the terminal until one is chosen)")
  changed root/etc/pinentry/preexec && pending+=("/etc/pinentry/preexec (GnuPG asks for passphrases and PINs in the shell's own sheet)")
  mapfile -t -O ${#pending[@]} pending < <(root/etc/mars/sbctl-home check $sbctl_conf)
  snapper_limits_pending && pending+=("$snapper_conf: ${snapper_limits[*]} (how many undo points are kept, fewer when the disk runs short)")
  mimeapps_old_ours && pending+=("$mimeapps_old (the default apps are in Mars's own data folder now)")
  [ -e /run/mars-store/lock ] || pending+=("/run/mars-store (the Store's lock)")
  [ -e /run/ufw.lock ] && [ -e /run/xtables.lock ] || pending+=("/run/ufw.lock, /run/xtables.lock (the firewall's locks, for Settings > Firewall)")
  [ -d /run/mars-hotspot ] && [ -d /run/mars-link-setup ] && [ -d /run/mars-link-group ] ||
    pending+=("/run/mars-hotspot, /run/mars-link-setup, /run/mars-link-group (the hotspot's state folders, which the shell and mars-link watch)")
  fingerprint_dir_ready || pending+=("/run/mars-fingerprint (the fingerprint step of administrator prompts)")
  [ -e /usr/lib/systemd/system/linux-modules-cleanup.service ] &&
    ! systemctl is-enabled -q linux-modules-cleanup.service 2>/dev/null &&
    pending+=("enable linux-modules-cleanup (the old kernel's modules go after the restart)")
  own_kernel && [ ! -d /sys/module/v4l2loopback ] && ! loopback_waits &&
    pending+=("load v4l2loopback (the cameras apps see)")
  camera_user || pending+=("the mars-camera user (it owns the cameras)")
  for p in $(camera_programs_pending); do
    pending+=("$camera_lib/$p (the camera service)")
  done
  intel_pending && pending+=("$camera_lib/intel (Intel's camera stack, from ~/.local/opt/mars-camera)")
  face_model_pending && pending+=("$camera_lib/$face_model (Auto framing's face finder)")
  stale_models=$(stale_face_models)
  [ -n "$stale_models" ] && pending+=("remove $(tr '\n' ' ' <<<"$stale_models")(an earlier face finder)")
  [ -n "$(camera_acl_nodes)" ] && pending+=("the cameras stop being open to the logged-in user (apps get them through the camera service)")
  { [ -x $camera_lib/mars-camerad ] || [ -n "$(camera_programs_pending)" ]; } &&
    ! systemctl is-enabled -q mars-camera.service 2>/dev/null && pending+=("enable mars-camera.service (every camera)")
  camera_kernel_pending && pending+=("the camera's drivers (DKMS, for $(camera_kernel))")
  [ -n "$(old_camera_dkms)" ] && pending+=("remove $(old_camera_dkms | tr '\n' ' ')(the camera's drivers replace it)")
  for f in "${old_camera_files[@]}"; do
    [ -e "$f" ] && pending+=("remove $f (root/etc/modprobe.d/mars-camera.conf and modules-load.d/mars-camera-loopback.conf replace it)")
  done
  [ -n "$(old_camera_build)" ] && pending+=("remove the old camera relay and its libcamera build")
  if hw_pending=$(src/mars-hw/apply check); then
    [ -n "$hw_pending" ] && mapfile -t -O ${#pending[@]} pending <<<"$hw_pending"
  else
    pending+=("the hardware fixes (their check failed; apply says why)")
  fi
  for f in "${old_oomd_files[@]}"; do
    [ -e "$f" ] && pending+=("remove $f (root/etc/systemd/oomd.conf.d and the slices replace it)")
  done
  systemctl is-enabled -q systemd-oomd.service 2>/dev/null ||
    pending+=("enable systemd-oomd (closes the app stalling the desktop on memory)")
  [ "$(readlink $desktops_generator)" = /usr/lib/mars/root/desktops-generator ] || pending+=("link $desktops_generator (whose desktop the computer starts with)")
  [ "$(readlink $sleep_hook)" = /usr/lib/mars/root/sleep-hook ] || pending+=("link $sleep_hook (sleep log; Bluetooth, card reader off while asleep)")
  for f in root/etc/mkinitcpio.conf.d/*.conf; do
    not_here "$f" && continue
    changed "$f" && pending+=("${f#root} (boot image; rebuilds it)")
  done
  plymouth_ours && plymouth_unset && pending+=("/${plymouth_conf#root/} (the boot splash is Mars's)")
  no_time_zone && pending+=("/etc/localtime (UTC, until a time zone is set)")
  fwupd_conf_undecided && pending+=("Mars's fwupd settings, where /${fwupd_conf#root/} is still Mars's (fwupd quits when idle)")
  fwupd_refresh_off && pending+=("enable $fwupd_refresh (firmware updates are looked for hourly)")
  if grub_here; then
    for f in root/etc/default/grub.d/*.cfg; do
      changed "$f" && pending+=("${f#root} (boot menu, kernel options; rewrites /boot/grub/grub.cfg)")
    done
  fi
  docker_at_boot && pending+=("Docker starts on first use, not at every boot")
  boot_part_at_boot && pending+=("/etc/fstab: the boot partition is mounted when first read, not at every boot (from the next restart)")
  for unit in "${tmp_units[@]}"; do
    systemctl is-enabled -q $unit 2>/dev/null || pending+=("enable $unit (the last boot's /tmp is deleted after the boot, not during it)")
  done
  systemctl is-enabled -q mars-memory.service 2>/dev/null || pending+=("enable mars-memory (zswap)")
  [ -d /var/lib/mars-drivers ] || pending+=("/var/lib/mars-drivers (Settings > Drivers: a driver trial and the way back)")
  systemctl is-enabled -q mars-drivers-boot.service 2>/dev/null ||
    pending+=("enable mars-drivers-boot (a driver trial not kept goes back to the built-in driver)")
  for socket in "mars-energy.socket (CPU energy readings for Activity, the power panel and the camera)" "mars-power.socket (power mode, charge limit and when a sleep hibernates)" "mars-locale.socket (language and formats)" "mars-firewall.socket (Settings > Firewall)" "mars-wifi-network.socket (a Wi-Fi network's address, password and DNS)" "mars-fingerprint.socket (Settings > Fingerprint, administrator prompts)" "mars-secureboot.socket (turning Secure Boot on)" "mars-desktops.socket (signing in to another person's desktop)" "mars-people.socket (adding and removing people)"; do
    systemctl is-enabled -q "${socket%% *}" 2>/dev/null || pending+=("enable $socket")
    systemctl is-active -q "${socket%% *}" 2>/dev/null || pending+=("start $socket")
  done
  [ -e $swapfile ] && changed root/etc/systemd/zram-generator.conf &&
    pending+=("/etc/systemd/zram-generator.conf (zram off from the next boot; zswap instead)")
  if ! can_hibernate; then
    :
  elif [ -e $swapfile ]; then
    systemctl is-active -q swapfile.swap || pending+=("turn on $swapfile (hibernation)")
  else
    swap_room
    case $? in
      0) pending+=("create $swapfile, ${swap_gib} GiB (hibernation)") ;;
      2) pending+=("create $swapfile, ${swap_gib} GiB (hibernation), lowering ext4's root reserve to 1% for room") ;;
    esac
  fi
  for f in root/etc/polkit-1/rules.d/*.rules root/etc/sudoers.d/*; do
    changed_hidden "$f" && pending+=("${f#root}")
  done
  input_retired || pending+=("take accounts out of the input group, which lets programs read every key (from the next restart)")
  in_network || pending+=("add $owner to the network group (Wi-Fi; from the next login)")
  [ -e "$(record $old_wifi_rule)" ] && pending+=("remove /${old_wifi_rule#root/} (nothing uses it)")
  [ -e $old_wifi_helper ] && pending+=("remove $old_wifi_helper (/usr/lib/mars/root/wifi-network replaces it)")
  [ -e $old_store_policy ] && pending+=("remove $old_store_policy (renamed com.marslinux.store.policy)")
  shell_unseen && has_bash && pending+=("make zsh $owner's shell (the prompt and the commands in Settings; from the next login)")
  session_at_boot && pending+=("start the desktop at boot, at the lock screen (mars-session@$owner; from the next restart)")
  [ -e $old_keyd_config ] && pending+=("remove $old_keyd_config (Hyprland reads the Copilot key itself)")
  stub_resolv || pending+=("/etc/resolv.conf -> systemd-resolved's stub (VPN DNS)")
  [ -e /var/lib/mars-vpn/profiles.json ] || pending+=("mars-vpn profile list")
  [ -e $address_kept ] || pending+=("saved Wi-Fi networks keep their hardware address")
  for f in root/etc/iwd/*.conf; do
    changed "$f" && pending+=("${f#root} (a private address on new Wi-Fi networks; Wi-Fi restarts)")
  done
  for f in $(network_files); do
    changed "$f" && pending+=("${f#root} (addresses on cables, Wi-Fi and modems; the hostname stays off the network)")
  done
  networkd_marked || pending+=("$networkd_mark (whether Settings > Wi-Fi may set a network's addresses and DNS)")
  systemctl is-enabled -q $tidy_path 2>/dev/null || pending+=("enable $tidy_path (a forgotten Wi-Fi network's addresses and DNS go with it)")
  systemctl is-active -q $tidy_path 2>/dev/null || pending+=("start $tidy_path")
  for unit in $firewall_path "${firewall_services[@]}"; do
    systemctl is-enabled -q $unit 2>/dev/null || pending+=("enable $unit (apps are closed on public networks)")
  done
  systemctl is-active -q $firewall_path 2>/dev/null || pending+=("start $firewall_path")
  for unit in "${tripwire_units[@]}" mars-tripwire-scan.service; do
    systemctl is-enabled -q $unit 2>/dev/null || pending+=("enable $unit (you are asked about groups your account gains)")
  done
  for unit in "${tripwire_units[@]}"; do
    systemctl is-active -q $unit 2>/dev/null || pending+=("start $unit")
  done
  [ -e $tripwire_known ] || pending+=("a first look at the accounts' groups (/usr/lib/mars/root/tripwire)")
  mapfile -t -O ${#pending[@]} pending < <(root/etc/mars/vscode-patch check)
  mapfile -t -O ${#pending[@]} pending < <(root/etc/mars/firewall check)
  mapfile -t -O ${#pending[@]} pending < <(root/etc/mars/browser-hook check)
  mapfile -t -O ${#pending[@]} pending < <(root/etc/mars/printing check)
  for socket in "${print_sockets[@]}"; do
    grep -qxF "$socket" $turned_on_once 2>/dev/null || pending+=("enable $socket (printing: nothing runs until something asks for a printer)")
  done
  mapfile -t -O ${#pending[@]} pending < <(root/etc/mars/repos check)
  lists_incomplete && pending+=("download a repository's package list and upgrade (pacman -Syu)")
  mapfile -t -O ${#pending[@]} pending < <(root/etc/mars/fingerprint check)
  [ ${#pending[@]} -eq 0 ] && exit 0
  printf '%s\n' "${pending[@]}"
  exit 1
fi

[ "$EUID" -eq 0 ] || { echo "apply runs as root (setup.sh does this)" >&2; exit 1; }
set -e

# pacman hooks and the scripts they run (root/etc/pacman.d/hooks, root/etc/mars into $helpers), in
# place before the installs below so their hooks fire, with the app profiles the firewall's hook
# allows by name; what isn't executable here (a module the helpers import, a sourced library)
# isn't there either, and goes in first, so no helper runs without the code it imports
install -d -m755 -o root -g root "${helpers%/*}" $helpers
for src in root/etc/mars/*; do
  [ -f "$src" ] && [ ! -x "$src" ] && helper_changed "$src" && install -m644 -o root -g root "$src" "$helpers/${src##*/}"
done
for src in root/etc/mars/*; do
  [ -f "$src" ] && [ -x "$src" ] && helper_changed "$src" && install -m755 -o root -g root "$src" "$helpers/${src##*/}"
done
rm -f $old_wifi_helper
for src in root/etc/pacman.d/hooks/*.hook; do
  changed "$src" && install -Dm644 "$src" "/${src#root/}"
done
changed $ufw_profiles && install -Dm644 $ufw_profiles "/${ufw_profiles#root/}"

# Packages can fail for reasons outside this repo (a mirror mid-sync 404s): note it, apply
# everything else anyway, and exit 1 at the end so setup.sh reports it.
pkg_failed=0
# once MARKER CMD...: a step taken one time. MARKER notes that it is done, so what the person
# changes afterwards stays; a failure is noted like a package's and tried again next run.
once() {
  local marker=$1
  shift
  if "$@"; then install -Dm644 /dev/null "$marker"; else pkg_failed=1; fi
}
# put SRC [FLAG]: SRC at its place under /, and FLAG set to 1 when it's there; a failure is noted
# like a package's
put() {
  if install -Dm644 "$1" "/${1#root/}"; then
    [ -z "${2:-}" ] || printf -v "$2" 1
  else
    echo "couldn't install /${1#root/}" >&2
    pkg_failed=1
  fi
}
# sbctl's home, before any pacman run below: mars-undo's snapshot of this run's own update then
# holds /etc/sbctl/sbctl.conf, and the Secure Boot helper enrols only while every kept undo
# point does
/usr/lib/mars/root/sbctl-home apply $sbctl_conf || pkg_failed=1
# snapper's limits for the undo points, before this run's own update makes one and cleans up
snapper_limits_pending && once $snapper_limits_set set_snapper_limits
# Mars's pacman.conf (multilib on unless turned off, the machine's own lines in
# /etc/pacman.d/local.conf), before the installs below read it
/usr/lib/mars/root/repos || pkg_failed=1
for f in $(old_camera_build); do
  rm "$f"
done
rmdir /usr/libexec/libcamera /usr/local/share/camera-relay 2>/dev/null || true
rm -f $old_keyd_config
# what this setup replaced (anyrun: mars-shell's launcher), removed before the installs: a
# replaced package can provide its replacement's name (ghostty-git: "ghostty"), which hides
# that one from missing until it's gone. -n drops its config backups too; no -s: its
# dependencies stay (anyrun's gtk4-layer-shell is mars-shell's as well)
if [ -n "${gone// }" ]; then
  # a service of a package that goes would keep running from its deleted file until the next
  # restart (keyd, still grabbing the keyboards), and leave its enable link behind
  # shellcheck disable=SC2086
  for unit in $(pacman -Qlq $gone | grep -E '^/usr/lib/systemd/system/[^/]+\.(service|socket|timer|path)$'); do
    systemctl disable --now "${unit##*/}" 2>/dev/null || true
  done
  # shellcheck disable=SC2086
  pacman -Rn --noconfirm $gone || pkg_failed=1
  # shellcheck disable=SC2086
  missing=$(pacman -T $packages | tr '\n' ' ')
fi
# An upgrade removes the running kernel's modules, and nothing that needs one it hasn't loaded
# yet (the firewall's netfilter, v4l2loopback) loads until the restart. kernel-modules-hook
# keeps them, but only from the transaction after its own install: until then pacman gets the
# same two hooks from root/pacman-hooks (the same names, so they stand in for the package's,
# and a same-named hook in /etc/pacman.d/hooks still overrides them)
upgrade() {
  local dir hookdirs=(--hookdir "$PWD/root/pacman-hooks")
  for dir in $(pacman-conf HookDir); do hookdirs+=(--hookdir "$dir"); done
  pacman "${hookdirs[@]}" "$@"
}
# a repository just turned on (multilib) has no package list yet, and pacman refuses every
# transaction until it has: sync and upgrade together, never -Sy alone
if lists_incomplete; then
  echo "a repository's package list is missing (one was just turned on): syncing and upgrading first" >&2
  upgrade -Syu --noconfirm || pkg_failed=1
  # shellcheck disable=SC2086
  missing=$(pacman -T $packages | tr '\n' ' ')
fi
# setup.sh is a refresh, not an update (that's mars-update): it installs what's missing
# against the package lists as they are, and leaves everything else at its version. Only
# when that can't work does it sync and upgrade, the one way Arch supports (-Sy alone is a
# partial upgrade): the lists are older than the mirrors (the download 404s), or newer
# than the system (an earlier -Sy; installing alone would then be a partial upgrade).
if [ -n "${missing// }" ]; then
  # systemd-resolvconf (wg-quick's DNS = through resolved) conflicts with openresolv, and
  # --noconfirm answers pacman's "remove it?" with no: swap it out first
  if [[ " $missing " == *" systemd-resolvconf "* ]] && pacman -Q openresolv >/dev/null 2>&1; then
    pacman -Rdd --noconfirm openresolv || pkg_failed=1
  fi
  # A name the repos don't have (an AUR package listed without "aur:", a rename) would make
  # pacman refuse the whole list: install the rest and report it.
  sort_missing() {
    known=() unknown=()
    for p in $missing; do
      if pacman -Si "${p%%[<>=]*}" >/dev/null 2>&1; then known+=("$p"); else unknown+=("$p"); fi
    done
  }
  sort_missing
  # pacman -Qu succeeds when the lists have upgrades the system doesn't
  if [ ${#known[@]} -gt 0 ] && { pacman -Qu >/dev/null 2>&1 ||
    ! pacman -S --needed --noconfirm "${known[@]}"; }; then
    echo "installing ${known[*]} needs a system upgrade first (the package lists are out of date)" >&2
    pacman -Sy --noconfirm || pkg_failed=1
    sort_missing
    upgrade -Su --needed --noconfirm "${known[@]}" || pkg_failed=1
  fi
  [ ${#unknown[@]} -gt 0 ] && { echo "not in the repos: ${unknown[*]}" >&2; pkg_failed=1; }
fi
if [ -n "${as_deps// }" ]; then
  # shellcheck disable=SC2086
  pacman -D --asexplicit $as_deps >/dev/null || pkg_failed=1
fi
# AUR packages setup.sh built; -U pulls their dependencies from the repos. --noconfirm
# answers no to "X and Y are in conflict. Remove Y?" and the install fails (a listed package
# vs a hand-installed -git build of it): --ask=4 (ALPM_QUESTION_CONFLICT_PKG) answers yes,
# for this install only, since installing a package we listed is the point.
if [ ${#aur_built[@]} -gt 0 ]; then
  pacman -U --needed --noconfirm --ask=4 "${aur_built[@]}" || pkg_failed=1
fi

# VS Code's stylesheet loader (mars-vscode.hook reapplies it after every update)
/usr/lib/mars/root/vscode-patch || pkg_failed=1

# The system's name: /etc/os-release overrides the filesystem package's /usr/lib/os-release,
# and replaces the symlink systemd-tmpfiles makes to it only when nothing is there
changed root/etc/os-release && put root/etc/os-release
cmp -s $os_logo $os_logo_dest || install -Dm644 $os_logo $os_logo_dest
[[ $(cat $fetch_logo_dest 2>/dev/null) == "$fetch_logo_text" ]] ||
  printf '%s\n' "$fetch_logo_text" | install -Dm644 /dev/stdin $fetch_logo_dest
if wallpapers=$(missing_wallpapers); then
  while read -r picture commit sha256; do
    [ -n "$picture" ] || continue
    rest=${picture#*/*/}
    download=$(mktemp)
    if curl -fsSL --retry 3 --max-time 300 --max-filesize $wallpaper_max_bytes -o "$download" \
      "https://raw.githubusercontent.com/${picture%"/$rest"}/$commit/$rest" &&
      sha256sum -c --status <<<"$sha256  $download"; then
      install -Dm644 "$download" "$default_wallpapers/$picture"
    else
      echo "couldn't download $picture" >&2
      pkg_failed=1
    fi
    rm -f "$download"
  done <<<"$wallpapers"
else
  pkg_failed=1
fi
if sounds=$(missing_mars_sounds); then
  while read -r path url sha256; do
    [ -n "$path" ] || continue
    download=$(mktemp)
    if curl -fsSL --retry 3 --max-time 120 --max-filesize $sound_max_bytes -o "$download" "$url" &&
      sha256sum -c --status <<<"$sha256  $download"; then
      install -Dm644 "$download" "$mars_sounds/$path"
    else
      echo "couldn't download $mars_sounds/$path" >&2
      pkg_failed=1
    fi
    rm -f "$download"
  done <<<"$sounds"
  stale_mars_sounds | while read -r path; do rm -f "$mars_sounds/$path"; done
else
  pkg_failed=1
fi
changed root/etc/xdg/fastfetch/config.jsonc &&
  install -Dm644 root/etc/xdg/fastfetch/config.jsonc /etc/xdg/fastfetch/config.jsonc
# The terminal xdg-terminal-exec picks until Settings > Apps writes the user's own list
changed root/etc/xdg/xdg-terminals.list &&
  install -Dm644 root/etc/xdg/xdg-terminals.list /etc/xdg/xdg-terminals.list
# GnuPG's pinentry on a screen: mars-pinentry, then qt, then gtk (gnome3 needs gcr's prompter,
# which mars-core keeps for gnome-keyring)
changed root/etc/pinentry/preexec &&
  install -Dm644 root/etc/pinentry/preexec /etc/pinentry/preexec
mimeapps_old_ours && rm -f $mimeapps_old

# the Firefox family's startup hook (Zen, Firefox, LibreWolf...), which a running browser picks up
# at its next start, and the theme Chromium's first profile starts on
/usr/lib/mars/root/browser-hook || pkg_failed=1

# System users (root/etc/sysusers.d: mars-camera), before the udev rules that name their groups
for src in root/etc/sysusers.d/*.conf; do
  changed "$src" && put "$src"
done
camera_user || systemd-sysusers /etc/sysusers.d/mars-camera.conf || pkg_failed=1

# udev: the CPU files the power module writes itself, Wi-Fi power save on battery, the card
# reader's sleep, mars-link's USB accessories, the cameras' owner, PlayStation controllers, the
# monitors' DDC buses
# (root/etc/udev/rules.d; i2c-dev is loaded now, ddcutil's modules-load.d loads it at boot; the
# power_supply trigger below also sets the Wi-Fi's state now, and the last one replays "add" for
# the card reader and what hangs off it). The RAPL energy counters go back to the kernel's
# root-only mode: an older rule opened them to wheel, which only a reboot undid; users read
# them through mars-energy.socket.
rules=0
for src in root/etc/udev/rules.d/*.rules; do
  changed "$src" && put "$src" rules
done
if [ $rules = 1 ] && own_kernel; then
  udevadm control --reload
  udevadm trigger --settle --action=change --subsystem-match=video4linux --subsystem-match=media \
    --subsystem-match=intel-ipu7-psys --subsystem-match=dma_heap
  udevadm trigger --settle --action=change --subsystem-match=misc --sysname-match=v4l2loopback
  udevadm trigger --action=change --subsystem-match=usb --property-match='ID_USB_INTERFACES=*:0e????:*'
  udevadm trigger --action=add --subsystem-match=cpu --subsystem-match=power_supply
  udevadm trigger --action=change --subsystem-match=hidraw
  modprobe i2c-dev && udevadm trigger --action=change --subsystem-match=i2c-dev
  for counter in /sys/class/powercap/*rapl*/energy_uj; do
    [ -e "$counter" ] && chgrp root "$counter" && chmod 0400 "$counter"
  done
  for dev in /sys/bus/usb/devices/*; do
    [ "$(cat "$dev/idVendor" 2>/dev/null):$(cat "$dev/idProduct" 2>/dev/null)" = 05e3:0747 ] &&
      udevadm trigger --action=add --parent-match="$dev"
  done
fi
own_kernel && for node in $(camera_acl_nodes); do
  { setfacl -b "$node" && chmod 0660 "$node"; } || pkg_failed=1
done

# The camera: the loopback module on every machine (root/etc/modules-load.d at boot, loaded
# here too, with no devices: mars-camerad adds one per camera), then the IPU7's drivers. A
# module loaded with the old options (one "Built-in Camera" device) is loaded again with the
# new ones when nothing holds it, else at the next boot. A new ipu-bridge takes over at the next
# boot; the processing unit's driver loads right away.
modules=0 loopback_options=0
changed root/etc/modprobe.d/mars-camera.conf && loopback_options=1
for f in "${old_camera_files[@]}"; do
  [ -e "$f" ] && rm "$f" && modules=1
done
for src in root/etc/modprobe.d/*.conf root/etc/modules-load.d/*.conf; do
  [ "$src" = $graphics_pool ] && continue # with the boot image, below
  changed "$src" && put "$src" modules
done
if own_kernel; then
  if [ $loopback_options = 1 ] && [ -d /sys/module/v4l2loopback ]; then
    modprobe -r v4l2loopback 2>/dev/null || true
  fi
  [ $modules = 1 ] && { systemctl restart systemd-modules-load.service || pkg_failed=1; }
  if [ -d /sys/module/v4l2loopback ] || modprobe v4l2loopback; then
    :
  elif loopback_waits; then
    echo "v4l2loopback (the cameras apps see) loads after the restart: the kernel was replaced" >&2
  else
    pkg_failed=1
  fi
fi
for old in $(old_camera_dkms); do
  dkms remove "$old" --all >/dev/null || pkg_failed=1
  rm -rf "/usr/src/${old/\//-}"
done
if camera_kernel_pending; then
  dkms remove "mars-camera/$camera_version" --all >/dev/null 2>&1 || true
  rm -rf $camera_dkms
  cp -r $camera_src $camera_dkms
  rm -f $camera_dkms/.git
  drivers_kernel=$(camera_kernel)
  if dkms install "mars-camera/$camera_version" -k "$drivers_kernel"; then
    [ "$drivers_kernel" != "$(uname -r)" ] || modprobe intel-ipu7-psys || pkg_failed=1
  else
    pkg_failed=1
  fi
fi

# hwdb (root/etc/udev/hwdb.d); a hardware fix's own come with it (src/mars-hw)
hwdb=0
for src in root/etc/udev/hwdb.d/*.hwdb; do
  changed "$src" && put "$src" hwdb
done
if [ $hwdb = 1 ]; then
  systemd-hwdb update
  own_kernel && udevadm trigger --action=change --subsystem-match=input --property-match=ID_INPUT_KEYBOARD=1
fi

# Mars adds these on purpose: /usr/lib/mars/root/tripwire add makes the change and records it as
# known under its lock, so the person is never asked about Mars's own change. A person who pressed
# Undo on one of these gets it back at the next apply without being asked, on purpose: Mars needs
# them
added_on_purpose() { /usr/lib/mars/root/tripwire add "$owner" "$1" || pkg_failed=1; }
input_retired || /usr/lib/mars/root/tripwire retire input || pkg_failed=1
in_network || added_on_purpose network
shell_unseen && once $shell_kept to_zsh

# sudo drop-ins (root/etc/sudoers.d): each is checked with visudo on its own, then the whole
# config again once it's in place, and taken back out if that fails, so a bad file can't
# leave sudo unusable.
for src in root/etc/sudoers.d/*; do
  changed_hidden "$src" || continue
  dst=/${src#root/}
  if ! visudo -cqf "$src"; then
    echo "skipping $dst: visudo rejects it" >&2
    pkg_failed=1
    continue
  fi
  backup=$(mktemp)
  had=0
  if [ -e "$dst" ]; then
    if ! cp -p "$dst" "$backup"; then
      echo "skipping $dst: the one there couldn't be copied aside" >&2
      rm -f "$backup"
      pkg_failed=1
      continue
    fi
    had=1
  fi
  if install -Dm440 "$src" "$dst" && visudo -cq; then
    install -Dm644 "$src" "$(record "$src")"
  else
    echo "rolling back $dst: sudo's config doesn't parse with it" >&2
    if [ $had = 1 ]; then cp -p "$backup" "$dst"; else rm -f "$dst"; fi
    pkg_failed=1
  fi
  rm -f "$backup"
done

# mars-vpn: connect/disconnect without a password (polkit), the kill switch unit, networkd
# leaving wg-quick's routing rules alone, resolved's stub for VPN DNS, and the list of
# profiles in /etc/wireguard (vpn-helper keeps it current)
for src in root/etc/polkit-1/rules.d/*.rules; do
  changed "$src" && put "$src"
  ! changed "$src" && changed_hidden "$src" && install -Dm644 "$src" "$(record "$src")"
done
rm -f "/${old_wifi_rule#root/}" "$(record $old_wifi_rule)"
rm -f $old_store_policy
# polkit actions (the Store's password prompts): polkit reads them only from /usr/share, and
# picks up a changed one by itself
for src in root/usr/share/polkit-1/actions/*.policy; do
  changed "$src" && put "$src"
done
units=0
changed_sockets=" "
for f in "${old_oomd_files[@]}"; do
  [ -e "$f" ] && rm -f "$f" && units=1
done
for socket in mars-energy.socket mars-power.socket mars-locale.socket mars-firewall.socket mars-fingerprint.socket mars-secureboot.socket mars-wifi-network.socket mars-desktops.socket mars-people.socket $tidy_path $firewall_path "${tripwire_units[@]}"; do
  changed root/etc/systemd/system/$socket && changed_sockets+="$socket "
done
camera_restart=0
changed root/etc/systemd/system/mars-camera.service && camera_restart=1
# bluetoothd reads its command line (which plugins it loads) only when it starts, so a changed
# one takes a restart: Bluetooth devices drop for a moment and come back by themselves
bluetooth_restart=0
changed root/etc/systemd/system/bluetooth.service.d/mars-nearby.conf && bluetooth_restart=1
for src in root/etc/systemd/system/* root/etc/systemd/system/*.d/*.conf; do
  [ -d "$src" ] && continue
  changed "$src" && put "$src" units
done
[ $units = 1 ] && systemctl daemon-reload
[ $bluetooth_restart = 1 ] && { systemctl try-restart bluetooth.service || pkg_failed=1; }
# The camera service: its programs and Intel's stack copied in (see camera_lib above), then
# started again on what changed, which turns a camera in use off for a moment
for p in $(camera_programs_pending); do
  if install_camera_file "$p" 755; then camera_restart=1; else pkg_failed=1; fi
done
if intel_pending; then
  if install_intel; then camera_restart=1; else echo "couldn't copy $intel_built" >&2; pkg_failed=1; fi
fi
if face_model_pending; then
  if install_camera_file "$face_model" 644 "$face_model_sha"; then
    camera_restart=1
  else
    echo "couldn't install $face_model" >&2
    pkg_failed=1
  fi
fi
stale_face_models | xargs -r rm -f
if [ -x $camera_lib/mars-camerad ]; then
  systemctl is-enabled -q mars-camera.service || systemctl enable -q mars-camera.service
  if own_kernel && { [ $camera_restart = 1 ] || ! systemctl is-active -q mars-camera.service; }; then
    systemctl restart mars-camera.service || pkg_failed=1
  fi
fi
session_at_boot && once $session_kept systemctl enable -q "mars-session@$owner.service"
# systemd-oomd: kills the app (app.slice) or build (background.slice) that keeps the desktop
# stalled on memory; the limits are in root/etc/systemd/oomd.conf.d, read when it starts
oomd_conf=0
for src in root/etc/systemd/oomd.conf.d/*.conf; do
  changed "$src" && put "$src" oomd_conf
done
systemctl is-enabled -q systemd-oomd.service || systemctl enable -q systemd-oomd.service
if own_kernel && { [ $oomd_conf = 1 ] || ! systemctl is-active -q systemd-oomd.service; }; then
  systemctl restart systemd-oomd.service || pkg_failed=1
fi
# What stays root-only, handed to users one connection at a time; nothing runs until something
# connects. mars-energy.socket: one reading of the energy counters (/usr/lib/mars/root/energy), at most
# five a second across every reader, for Activity, the power panel, the camera and
# mars-power-bench. mars-power.socket: the power mode, the charge limit, when a sleep
# hibernates and the firmware switches, written for wheel (/usr/lib/mars/root/power checks each against what the machine
# offers), for the power panel and Settings > Lock & Sleep. mars-locale.socket: the language and formats, generated and set
# for wheel (/usr/lib/mars/root/locale takes only a UTF-8 locale glibc lists), for Settings > Date &
# Language. mars-firewall.socket: the firewall's state for anyone, and its switches as polkit
# allows the caller (/usr/lib/mars/root/firewall), for Settings > Firewall. mars-wifi-network.socket: a
# saved Wi-Fi network's settings for the active session, and its address, IP, DNS and
# password as polkit allows the caller (/usr/lib/mars/root/wifi-network), for the Wi-Fi panel;
# $tidy_path, which runs the same helper as root when iwd's saved networks change, and
# $firewall_path are kept running the same way. mars-fingerprint.socket: fingerprint for administrator prompts on (an
# admin's password) and off (the seat), and the one-shot offer of the fingerprint step
# (/usr/lib/mars/root/fingerprint), for Settings > Fingerprint and the administrator prompts.
# mars-desktops.socket: another person's desktop brought to the front, for whoever's locked one is in
# front, and whose starts first for an admin's password (/usr/lib/mars/root/desktops).
# mars-people.socket: adding and removing people for an admin's password (/usr/lib/mars/root/people).
# mars-secureboot.socket: Secure Boot's state for anyone, and enrolling sbctl's keys for an
# admin's password (/usr/lib/mars/root/secureboot), for the Welcome and Settings > Secure Boot. A changed
# socket file takes effect once the socket restarts. The tripwire units: see tripwire_units.
for socket in mars-energy.socket mars-power.socket mars-locale.socket mars-firewall.socket mars-fingerprint.socket mars-secureboot.socket mars-wifi-network.socket mars-desktops.socket mars-people.socket $tidy_path $firewall_path "${tripwire_units[@]}"; do
  systemctl is-enabled -q $socket || systemctl enable -q $socket
  if [[ $changed_sockets == *" $socket "* ]] || ! systemctl is-active -q $socket; then
    systemctl restart $socket || pkg_failed=1
  fi
done
systemctl is-enabled -q mars-tripwire-scan.service || systemctl enable -q mars-tripwire-scan.service
for unit in "${firewall_services[@]}"; do
  systemctl is-enabled -q $unit || systemctl enable -q $unit
done
# Printing: CUPS's and Avahi's sockets on, their settings (/usr/lib/mars/root/printing, which looks
# whether Avahi's socket is on), then the sockets listening
for socket in "${print_sockets[@]}"; do
  grep -qxF $socket $turned_on_once 2>/dev/null && continue
  if systemctl enable -q $socket; then
    install -d /var/lib/mars && echo $socket >>$turned_on_once
  else
    pkg_failed=1
  fi
done
$helpers/printing apply || pkg_failed=1
for socket in "${print_sockets[@]}"; do
  systemctl is-enabled -q $socket || continue
  systemctl is-active -q $socket || systemctl start $socket || pkg_failed=1
done
# a scan every run: the first look, and a group change made while the path unit restarted
systemctl start mars-tripwire-scan.service || pkg_failed=1
# /tmp on the disk (root/etc/tmpfiles.d/tmp.conf, the empty tmp.mount above): both take effect
# at the next boot, since the RAM disk can't come off while programs are using it.
store_dirs=0
changed root/etc/tmpfiles.d/mars-store.conf && store_dirs=1
hotspot_dirs=0
changed root/etc/tmpfiles.d/mars-hotspot.conf && hotspot_dirs=1
for src in root/etc/tmpfiles.d/*.conf; do
  changed "$src" && put "$src"
done
for unit in "${tmp_units[@]}"; do
  systemctl is-enabled -q $unit || systemctl enable -q $unit || pkg_failed=1
done
# The Store's lock and folders (root/etc/tmpfiles.d/mars-store.conf) are needed now, not at the
# next boot; only that file is applied, so /tmp above still waits for the boot
if [ $store_dirs = 1 ] || [ ! -e /run/mars-store/lock ]; then
  systemd-tmpfiles --create /etc/tmpfiles.d/mars-store.conf || pkg_failed=1
fi
# The firewall's locks (root/etc/tmpfiles.d/mars-firewall.conf): mars-firewall@.service binds
# them writable, so they are needed now, not at the next boot
if [ ! -e /run/ufw.lock ] || [ ! -e /run/xtables.lock ]; then
  systemd-tmpfiles --create /etc/tmpfiles.d/mars-firewall.conf || pkg_failed=1
fi
# The touch-offered flags (root/etc/tmpfiles.d/mars-fingerprint.conf): mars-fingerprint@.service
# binds the folder writable, so it is needed now, not at the next boot; check mode's test
if ! fingerprint_dir_ready; then
  systemd-tmpfiles --create /etc/tmpfiles.d/mars-fingerprint.conf || pkg_failed=1
fi
# Settings > Drivers: the folder its trial state lives in, watched by mars-core, needed now;
# and the boot unit that counts a trial's boots (/usr/lib/mars/root/drivers, the pacman hooks above)
if [ ! -d /var/lib/mars-drivers ]; then
  systemd-tmpfiles --create /etc/tmpfiles.d/mars-drivers.conf || pkg_failed=1
fi
# The hotspot helper's run folders (root/etc/tmpfiles.d/mars-hotspot.conf): mars-core and
# mars-link watch them from the session's start, so they are needed now, not at the next boot
if [ $hotspot_dirs = 1 ] || [ ! -d /run/mars-hotspot ] || [ ! -d /run/mars-link-setup ] ||
  [ ! -d /run/mars-link-group ]; then
  systemd-tmpfiles --create /etc/tmpfiles.d/mars-hotspot.conf || pkg_failed=1
fi
systemctl is-enabled -q mars-drivers-boot.service || systemctl enable -q mars-drivers-boot.service || pkg_failed=1
# kernel-modules-hook keeps the running kernel's modules after a kernel update until the
# restart, so a USB stick or a new device still works; this unit clears the old ones at boot
if [ -e /usr/lib/systemd/system/linux-modules-cleanup.service ]; then
  systemctl is-enabled -q linux-modules-cleanup.service || systemctl enable -q linux-modules-cleanup.service || pkg_failed=1
fi
# networkd only reads networkd.conf at start; the restart re-asks DHCP (a second's blip)
networkd=0
for src in root/etc/systemd/networkd.conf.d/*.conf; do
  changed "$src" && put "$src" networkd
done
[ $networkd = 1 ] && systemctl try-restart systemd-networkd
# The .network files and their Wi-Fi privacy drop-ins first, with each saved network's own
# file made again from them (networkctl reload asks DHCP again, a second's blip), then the
# saved networks pinned, then main.conf: iwd only reads it at start, so Wi-Fi is away for a
# few seconds and comes back on the same network with the same address.
network_reload=0
for src in $(network_files); do
  changed "$src" && put "$src" network_reload
done
# then the mark the helper reads, then the saved networks' files (it prints each one changed)
if networkd_is_ours; then
  mkdir -p "${networkd_mark%/*}"
  networkd_names >"$networkd_mark.new"
  chmod 644 "$networkd_mark.new"
  mv -f "$networkd_mark.new" $networkd_mark
else
  rm -f $networkd_mark
fi
rendered=$(/usr/lib/mars/root/wifi-network apply) || pkg_failed=1
[ -n "$rendered" ] && network_reload=1
[ $network_reload = 1 ] && networkctl reload
[ -e $address_kept ] || once $address_kept /usr/lib/mars/root/wifi-network keep-saved
if [ -e $address_kept ]; then
  iwd=0
  for src in root/etc/iwd/*.conf; do
    changed "$src" && put "$src" iwd
  done
  [ $iwd = 1 ] && systemctl try-restart iwd
fi
# PAM services (login, the lock screen, passwd): read at each use, nothing to reload
for src in root/etc/pam.d/*; do
  changed "$src" && put "$src"
done
# hibernation: sleep.conf.d is read at each sleep, nothing to reload
for src in root/etc/systemd/sleep.conf.d/*.conf; do
  changed "$src" && put "$src"
done
# The hardware fixes whose match fits this machine (src/mars-hw), as their packages lay them out;
# it says when the boot image or the menu needs making again for a fix's module option or kernel
# parameter, done once below with Mars's own
hw_needs=$(src/mars-hw/apply apply) || pkg_failed=1
ln -sfn /usr/lib/mars/root/sleep-hook $sleep_hook
install -d -m755 "${desktops_generator%/*}"
ln -sfn /usr/lib/mars/root/desktops-generator $desktops_generator
# the boot image leaves out the graphics driver where that is safe (root/etc/mkinitcpio.conf.d/mars.conf);
# before GRUB below, whose config looks at the image's hooks
initcpio=0
[[ $hw_needs == *initcpio* ]] && initcpio=1
for src in root/etc/mkinitcpio.conf.d/*.conf $graphics_pool; do
  not_here "$src" && continue
  changed "$src" && put "$src" initcpio
done
plymouth_ours && plymouth_unset && { install -Dm644 $plymouth_conf "/${plymouth_conf#root/}" && initcpio=1 || pkg_failed=1; }
no_time_zone && { ln -s /usr/share/zoneinfo/UTC /etc/localtime || pkg_failed=1; }
if fwupd_conf_undecided; then
  { ! fwupd_conf_ours || install -m640 $fwupd_conf "/${fwupd_conf#root/}"; } &&
    install -Dm644 $fwupd_conf "$(record $fwupd_conf)" || pkg_failed=1
fi
fwupd_refresh_off && { systemctl enable -q --now $fwupd_refresh || pkg_failed=1; }
[ $initcpio = 1 ] && { mkinitcpio -P || { pkg_failed=1; initcpio=0; }; }
# no boot menu where this is the only system, kernel options for a built-in card reader
# (root/etc/default/grub.d/mars.cfg, which asks /usr/lib/mars/root/boot-image-hooks, installed
# above, so a boot image rebuilt with other hooks rewrites the menu too); grub-mkconfig checks the new
# config before it replaces the old one
if grub_here; then
  grub=$initcpio
  [[ $hw_needs == *grub* ]] && grub=1
  for src in root/etc/default/grub.d/*.cfg; do
    changed "$src" && put "$src" grub
  done
  [ $grub = 1 ] && { grub-mkconfig -o /boot/grub/grub.cfg || pkg_failed=1; }
fi
boot_part_at_boot && once $boot_part_kept boot_part_on_demand
if docker_at_boot; then
  if grep -qsE '"RestartPolicy":\{"Name":"(always|unless-stopped|on-failure)"' /var/lib/docker/containers/*/hostconfig.json /dev/null; then
    install -Dm644 /dev/null $docker_kept
  else
    # the running daemon stays up; the change shows from the next boot
    systemctl disable -q docker.service && systemctl enable -q docker.socket || pkg_failed=1
  fi
fi
hibernate=0
can_hibernate && hibernate=1
if [ $hibernate = 1 ] && [ ! -e $swapfile ]; then
  fit=0
  swap_room || fit=$?
  [ $fit = 2 ] && tune2fs -m 1 "$(findmnt -no SOURCE /)"
  if [ $fit != 1 ]; then
    mkswap --file --size "${swap_gib}G" -U clear "$swapfile" ||
      { echo "couldn't make $swapfile: sleep stays plain suspend" >&2; rm -f "$swapfile"; pkg_failed=1; }
  fi
fi
if [ $hibernate = 1 ] && [ -e $swapfile ]; then
  systemctl is-enabled -q swapfile.swap || systemctl enable swapfile.swap
  systemctl is-active -q swapfile.swap || systemctl start swapfile.swap || pkg_failed=1
fi
# memory (root/etc/sysctl.d/90-mars-memory.conf, /usr/lib/mars/root/memory): reclaim settings and
# zswap in front of the swap file. Both apply live; dropping zram waits for a boot
# (turning it off now would decompress everything in it back into RAM at once).
for src in root/etc/sysctl.d/*.conf; do
  placed=0
  changed "$src" && put "$src" placed
  [ $placed = 1 ] && own_kernel && sysctl -q -p "/${src#root/}"
done
systemctl is-enabled -q mars-memory.service || systemctl enable mars-memory.service
own_kernel && { systemctl restart mars-memory.service || pkg_failed=1; }
# zram off only where the swap file is there to take over (without it zram is all the swap)
src=root/etc/systemd/zram-generator.conf
[ -e $swapfile ] && changed $src && put $src
stub_resolv || ln -sf /run/systemd/resolve/stub-resolv.conf /etc/resolv.conf
/usr/lib/mars/root/firewall apply || pkg_failed=1
/usr/lib/mars/root/fingerprint apply || pkg_failed=1
/usr/lib/mars/root/vpn-helper index
# The helpers' old copies, now that the units, hooks, rules, boot menu and PAM stack above name
# $helpers: only the names this repo installed there (and Python's cache of them), so anything else
# in the folder stays
if old_helpers_left; then
  for src in root/etc/mars/*; do
    if [ -f "$src" ]; then rm -f "$old_helpers/${src##*/}"; fi
  done
  rm -rf "$old_helpers/__pycache__"
  rmdir $old_helpers 2>/dev/null || true
fi
exit $pkg_failed
