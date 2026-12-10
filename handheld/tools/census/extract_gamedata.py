#!/usr/bin/env python3
"""Build the text-only game-data folder used by census.py from the original .pk3 files.

  python3 extract_gamedata.py <Alice1/bin/base> <VorpalFix/base or -> <out>

out/base   : pak0 text files (.scr .st .tik .cam .shader .mus .tlk ...), pak2 *.mus, pak4
out/vorpal : pak6_VorpalFix text files (override base)
out/bsp/maps/<map>.ent / .models : BSP lumps 14 (entities) and 13 (brush models)
About 16 MB; the .pk3 files themselves are never changed.
"""
import os, struct, sys, zipfile

BINARY = ('.wav', '.ska', '.tan', '.lip', '.tga', '.skb', '.jpg', '.ftx', '.cik', '.bsp', '.roq', '.mp3')


def text_files(pk3, out, only=None):
    with zipfile.ZipFile(pk3) as z:
        for n in z.namelist():
            low = n.lower()
            if n.endswith('/') or low.endswith(BINARY) or low.startswith(('fonts/', 'gfx/', 'pics/')):
                continue
            if only and not low.endswith(only):
                continue
            dst = os.path.join(out, *n.split('/'))
            os.makedirs(os.path.dirname(dst), exist_ok=True)
            with open(dst, 'wb') as f:
                f.write(z.read(n))


def bsp_lumps(pk3, out):
    os.makedirs(os.path.join(out, 'maps'), exist_ok=True)
    with zipfile.ZipFile(pk3) as z:
        for n in z.namelist():
            if n.lower().startswith('maps/') and n.lower().endswith('.bsp'):
                d = z.read(n)
                lump = lambda i: struct.unpack('<ii', d[12 + i * 8:20 + i * 8])
                base = os.path.join(out, 'maps', os.path.basename(n)[:-4])
                o, l = lump(14); open(base + '.ent', 'wb').write(d[o:o + l])
                o, l = lump(13); open(base + '.models', 'wb').write(d[o:o + l])


def main():
    base, vorpal, out = sys.argv[1:4]
    text_files(os.path.join(base, 'pak0.pk3'), os.path.join(out, 'base'))
    text_files(os.path.join(base, 'pak2.pk3'), os.path.join(out, 'base'), only=('.mus',))
    text_files(os.path.join(base, 'pak4_english.pk3'), os.path.join(out, 'base'))
    if vorpal != '-':
        text_files(os.path.join(vorpal, 'pak6_VorpalFix.pk3'), os.path.join(out, 'vorpal'))
    bsp_lumps(os.path.join(base, 'pak0.pk3'), os.path.join(out, 'bsp'))
    print('ok ->', out)


if __name__ == '__main__':
    main()
