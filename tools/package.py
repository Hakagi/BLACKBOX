"""Build and verify a portable x64 ZIP from a locked release build."""
import argparse
import hashlib
import struct
import tomllib
from pathlib import Path
from zipfile import ZipFile, ZIP_DEFLATED

ROOT = Path(__file__).resolve().parents[1]
VERSION = tomllib.loads((ROOT / "Cargo.toml").read_text("utf-8"))["package"]["version"]
EXES = ("Blackbox.exe", "BlackboxCore.exe")
USER = ("README.txt", "LICENSE", "tools/Check-Windows.ps1", "Notices/*.txt",
        "Examples/Simulated-?.csv", "Examples/Before.ini", "Examples/After.ini")
SOURCE = USER + ("Cargo.toml", "Cargo.lock", "build.rs", "src/*.rs", "tools/package.py",
                 "README.md", "RELEASE.md", "CONTRIBUTING.md", "SECURITY.md",
                 ".gitignore", ".gitattributes", ".github/workflows/windows.yml",
                 ".github/ISSUE_TEMPLATE/*.yml", "docs/*.svg", "docs/index.html")


def files(patterns):
    for pattern in patterns:
        paths = sorted(ROOT.glob(pattern))
        if not paths:
            raise FileNotFoundError(pattern)
        for path in paths:
            if not path.is_file() or path.is_symlink():
                raise ValueError(path)
            yield path.relative_to(ROOT).as_posix()


def digest(data):
    return hashlib.sha256(data).hexdigest()


def package(build, dist):
    dist.mkdir(parents=True, exist_ok=True)
    target = dist / f"BLACKBOX-v{VERSION}-win64.zip"
    checks = {}
    with ZipFile(target, "x", ZIP_DEFLATED, compresslevel=9) as z:
        for name in EXES:
            data = (build / name).read_bytes()
            header = struct.unpack_from("<I", data, 60)[0]
            if data[:2] != b"MZ" or data[header:header + 6] != b"PE\0\0\x64\x86":
                raise ValueError(f"Expected x64 Windows executable {name}")
            if VERSION.encode("utf-16le") not in data:
                raise ValueError(f"Missing version resource in {name}. Check Windows SDK.")
            z.writestr(name, data)
            checks[name] = digest(data)
        z.writestr("SHA256SUMS.txt", "".join(f"{v}  {k}\r\n" for k, v in checks.items()))
        for name in files(USER):
            z.write(ROOT / name, name)
        for name in files(SOURCE):
            z.write(ROOT / name, "Source/" + name)
    with ZipFile(target) as z:
        if z.testzip() or len(set(z.namelist())) != len(z.namelist()):
            raise ValueError("Archive verification failed")
        for name in EXES:
            if digest(z.read(name)) != checks[name]:
                raise ValueError(f"Bad executable digest for {name}")
    checksum = digest(target.read_bytes())
    target.with_suffix(".zip.sha256").write_bytes(f"{checksum}  {target.name}\n".encode())
    print(target.name, target.stat().st_size, checksum)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--build", type=Path, default=ROOT / "target/release")
    parser.add_argument("--dist", type=Path, default=ROOT / "dist")
    args = parser.parse_args()
    package(args.build, args.dist)
