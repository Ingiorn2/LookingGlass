#!/usr/bin/env python3
"""Small x86 helper for fgamex86.dll / cgamex86.dll: find a string, who uses it, disassemble.

  dll.py <dll> str <text>            VA of each occurrence of the C string
  dll.py <dll> xref <va>             code addresses whose instruction holds the 4-byte VA
  dll.py <dll> event <text>          Event objects named <text> and the functions that register them
  dll.py <dll> dis <va> [n]          disassemble n instructions (default 80) from va
  dll.py <dll> func <va>             disassemble from va until ret (max 400 instructions)
Floats in [imm] are printed when they look like constants (fld/fmul dword ptr [addr]).
"""
import struct, sys
import pefile
from capstone import Cs, CS_ARCH_X86, CS_MODE_32


class Dll:
    def __init__(self, path):
        self.pe = pefile.PE(path, fast_load=True)
        self.base = self.pe.OPTIONAL_HEADER.ImageBase
        self.data = self.pe.get_memory_mapped_image()
        self.text = next(s for s in self.pe.sections if s.Name.startswith(b'.text'))
        self.cs = Cs(CS_ARCH_X86, CS_MODE_32)

    def strings(self, text):
        b = text.encode() + b'\0'
        out, i = [], self.data.find(b)
        while i >= 0:
            if i == 0 or self.data[i - 1] == 0:
                out.append(self.base + i)
            i = self.data.find(b, i + 1)
        return out

    def xref(self, va):
        needle = struct.pack('<I', va)
        lo = self.text.VirtualAddress
        hi = lo + self.text.Misc_VirtualSize
        out, i = [], self.data.find(needle, lo)
        while 0 <= i < hi:
            out.append(self.base + i)
            i = self.data.find(needle, i + 1)
        return out

    def insn_at(self, va):
        """The instruction that contains byte va (scan back up to 8 bytes)."""
        for back in range(1, 9):
            start = va - back
            for ins in self.cs.disasm(self.data[start - self.base:start - self.base + 16], start, 1):
                if ins.address + ins.size > va:
                    return ins
        return None

    def float_at(self, va):
        off = va - self.base
        if 0 <= off < len(self.data) - 4:
            return struct.unpack('<f', self.data[off:off + 4])[0]

    def dis(self, va, n=80, stop_ret=False):
        off = va - self.base
        lines = []
        for ins in self.cs.disasm(self.data[off:off + n * 15], va):
            note = ''
            if 'dword ptr [0x' in ins.op_str:
                a = int(ins.op_str.split('[0x')[1].split(']')[0], 16)
                f = self.float_at(a)
                if f is not None and 1e-6 < abs(f) < 1e7:
                    note = f'   ; {f:g}'
            if 'qword ptr [0x' in ins.op_str:
                a = int(ins.op_str.split('[0x')[1].split(']')[0], 16)
                o = a - self.base
                if 0 <= o < len(self.data) - 8:
                    note = f"   ; {struct.unpack('<d', self.data[o:o + 8])[0]:g}"
            if ins.mnemonic == 'push' and ins.op_str.startswith('0x'):
                a = int(ins.op_str, 16)
                o = a - self.base
                if 0 <= o < len(self.data) - 1:
                    s = self.data[o:o + 60].split(b'\0')[0]
                    if len(s) >= 3 and all(32 <= c < 127 for c in s):
                        note = f'   ; "{s.decode()}"'
            lines.append(f'{ins.address:08x}  {ins.mnemonic:6} {ins.op_str}{note}')
            n -= 1
            if n <= 0 or (stop_ret and ins.mnemonic == 'ret'):
                break
        return '\n'.join(lines)


def main():
    d = Dll(sys.argv[1])
    cmd, arg = sys.argv[2], sys.argv[3]
    if cmd == 'str':
        for va in d.strings(arg):
            print(hex(va))
    elif cmd == 'xref':
        for va in d.xref(int(arg, 16)):
            ins = d.insn_at(va)
            print(hex(va), ins and f'{ins.address:08x} {ins.mnemonic} {ins.op_str}')
    elif cmd == 'event':
        for s in d.strings(arg):
            for x in d.xref(s):
                ins = d.insn_at(x)
                print('string', hex(s), 'used at', ins and f'{ins.address:08x} {ins.mnemonic} {ins.op_str}')
    elif cmd == 'dis':
        print(d.dis(int(arg, 16), int(sys.argv[4]) if len(sys.argv) > 4 else 80))
    elif cmd == 'func':
        print(d.dis(int(arg, 16), 400, stop_ret=True))


if __name__ == '__main__':
    main()
