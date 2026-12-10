node=$DISK_WINDOWS
case "$node" in *[0-9]) node=${node}p3 ;; *) node=${node}3 ;; esac
mkdir -p /run/mars-vmtest/mounted
mount -t ntfs-3g -o ro "$node" /run/mars-vmtest/mounted
