python3 -I - <<'PY'
import os
import struct

VENDOR = "4d617273-766d-7465-7374-66696c6c3031"
ATTRIBUTES = struct.pack("<I", 0x7)
written = 0
for size in (4096, 512, 64, 8):
    while True:
        path = f"/sys/firmware/efi/efivars/VmtestFill{written:05d}-{VENDOR}"
        try:
            with open(path, "wb", buffering=0) as variable:
                variable.write(ATTRIBUTES + os.urandom(size))
        except OSError:
            break
        written += 1
print(f"wrote {written} filler variables")
PY
