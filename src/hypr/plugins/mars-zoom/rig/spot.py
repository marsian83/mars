"""spot.py wallpaper FILE | corner FILE X Y: a 1920x1080 picture whose colour says which spot it is, and whether a picture's top left corner shows the spot X Y (a colour step is up to 8 px)"""

import struct
import subprocess
import sys

WIDTH, HEIGHT, NEAR = 1920, 1080, 12
MOST = 255


def wallpaper(path):
    row = lambda y: b"".join(bytes((x * MOST // WIDTH, y * MOST // HEIGHT, 0)) for x in range(WIDTH))
    picture = b"P6 %d %d %d\n" % (WIDTH, HEIGHT, MOST) + b"".join(row(y) for y in range(HEIGHT))
    subprocess.run(["magick", "ppm:-", path], input=picture, check=True)


def corner(path, x, y):
    pixel = subprocess.run(["magick", path, "-crop", "1x1+4+4", "-depth", "8", "rgb:-"], capture_output=True, check=True).stdout
    red, green, _ = struct.unpack("3B", pixel[:3])
    spot = (red * WIDTH // MOST, green * HEIGHT // MOST)
    wanted = (int(x), int(y))
    print(*(wanted if all(abs(a - b) <= NEAR for a, b in zip(spot, wanted)) else spot))


{"wallpaper": wallpaper, "corner": corner}[sys.argv[1]](*sys.argv[2:])
