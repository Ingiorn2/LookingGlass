#!/usr/bin/env python3
"""Census: what the original Alice data asks for that Looking Glass does not handle.

Looking Glass does not interpret .scr/.st scripts; each level is hand-written Rust.
So "supported" here means: the name (class, key, script object, thread, animation,
TIKI command) is referenced by the Rust code that runs for that map. The check is
textual and approximate; it points at where to look, it does not prove behaviour.

Input  : --game  folder with base/ (pak0 text files), optional vorpal/ (overrides base),
                 bsp/maps/<map>.ent (+ .models) = BSP lumps 14 and 13 (see extract_bsp.py)
         --src   Looking Glass src/ folder
         --notes optional TSV of playtest findings: map<TAB>what (merged into report)
Output : --out   folder: report.md (compact), census.json (everything)

Run    : python3 -I census.py --game /mnt/project-files/game-data --src src --out census_out
"""
import argparse, collections, json, os, re, sys

# ---------------------------------------------------------------- configuration
# Rust files (by path fragment) that belong to a map. A file that matches no map is
# "generic" (shared by every map). Map name itself always matches.
ALIASES = {
    'gvillage': ['village'],
    'pandemonium': [],
    'fortress1': ['fortress', 'school_return'],
    'fortress2': ['beyond'],
    'skool1': ['school.rs', 'school/'],
    'skool2': ['school2', 'gym'],
    'potears1': ['pool'],
    'rchess1': ['chess.rs', 'chess/'],
}
# Files whose mentions do not mean the game supports something (tests, autoplay).
IGNORE_FILE = re.compile(r'(_check|check\.rs|/check/|_route|route\.rs|route_steps|playtest|_tests?\.rs|audit|probe)')
# Entity classes that are compiled into the BSP or are pure editor helpers.
IGNORE_CLASS = {'worldspawn', 'light', 'info_null', 'info_notnull'}
# Keys that every entity has or that are read through generic code.
COMMON_KEYS = {'classname', 'origin', 'model', 'targetname', 'angle', 'angles', 'scale', '_color', 'light'}
# TIKI frame commands that animation_events.rs executes (client/server side).
TIKI_HANDLED = {'sound', 'attachmodel', 'removeattachedmodel', 'hideweapon', 'surface',
                'emitteron', 'emitteroff', 'spawngib'}
# Script calls that decorations.rs reads from the map script for props (generic support).
DECOR_HANDLED = {'anim', 'bind', 'notsolid', 'solid', 'stationary', 'rendereffects', 'noshadow'}
# Script command families: used to say what an unreferenced object would do.
FAMILY = [
    ('движение', r'^(move|rotate|pendulum|bind|unbind|followpath|time$|speed$|bounce|jumpto|attach|detach|lookat|turnto|setangle|origin$|angles?$)'),
    ('видимость', r'^(show|hide|solid|notsolid|remove|alpha|fade|scale|setsize|rendereffects|surface)'),
    ('анимация', r'^(anim|setanim|waitfor|playdialog|morph|unmorph|headwatch|eyeswatch)'),
    ('ИИ', r'^(ai_|attack|runto|walkto|fly|health|visiondistance|nodamage|takedamage|ignore|enemy|setenemy|turnspeed|behavior|state|immortal|wake)'),
    ('звук', r'(sound|music|stopsound|loopsound)'),
    ('триггер', r'^(trigger|triggerable|nottriggerable|thread|activate|use$|start$|stop$|open|close|lock|unlock)'),
]

LIT = re.compile(r'"((?:[^"\\\n]|\\.)*)"')
WORD = re.compile(r'[A-Za-z_][A-Za-z0-9_]*')


def family(cmd):
    c = cmd.lower()
    for name, rx in FAMILY:
        if re.search(rx, c):
            return name
    return 'прочее'


# ---------------------------------------------------------------- Looking Glass index
class Code:
    def __init__(self, src, maps):
        self.files = {}  # rel path -> (set of lowercase literals, set of lowercase words, joined literal text)
        for root, _, names in os.walk(src):
            for n in names:
                if not n.endswith(('.rs', '.json', '.toml', '.txt')):
                    continue
                p = os.path.join(root, n)
                rel = os.path.relpath(p, src).replace(os.sep, '/')
                if IGNORE_FILE.search(rel):
                    continue
                t = open(p, encoding='utf-8', errors='replace').read()
                lits = [m.group(1).lower() for m in LIT.finditer(t)]
                self.files[rel] = (set(lits), set(w.lower() for w in WORD.findall(t)), '\n'.join(lits))
        self.owner = {}  # rel -> set(maps) ; empty = generic
        for rel in self.files:
            own = set()
            for m in maps:
                frags = [m] + ALIASES.get(m, [])
                if any(f in rel for f in frags):
                    own.add(m)
            # 'school' alias must not grab school2 files
            if 'skool1' in own and 'school2' in rel:
                own.discard('skool1')
            if 'fortress1' in own and 'fortress_route' in rel:
                own.discard('fortress1')
            self.owner[rel] = own

    def where(self, token, words=True):
        """Return (strong files, weak files) mentioning token: literal / identifier or inside a literal."""
        t = token.lower()
        strong, weak = [], []
        rx = None
        for rel, (lits, ws, joined) in self.files.items():
            if t in lits:
                strong.append(rel)
                continue
            if words and t in ws:
                weak.append(rel)
                continue
            if len(t) >= 5:
                rx = rx or re.compile(r'(?<![a-z0-9_])' + re.escape(t) + r'(?![a-z0-9_])')
                if rx.search(joined):
                    weak.append(rel)
        return strong, weak

    def prefix(self, token, mp):
        """Files of this map or generic ones that hold a literal prefix like "ambient_" of token."""
        t = token.lower()
        out = []
        for rel, (lits, _, _) in self.files.items():
            if self.owner[rel] and mp not in self.owner[rel]:
                continue
            if any(len(l) >= 4 and l.endswith('_') and t.startswith(l) for l in lits):
                out.append(rel)
        return out

    def status(self, token, mp, words=True):
        """ok: strong ref in this map's or generic code; other: only other maps' code;
        weak: only identifiers/substrings; none: nowhere."""
        strong, weak = self.where(token, words)
        here = [f for f in strong if not self.owner[f] or mp in self.owner[f]]
        if here:
            return 'ok', here
        if strong:
            return 'other', strong
        if weak:
            return 'weak', weak
        return 'none', []


# ---------------------------------------------------------------- game data
class Game:
    def __init__(self, root):
        self.roots = [os.path.join(root, 'vorpal'), os.path.join(root, 'base')]
        self.bsp = os.path.join(root, 'bsp', 'maps')

    def path(self, rel):
        rel = rel.replace('\\', '/').lstrip('/')
        for r in self.roots:
            for cand in (rel, rel.lower()):
                p = os.path.join(r, cand)
                if os.path.isfile(p):
                    return p
        return None

    def read(self, rel):
        p = self.path(rel)
        return open(p, encoding='latin1').read() if p else None

    def maps(self):
        return sorted(n[:-4] for n in os.listdir(self.bsp) if n.endswith('.ent'))

    def entities(self, mp):
        t = open(os.path.join(self.bsp, mp + '.ent'), encoding='latin1').read()
        return [dict(re.findall(r'"([^"]*)"\s+"([^"]*)"', b)) for b in re.findall(r'\{(.*?)\}', t, re.S)]


def strip_comments(t):
    t = re.sub(r'/\*.*?\*/', ' ', t, flags=re.S)
    return re.sub(r'//[^\n]*', '', t)


def script_text(game, mp):
    """maps/<map>.scr plus its #includes, minus the shared libraries (scripts/)."""
    seen, out = set(), []

    def go(rel):
        rel = rel.lower()
        if rel in seen:
            return
        seen.add(rel)
        t = game.read(rel)
        if t is None:
            return
        for inc in re.findall(r'#include\s+"([^"]+)"', t):
            if not inc.lower().startswith('scripts/'):
                go(inc)
        out.append((rel, strip_comments(t)))
    go('maps/%s.scr' % mp)
    return out


def tiki(game, rel, cache={}):
    """Parse a .tik: statemap, init commands, frame commands per clip (with includes)."""
    rel = rel.replace('\\', '/').lower()
    if not rel.startswith('models/'):
        rel = 'models/' + rel
    if rel in cache:
        return cache[rel]
    cache[rel] = None
    t = game.read(rel)
    if t is None:
        return None
    t = strip_comments(t)
    info = {'statemap': None, 'init': collections.Counter(), 'frame': collections.Counter(), 'classname': None}
    for inc in re.findall(r'\$include\s+(\S+)', t):
        sub = tiki(game, inc)
        if sub:
            info['init'].update(sub['init']); info['frame'].update(sub['frame'])
            info['statemap'] = info['statemap'] or sub['statemap']
            info['classname'] = info['classname'] or sub['classname']
    m = re.search(r'statemap\s+(\S+)', t)
    if m:
        info['statemap'] = m.group(1)
    m = re.search(r'\bclassname\s+(\S+)', t)
    if m:
        info['classname'] = m.group(1)
    # init { server { cmd ... } }
    m = re.search(r'\binit\s*\{(.*?)\n\}', t, re.S)
    if m:
        for line in m.group(1).splitlines():
            w = line.split()
            if w and w[0] not in ('server', 'client', '{', '}'):
                info['init'][w[0].lower()] += 1
    # animations: lines "<frame> <cmd> ..." inside server/client blocks
    m = re.search(r'\banimations\s*\{(.*)', t, re.S)
    if m:
        for line in m.group(1).splitlines():
            w = line.split()
            if len(w) >= 2 and (w[0].isdigit() or w[0] in ('entry', 'enter', 'exit', 'first', 'last')):
                info['frame'][w[1].lower()] += 1
    cache[rel] = info
    return info


def statemap(game, rel, cache={}):
    rel = rel.replace('\\', '/').lower()
    if rel in cache:
        return cache[rel]
    t = game.read(rel)
    info = None
    if t is not None:
        t = strip_comments(t)
        anims, behaviors, conds = set(), set(), set()
        for blk in re.findall(r'\b(?:legs|torso)\s*\{(.*?)\}', t, re.S):
            for line in blk.splitlines():
                if ':' in line:
                    a = line.split(':')[0].strip()
                    if a and WORD.fullmatch(a):
                        anims.add(a)
        behaviors = set(re.findall(r'\bbehavior\s+(\w+)', t))
        for blk in re.findall(r'\bstates\s*\{(.*?)\}', t, re.S):
            for line in blk.splitlines():
                if ':' in line:
                    for c in WORD.findall(line.split(':', 1)[1]):
                        if c.isupper():
                            conds.add(c)
        info = {'anims': anims, 'behaviors': behaviors, 'conds': conds}
    cache[rel] = info
    return info


# ---------------------------------------------------------------- census per map
def census(game, code, mp):
    ents = game.entities(mp)
    res = {'map': mp, 'classes': {}, 'objects': {}, 'threads': {}, 'statemaps': {}, 'tiki': {}}
    byclass = collections.defaultdict(list)
    for e in ents:
        byclass[e.get('classname', '?')].append(e)
    models = set()
    for cn, es in byclass.items():
        for e in es:
            for k in ('model', 'modelname'):
                v = e.get(k, '')
                if v.endswith('.tik'):
                    models.add(v)
        if cn in IGNORE_CLASS or cn.startswith('info_') and cn not in ('info_player_start',):
            continue
        st, files = code.status(cn, mp)
        if st != 'ok':  # generic handlers match by prefix, e.g. "ambient_" in decorations.rs
            pf = code.prefix(cn, mp)
            if pf:
                st, files = 'ok(prefix)', pf
        tiks = sorted({e.get('model', '') for e in es if e.get('model', '').endswith('.tik')})
        if st != 'ok':  # actors/props are often found by their model name instead
            for tk in tiks:
                b = os.path.basename(tk).lower()
                for cand in (b[:-4], b, 'models/' + b):
                    s2, f2 = code.status(cand, mp)
                    if s2 == 'ok':
                        st, files = 'ok(model)', f2
                        break
                else:
                    f2 = code.prefix(b, mp)
                    if f2:
                        st, files = 'ok(model)', f2
                if st == 'ok(model)':
                    break
        keys = collections.Counter(k for e in es for k in e if k not in COMMON_KEYS)
        unread = []
        if st.startswith('ok') and (cn.startswith('func_') or cn.startswith('trigger_')):
            for k in keys:
                s3, f3 = code.status(k, mp, words=False)
                if not set(f3) & set(files) and s3 != 'ok':
                    unread.append(k)
                elif s3 == 'ok' and not set(f3) & set(files):
                    unread.append(k)  # key is read somewhere, but not by the code that knows the class
        names = sorted({e['targetname'] for e in es if 'targetname' in e})[:6]
        res['classes'][cn] = {'count': len(es), 'status': st, 'files': files[:4], 'keys': dict(keys),
                              'unread_keys': sorted(unread), 'names': names, 'models': tiks[:4]}
    # threads named by BSP entities (triggers, spawners, player starts)
    for e in ents:
        for k in ('thread', 'pickup_thread', 'killthread', 'setthread'):
            if k in e:
                th = e[k]
                if th not in res['threads']:
                    st, files = code.status(th, mp)
                    res['threads'][th] = {'status': st, 'from': e.get('classname'), 'files': files[:3]}
    # script objects: $name.command
    cmds = collections.defaultdict(collections.Counter)
    for rel, t in script_text(game, mp):
        for name, cmd in re.findall(r'\$([A-Za-z_]\w*)\s*\.\s*([A-Za-z_]\w*)', t):
            cmds[name][cmd] += 1
        for m in re.finditer(r'spawn\s*\(\s*"([^"]+\.tik)"', t):
            models.add(m.group(1))
    known = {e[k] for e in ents for k in ('targetname', 'spawntargetname') if k in e}
    for rel, t in script_text(game, mp):
        known.update(re.findall(r'targetname"?\s*,?\s*"(\w+)"', t))
        known.update(re.findall(r'\.targetname\s*\(\s*"?(\w+)', t))
    res['absent'] = sorted(n for n in cmds if n not in known)
    for name, cs in cmds.items():
        if name not in known:
            continue  # the script talks to an object the map does not have: nothing to port
        st, files = code.status(name, mp)
        if st != 'ok':
            base = re.sub(r'\d+$', '', name)  # sfloorsplit13 -> sfloorsplit (built with format!)
            if base != name and len(base) >= 4:
                s2, f2 = code.status(base, mp)
                if s2 == 'ok':
                    st, files = 'ok(prefix)', f2
        if st != 'ok' and {c.lower() for c in cs} <= DECOR_HANDLED:
            st = 'ok(decor)'  # decorations.rs reads these calls from the script itself
        fams = sorted({family(c) for c in cs})
        res['objects'][name] = {'status': st, 'commands': dict(cs), 'families': fams, 'files': files[:3]}
    # models: TIKI commands and state machines
    sms = set()
    for tk in sorted(models):
        info = tiki(game, tk)
        if not info:
            continue
        if info['statemap']:
            sms.add(info['statemap'])
        unh = {c: n for c, n in info['frame'].items() if c not in TIKI_HANDLED}
        res['tiki'][tk] = {'unhandled_frame_cmds': unh, 'statemap': info['statemap'], 'classname': info['classname']}
    for sm in sorted(sms):
        info = statemap(game, sm)
        if not info:
            continue
        miss = sorted(a for a in info['anims'] if code.status(a, mp, words=False)[0] == 'none')
        res['statemaps'][sm] = {'anims': len(info['anims']), 'missing_anims': miss,
                                'behaviors': sorted(info['behaviors'])}
    return res


# ---------------------------------------------------------------- report
ST_RU = {'none': 'нет', 'other': 'только в коде других уровней', 'weak': 'только упоминание',
         'ok': 'да', 'ok(model)': 'да', 'ok(prefix)': 'да', 'ok(decor)': 'да'}


def bad(st):
    return not st.startswith('ok')


def report(results, notes, alice):
    L = []
    w = L.append
    w('# Перепись: что из оригинала Looking Glass не обрабатывает\n')
    w('Проверка текстовая: «нет» значит, что имя не встречается в Rust-коде, который работает на этой карте '
      '(тесты и автопрохождение не считаются). «Частично» — класс известен, но ключи сущности не читает. '
      'Это список мест, куда смотреть, а не доказательство.\n')
    # --- summary per map
    w('## Сводка по картам\n')
    w('| Карта | Классы нет / частично | Объекты скрипта без кода | Потоки без кода | Анимаций ИИ без кода | Команд TIKI без обработки | Заметки |')
    w('|---|---|---|---|---|---|---|')
    for r in results:
        cl = r['classes'].values()
        no = sum(1 for c in cl if bad(c['status']))
        part = sum(1 for c in cl if not bad(c['status']) and c['unread_keys'])
        ob = [o for o in r['objects'].values() if bad(o['status'])]
        th = sum(1 for t in r['threads'].values() if bad(t['status']))
        an = sum(len(s['missing_anims']) for s in r['statemaps'].values())
        tk = len({c for t in r['tiki'].values() for c in t['unhandled_frame_cmds']})
        nn = len(notes.get(r['map'], []))
        w(f"| {r['map']} | {no} / {part} | {len(ob)} | {th} | {an} | {tk} | {nn or ''} |")
    # --- by type: classes
    w('\n## По типу: классы сущностей\n')
    w('Одна реализация закрывает все строки сразу. Сортировка по числу карт.\n')
    agg = collections.defaultdict(lambda: {'maps': {}, 'unread': collections.Counter(), 'st': collections.Counter()})
    for r in results:
        for cn, c in r['classes'].items():
            if bad(c['status']) or c['unread_keys']:
                a = agg[cn]
                a['maps'][r['map']] = c['count']
                a['st']['частично' if not bad(c['status']) else ST_RU[c['status']]] += 1
                a['unread'].update(c['unread_keys'])
    w('| Класс | Статус | Где (карта×шт) | Нечитаемые ключи |')
    w('|---|---|---|---|')
    for cn, a in sorted(agg.items(), key=lambda x: (-len(x[1]['maps']), x[0])):
        st = ', '.join(f'{k} {v}' if len(a['st']) > 1 else k for k, v in a['st'].items())
        where = ' '.join(f'{m}×{n}' for m, n in sorted(a['maps'].items()))
        w(f"| `{cn}` | {st} | {where} | {', '.join(sorted(a['unread'])) or ''} |")
    # --- by type: script command families on unreferenced objects
    w('\n## По типу: что скрипты делают с объектами, о которых код не знает\n')
    fam = collections.defaultdict(lambda: collections.defaultdict(list))
    for r in results:
        for name, o in r['objects'].items():
            if bad(o['status']):
                for f in o['families']:
                    fam[f][r['map']].append(name)
    w('| Что делает скрипт | Объектов | Карты |')
    w('|---|---|---|')
    for f, ms in sorted(fam.items(), key=lambda x: -sum(len(v) for v in x[1].values())):
        w(f"| {f} | {sum(len(v) for v in ms.values())} | {' '.join(f'{m}({len(v)})' for m, v in sorted(ms.items()))} |")
    # --- TIKI frame commands
    w('\n## По типу: команды на кадрах анимаций (TIKI), которые движок пропускает\n')
    tc = collections.defaultdict(set)
    for r in results:
        for t in r['tiki'].values():
            for c in t['unhandled_frame_cmds']:
                tc[c].add(r['map'])
    w('Часть из них (`melee`, `proj`, `loopsound`) заменена ручным кодом врагов; число в скобках — сколько карт.\n')
    w(' · '.join(f'`{c}` ({len(m)})' for c, m in sorted(tc.items(), key=lambda x: -len(x[1]))) + '\n')
    # --- Alice state machines
    if alice:
        w('## Алиса: анимации из машин состояний без кода\n')
        for sm, miss in alice.items():
            w(f"- `{sm}` ({len(miss)}): {', '.join(miss)}")
        w('')
    # --- per map details
    w('## По картам\n')
    for r in results:
        mp = r['map']
        lines = []
        for cn, c in sorted(r['classes'].items()):
            if bad(c['status']):
                lines.append(f"- класс `{cn}` ×{c['count']}: {ST_RU[c['status']]}"
                             + (f" ({', '.join(c['names'])})" if c['names'] else ''))
            elif c['unread_keys']:
                ks = ', '.join(f"{k}" for k in c['unread_keys'])
                lines.append(f"- класс `{cn}` ×{c['count']}: частично, не читаются {ks}"
                             + (f" ({', '.join(c['names'])})" if c['names'] else '') + f" — {', '.join(c['files'][:2])}")
        ths = [t for t, v in r['threads'].items() if bad(v['status'])]
        if ths:
            lines.append(f"- потоки без кода: {', '.join(ths)}")
        obs = collections.defaultdict(list)
        for name, o in r['objects'].items():
            if bad(o['status']):
                obs['/'.join(o['families'])].append(name)
        for f, ns in sorted(obs.items()):
            lines.append(f"- объекты скрипта ({f}): {', '.join(sorted(ns)[:25])}{' …' if len(ns) > 25 else ''}")
        for sm, s in r['statemaps'].items():
            if s['missing_anims'] and not sm.startswith('global/'):
                lines.append(f"- `{sm}`: {len(s['missing_anims'])} из {s['anims']} анимаций без кода: {', '.join(s['missing_anims'][:15])}")
        for n in notes.get(mp, []):
            lines.append(f"- **заметка из игры:** {n}")
        if lines:
            w(f'### {mp}\n')
            L.extend(lines)
            w('')
    return '\n'.join(L) + '\n'


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--game', required=True)
    ap.add_argument('--src', required=True)
    ap.add_argument('--out', required=True)
    ap.add_argument('--notes')
    ap.add_argument('--maps', nargs='*')
    a = ap.parse_args()
    game = Game(a.game)
    maps = a.maps or game.maps()
    code = Code(a.src, game.maps())
    results = [census(game, code, m) for m in maps]
    alice = {}
    for sm in ('global/alice_legs.st', 'global/alice_torso.st'):
        info = statemap(game, sm)
        if info:
            alice[sm] = sorted(x for x in info['anims'] if code.status(x, 'gvillage', words=False)[0] == 'none')
    notes = collections.defaultdict(list)
    if a.notes and os.path.exists(a.notes):
        for line in open(a.notes, encoding='utf-8'):
            if line.strip() and not line.startswith('#') and '\t' in line:
                m, what = line.rstrip('\n').split('\t', 1)
                notes[m.strip()].append(what.strip())
    os.makedirs(a.out, exist_ok=True)
    with open(os.path.join(a.out, 'census.json'), 'w', encoding='utf-8') as f:
        json.dump({'maps': results, 'alice': alice, 'notes': notes}, f, ensure_ascii=False, indent=1, default=list)
    with open(os.path.join(a.out, 'report.md'), 'w', encoding='utf-8') as f:
        f.write(report(results, notes, alice))
    print('ok', len(results), 'maps ->', a.out)


if __name__ == '__main__':
    main()
