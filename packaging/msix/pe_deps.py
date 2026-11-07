"""Print the DLLs (found in the same folder) that the given executables need,
transitively. Pure-Python PE import reader, no dependencies.

    python pe_deps.py tools/dvdstyler dvdauthor.exe spumux.exe
"""
import struct
import sys
from pathlib import Path


def imports(path: Path) -> list[str]:
    data = path.read_bytes()
    pe = struct.unpack_from('<I', data, 0x3C)[0]
    if data[pe:pe + 4] != b'PE\0\0':
        return []
    nsec = struct.unpack_from('<H', data, pe + 6)[0]
    opt_size = struct.unpack_from('<H', data, pe + 20)[0]
    opt = pe + 24
    magic = struct.unpack_from('<H', data, opt)[0]
    dd = opt + (96 if magic == 0x10B else 112)  # data directories
    imp_rva = struct.unpack_from('<I', data, dd + 8)[0]
    secs = []
    for i in range(nsec):
        o = opt + opt_size + i * 40
        vsize, va, rsize, raw = struct.unpack_from('<IIII', data, o + 8)
        secs.append((va, max(vsize, rsize), raw))

    def off(rva):
        for va, size, raw in secs:
            if va <= rva < va + size:
                return rva - va + raw
        raise ValueError(rva)

    names = []
    if imp_rva:
        o = off(imp_rva)
        while True:
            name_rva = struct.unpack_from('<I', data, o + 12)[0]
            if name_rva == 0:
                break
            n = off(name_rva)
            names.append(data[n:data.index(b'\0', n)].decode('ascii'))
            o += 20
    return names


def closure(folder: Path, roots: list[str]) -> list[str]:
    local = {p.name.lower(): p for p in folder.iterdir() if p.is_file()}
    seen, todo = set(), [r.lower() for r in roots]
    while todo:
        name = todo.pop()
        if name in seen or name not in local:
            continue
        seen.add(name)
        todo.extend(d.lower() for d in imports(local[name]))
    return sorted(local[n].name for n in seen)


if __name__ == '__main__':
    for f in closure(Path(sys.argv[1]), sys.argv[2:]):
        print(f)
