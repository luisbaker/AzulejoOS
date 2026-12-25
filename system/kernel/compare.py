# SPDX-License-Identifier: MIT
"""Compares two folders, each with linux-omamobile-*.pkg.tar.zst and images/.

compare.py OURS ORIGINAL   (Markdown on the output; needs the programs zstd and lz4)
"""
import hashlib, io, re, struct, subprocess, sys, tarfile, zlib
from pathlib import Path

IMAGES = ("boot", "init_boot", "vendor_boot", "vendor_kernel_boot", "dtbo")
# What only names the compiler, not a choice.
TOOLS = re.compile(r"CONFIG_(CC_VERSION_TEXT|(CLANG|LLD|AS|LD|GCC|RUSTC|PAHOLE)_\w*VERSION)$")


def package(folder):
    """The package's files, by their path under usr/lib/modules/<release>."""
    (path,) = folder.glob("linux-omamobile-*.pkg.tar.zst")
    raw = subprocess.run(["zstd", "-dcq", str(path)], stdout=subprocess.PIPE, check=True).stdout
    files = {}
    with tarfile.open(fileobj=io.BytesIO(raw)) as t:
        for m in t:
            if m.isfile() and m.name.startswith("usr/lib/modules/"):
                files[m.name.split("/", 4)[4]] = t.extractfile(m).read()
    return path.stat().st_size, files


def config(kernel):
    at = kernel.index(b"IKCFG_ST") + 8
    text = zlib.decompressobj(31).decompress(kernel[at:]).decode()
    found = {}
    for line in text.splitlines():
        if m := re.fullmatch(r"(CONFIG_\w+)=(.*)|# (CONFIG_\w+) is not set", line):
            found[m[1] or m[3]] = m[2] if m[1] else "n"
    return found


def vendor(image):
    """The start-up memory's files and the device trees of a vendor boot image, header 4."""
    page, = struct.unpack_from("<I", image, 12)
    size, = struct.unpack_from("<I", image, 24)
    head, dtb_size = struct.unpack_from("<II", image, 2096)
    up = lambda n: -(-n // page) * page
    ramdisk = image[up(head):up(head) + size]
    dtb = image[up(head) + up(size):][:dtb_size]
    if ramdisk[:4] == b"\x02\x21\x4c\x18":
        ramdisk = subprocess.run(["lz4", "-dcq"], input=ramdisk, stdout=subprocess.PIPE, check=True).stdout
    files, at = {}, 0
    while ramdisk[at:at + 6] == b"070701":
        f = [int(ramdisk[at + 6 + 8 * i:at + 14 + 8 * i], 16) for i in range(13)]
        name = ramdisk[at + 110:at + 109 + f[11]].decode()
        data = at + (110 + f[11] + 3) // 4 * 4
        if name == "TRAILER!!!":
            break
        files[name] = (oct(f[1]), ramdisk[data:data + f[6]])
        at = data + (f[6] + 3) // 4 * 4
    return files, dtb


def some(names, most=40):
    names = sorted(names)
    more = f" and {len(names) - most} more" if len(names) > most else ""
    return (", ".join(f"`{n}`" for n in names[:most]) + more) or "none"


def sets(title, a, b):
    print(f"\n### {title}\n\n{len(a)} here, {len(b)} there, {sum(a[k] == b[k] for k in a.keys() & b.keys())} the same to the byte.\n")
    print("- Only here:", some(a.keys() - b.keys()))
    print("- Only there:", some(b.keys() - a.keys()))


def main():
    ours, theirs = Path(sys.argv[1]), Path(sys.argv[2])
    (size_a, a), (size_b, b) = package(ours), package(theirs)
    print("## Our kernel and Omamobile's\n")
    for files, who in ((a, "Ours"), (b, "Theirs")):
        line = re.search(rb"Linux version [ -~]+", files["vmlinuz"])
        print(f"- {who}: `{line[0].decode() if line else '?'}`")

    ca, cb = config(a["vmlinuz"]), config(b["vmlinuz"])
    differ = [k for k in sorted(ca.keys() | cb.keys()) if ca.get(k) != cb.get(k)]
    real = [k for k in differ if not TOOLS.match(k)]
    print(f"\n### Settings\n\n{len(ca)} here, {len(cb)} there; {len(real)} differ, besides {len(differ) - len(real)} that name the compiler.\n")
    if real:
        print("| Setting | Ours | Theirs |\n| --- | --- | --- |")
        for k in real[:60]:
            print(f"| {k} | {ca.get(k, '(absent)')} | {cb.get(k, '(absent)')} |")
        print("::warning::the kernel's settings differ from the original's:", *real[:10], file=sys.stderr)

    ko = lambda f: {k: v for k, v in f.items() if k.endswith(".ko")}
    ma, mb = ko(a), ko(b)
    sets("Modules", ma, mb)
    if ma.keys() != mb.keys():
        print("::warning::the lists of modules differ", file=sys.stderr)
    for f in ("modules.builtin", "modules.order"):
        la, lb = (sorted(x.get(f, b"").split()) for x in (a, b))
        print(f"- `{f}`:", "the same list" if la == lb else "**another list**")

    dt = lambda f: {k: v for k, v in f.items() if k.endswith(".dtb")}
    da, db = dt(a), dt(b)
    sets("Device trees", da, db)
    cheetah = "dtbs/exynos/google/gs201-cheetah.dtb"
    print("- The Pixel 7 Pro's:", "the same" if da.get(cheetah) == db.get(cheetah) else "**different**")

    ia, ib = ({i: (d / "images" / f"{i}.img").read_bytes() for i in IMAGES} for d in (ours, theirs))
    ra, ta = vendor(ia["vendor_kernel_boot"])
    rb, tb = vendor(ib["vendor_kernel_boot"])
    sets("The start-up memory", ra, rb)
    print("- Different:", some(k for k in ra.keys() & rb.keys() if ra[k] != rb[k]))
    print("- The device trees beside it:", "the same" if ta == tb else "**different**")

    print("\n### Sizes\n\n| File | Ours | Theirs | |\n| --- | ---: | ---: | --- |")
    total = lambda f: sum(map(len, f.values()))
    rows = [("package", size_a, size_b, ""),
            ("kernel", len(a["vmlinuz"]), len(b["vmlinuz"]), a["vmlinuz"] == b["vmlinuz"]),
            ("modules", total(ma), total(mb), ma == mb)]
    rows += [(f"{i}.img", len(ia[i]), len(ib[i]), ia[i] == ib[i]) for i in IMAGES]
    for name, x, y, same in rows:
        print(f"| {name} | {x:,} | {y:,} | {'' if same == '' else 'same' if same else 'differs'} |")
    print("\nOther bytes are expected in the kernel and modules: another build of the same compiler, and another builder's name.")


main()
