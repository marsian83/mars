import pathlib, re, subprocess, sys
src, out = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2])
roots = [pathlib.Path(a) for a in sys.argv[3:]]
chars = set(range(0x20, 0x250)) | set(range(0x2000, 0x2070)) | set(range(0x2190, 0x2200)) | set(range(0x2200, 0x2300)) | set(range(0x2500, 0x2600)) | set(range(0xe0a0, 0xe0d8)) | set(range(0x2600, 0x27c0)) | set(range(0x2b00, 0x2c00))
for f in [f for r in roots for pat in ('*.qml', '*.js', '*.rs', '*.json') for f in r.rglob(pat)]:
    text = f.read_text(errors='ignore')
    chars |= {ord(c) for c in text if ord(c) > 0x7f}
    chars |= {int(h, 16) for h in re.findall(r'\\u\{?([0-9a-fA-F]{4,6})\}?', text)}
    chars |= {int(h, 16) for h in re.findall(r'String\.fromCodePoint\(0x([0-9a-fA-F]+)\)', text)}
out.mkdir(exist_ok=True)
unicodes = ','.join(f'U+{c:04X}' for c in sorted(chars))
for font in src.iterdir():
    subprocess.run(['pyftsubset', str(font), f'--unicodes={unicodes}', '--layout-features=*',
                    '--no-hinting', '--desubroutinize', f'--output-file={out / font.name}'], check=True)
print(len(chars), 'codepoints')
