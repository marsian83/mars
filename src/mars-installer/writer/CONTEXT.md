# writer

Puts the root image on the install target (S8), reads it back, checks the live medium at boot
(B1), and at ISO build time seals the image and signs the medium (`mars-image-seal`). The image
format, the block sums and the parallel write are ported from MIT code; those files carry its
copyright line and the port is listed in the repo's `NOTICE.md`.

## The image format

`root.sfs` is a squashfs 4.0 holding one regular file, the raw Btrfs image, followed by a
trailer:

```
[ squashfs, as mksquashfs wrote it, padded to 4096 ]
[ zeros up to a whole 4096-byte sector, so the file stays sector-sized ]
[ XXH64 (seed 0) of block 0's stored bytes ] ... [ of block N-1's ]   little-endian u64 each
[ "MARSSUM1" ]
```

- The kernel and `unsquashfs` read no further than the superblock's `bytes_used`, so a sealed
  image still mounts: try-live mounts this same file.
- The writer takes only this shape and refuses anything else before touching the target:
  zstd, one file in the root directory (2 inodes), no fragment (`-no-fragments`), a block
  size from 4 KiB to 16 MiB, a file size that is a whole number of 4096-byte sectors. squashfs
  lists every block's stored size in the file's inode, so each block's place on the target is
  known before anything is decoded, and blocks decode in any order.
- A block-list entry of 0 is a block mksquashfs found all zeros and did not store (squashfs's
  own sparse block). Its sum is the XXH64 of no bytes.
- `mksquashfs` flags live in one place (`seal/image_seal.rs`): `-comp zstd -b 256K
  -no-fragments -noappend -no-xattrs -all-root`. mksquashfs honours `SOURCE_DATE_EPOCH`.

## Why per-block sums when the whole file is hashed at boot

B1 hashes the whole image, but on a machine whose RAM can't keep it cached the write reads
blocks off the stick a second time, and squashfs data blocks carry no checksum. Each block's
stored bytes are checked against the sum before they are decoded, so a stick that returns
different bytes the second time fails the write and names the block.

## Every block is written

The design this is ported from skips blocks that decode to all zeros. That is correct only
while no filesystem structure points at an all-zero block, which held there only because the
build forced compression, and it already caused one EIO in a shipped file. On a reused disk
behind a fresh LUKS volume an unwritten block reads back as noise, not zeros. The writer writes
every block, sparse ones included (as zeros); the cost is writing the image's free space once.

## No mmap, so no SIGBUS

A read error on a mapped file arrives as SIGBUS. In a process with other threads the only
sound handler is to exit, and Rust has no sound way to jump out of a handler back into the
code that faulted. Exiting would end the engine mid-install. So the image is read with
`pread` only (`FileExt::read_exact_at`): a stick that errors or vanishes gives `EIO`,
`ENODEV` or a short read, which become `WriteError::MediumRead` like any other error. The
tests cut the image short mid-write to show it.

What this gave up: the ported writer asked `mincore` which blocks the boot check left cached
and wrote those first. That needs a mapping; it is not ported.

## The write

- One reader thread reads blocks in file order, so the stick's readahead stays sequential, and
  drops the pages it read every 16 MiB (`POSIX_FADV_DONTNEED`), since each block is copied out.
- 4 to 16 workers (the CPU count, clamped) check the sum, decode with zstd and `pwrite` with
  `O_DIRECT`. The queue between them holds as many blocks as there are workers, so the reader is
  never more than about twice the worker count ahead: memory stays bounded on a 4 GB machine.
- `O_DIRECT` needs the buffer's address, the length and the offset aligned to the device's
  logical sector. Buffers are aligned to 4096 by address arithmetic (`aligned.rs`), and the
  image shape guarantees whole 4096-byte blocks at 4096-byte offsets. A 4Kn disk is covered.
- `open_target_for_writing` opens `O_WRONLY | O_DIRECT | O_EXCL`. On a block device `O_EXCL`
  makes the kernel refuse (`EBUSY`) a device that is mounted or held by dm, md or another
  exclusive opener, in any mount namespace. On a regular file Linux ignores `O_EXCL` without
  `O_CREAT`, so the tests can't show it.
- The target's size is read by seeking to its end, which works for block devices and files.
  A target smaller than the image is refused before anything is written.
- The first error wins and stops the reader; workers drain the queue without writing, so no
  thread can block on a full queue. `WriteError::touched_target` is false only for errors found
  before the pipeline starts (the image's shape, the target's size).
- Cancel is the caller's flag, checked by the reader before each block. Blocks already queued
  still land (at most about twice the worker count). A cancelled write is `Cancelled` even if
  every block landed, and is not fsynced.
- Progress goes to the caller's thread: on the first block, then at most every 100 ms, then
  once at the end.

## The read-back

`write` returns the XXH64 of every block as it was written (8 bytes per 256 KiB, about 320 KB
for a 10 GiB image). `verify` reads the target back with `O_DIRECT`, so the answer comes from
the device and not the page cache, and compares. It does not read the stick again. A drive's
own cache may still answer; S8's `btrfs scrub` is the second read-back.

## The medium check (B1)

- `mars-image/manifest` is text: the line `mars-image-manifest 1`, then one line per file,
  `<sha256 hex> <bytes> <path>`, paths relative to the medium's root, sorted. Names are UTF-8,
  plain relative and one line, or the build fails.
- `mars-image/manifest.minisig` is made by the `minisign` command (Ed25519 over a BLAKE2b
  prehash, its default) and checked by `minisign-verify` with legacy signatures refused. The
  engine passes the release key as the base64 line of the `.pub` file, built into the engine.
- The seal tool checks the signature it just made with the public key it is given, so a
  mismatched key pair fails the build instead of every boot.
- Sizes are checked before hashing, so a missing or cut-short file is named at once.
- Hashing runs on a thread of its own at the idle I/O class. Linux keeps the I/O priority per
  thread; a pooled thread (tokio's blocking pool) would carry the idle class into whatever it
  runs next, such as the write.
- Scope: the key ships on the same medium, so this catches a broken, mixed or partial stick,
  not someone who rebuilt the ISO.

## Tests

`cargo test` needs squashfs-tools (`mksquashfs`, `unsquashfs`) and `minisign`. Temp files go
under `CARGO_TARGET_TMPDIR`, because `O_DIRECT` needs a filesystem that supports it (tmpfs
does only since Linux 6.6). Faults the ported C tests injected with `LD_PRELOAD` (short and
interrupted reads and writes, `EIO`, failed allocations) are std's `read_exact_at` and
`write_all_at` loops and Rust's allocation rules here; data races are ruled out by the type
system, so the race test became repeated writes of a 64-block image compared byte for byte.

Only a real disk can show: `EBUSY` from `O_EXCL` on a mounted or held device, `O_DIRECT` on a
4Kn drive and through dm-crypt, a stick pulled mid-write (`ENODEV` rather than a short read),
`fsync` on a USB bridge that lies about flushing, and the throughput.
