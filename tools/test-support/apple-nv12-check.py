"""Optional numerical check for the actual Apple silicon converter on another host.

Requires Python 3.11+, Unicorn 2.1.4 and Rust with the aarch64-apple-darwin
standard library. No SDK, Apple framework or real-time clock is simulated.
"""
import json
import os
from pathlib import Path
import random
import shutil
import struct
import subprocess
import tempfile

import unicorn
from unicorn import arm64_const as arm

ROOT = Path(__file__).resolve().parents[2]
TARGET = "aarch64-apple-darwin"
WRAPPER = """#![no_std]
#[allow(dead_code)]
mod convert;

#[unsafe(no_mangle)]
pub unsafe extern "C" fn check(
    rgba: *const u8, above: *mut u8, below: *mut u8, uv: *mut u8, width: usize,
) -> bool {
    let w = width & 0x7ffe;
    // The caller supplies two contiguous input rows and disjoint output rows.
    unsafe {
        convert::nv12_pair(
            core::slice::from_raw_parts(rgba, w * 8),
            core::slice::from_raw_parts_mut(above, w),
            core::slice::from_raw_parts_mut(below, w),
            core::slice::from_raw_parts_mut(uv, w),
        ).is_ok()
    }
}
"""


def build(directory):
    """Link a freestanding function with the Rust toolchain's own linker."""
    source = ROOT / "crates/program/src/video"
    (directory / "convert").mkdir()
    for name in ("convert.rs", "convert/neon.rs"):
        shutil.copyfile(source / name, directory / name)
    runner = directory / "runner.rs"
    runner.write_text(WRAPPER, encoding="ascii")

    def rustc(*args):
        return subprocess.check_output(["rustc", *args], cwd=ROOT, text=True).strip()

    host = next(line[6:] for line in rustc("-vV").splitlines() if line.startswith("host: "))
    linker = Path(rustc("--print", "sysroot")) / "lib/rustlib" / host / "bin/rust-lld"
    if os.name == "nt":
        linker = linker.with_suffix(".exe")
    obj = directory / "runner.o"
    rustc("--edition", "2024", "--crate-type", "lib", "-C", "opt-level=3",
          "-C", "panic=abort", "--target", TARGET, "--emit=obj", "-o", obj, runner)
    binary = directory / "verification"
    subprocess.run([linker, "-flavor", "darwin", "-arch", "arm64", "-platform_version",
                    "macos", "11.0", "14.0", "-e", "_check", "-o", binary, obj], check=True)
    return binary.read_bytes()


def load(raw):
    """Only the locally linked Mach-O text segment and its entry are needed."""
    assert struct.unpack_from("<II", raw) == (0xFEEDFACF, 0x0100000C)
    cursor = 32
    text = entry = None
    for _ in range(struct.unpack_from("<I", raw, 16)[0]):
        tag, length = struct.unpack_from("<II", raw, cursor)
        if tag == 0x19 and raw[cursor + 8:cursor + 14] == b"__TEXT":
            text = struct.unpack_from("<QQQQ", raw, cursor + 24)
        if tag == 0x80000028:
            entry = struct.unpack_from("<Q", raw, cursor + 8)[0]
        cursor += length
    assert text and entry
    base, size, offset, count = text
    assert offset == 0 and entry < count <= size <= 1 << 20
    cpu = unicorn.Uc(unicorn.UC_ARCH_ARM64, unicorn.UC_MODE_ARM)
    cpu.mem_map(base, size)
    cpu.mem_write(base, raw[:count])
    cpu.mem_map(0x20000000, 0x50000)
    cpu.reg_write(arm.UC_ARM64_REG_SP, 0x2004FF00)
    return cpu, base + entry


def reference(src, width):
    y = bytes((66*r + 129*g + 25*b + 4224) >> 8 for r, g, b, _ in struct.iter_unpack("4B", src))
    uv = bytearray()
    for i in range(0, width * 4, 8):
        r, g, b = [sum(src[i + k + j] for k in (0, 4, width*4, width*4 + 4)) for j in range(3)]
        uv.extend([128 + ((-38*r - 74*g + 112*b + 512) >> 10),
                   128 + ((112*r - 94*g - 18*b + 512) >> 10)])
    return y[:width], y[width:], uv


def verify(cpu, entry, src, width, shift):
    pointers = [0x20000020 + i*65536 + (shift + i*5) % 16 for i in range(4)]
    cpu.mem_write(pointers[0], src)
    pad = b"\xa5" * 16
    for dst in pointers[1:]:
        cpu.mem_write(dst - 16, b"\xa5" * (width + 32))
    for index, arg in enumerate([*pointers, width]):
        cpu.reg_write(arm.UC_ARM64_REG_X0 + index, arg)
    stop = 0x20041000
    cpu.reg_write(arm.UC_ARM64_REG_X30, stop)
    cpu.emu_start(entry, stop, count=100000)
    assert cpu.reg_read(arm.UC_ARM64_REG_PC) == stop
    assert cpu.reg_read(arm.UC_ARM64_REG_X0) == 1
    for i, (dst, expected) in enumerate(zip(pointers[1:], reference(src, width), strict=True)):
        actual = bytes(cpu.mem_read(dst - 16, width + 32))
        assert actual == pad + expected + pad, (width, shift, i)
    assert bytes(cpu.mem_read(pointers[0], width * 8)) == src


def main():
    if not __debug__:
        raise SystemExit("Run with Python assertions enabled")
    with tempfile.TemporaryDirectory() as root:
        cpu, entry = load(build(Path(root)))
    rng = random.Random(45828)
    widths = list(range(2, 68, 2)) + [540, 720, 960, 1080, 1280, 1920]
    for width in widths:
        for shift in range(16):
            verify(cpu, entry, rng.randbytes(8 * width), width, shift)
        for color in [0, 255, 0xFF00, 0xFF0000, 0xFFFFFF, 0xFFFFFFFF]:
            verify(cpu, entry, color.to_bytes(4, "little") * (2 * width), width, 7)
    print(json.dumps(dict(target=TARGET, emulator=unicorn.__version__, row_pairs=22*len(widths),
                          widths=widths, alignment_offsets=16, output_bytes=22*3*sum(widths),
                          mismatched=0, padding_unchanged=True, source_unchanged=True)))


if __name__ == "__main__":
    main()
