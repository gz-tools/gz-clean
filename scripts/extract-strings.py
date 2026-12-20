#!/usr/bin/env python3
"""Lists every @tr("...") string in ui/ and checks lang/es/LC_MESSAGES/gz-clean.po.

    python3 scripts/extract-strings.py          # report missing translations
    python3 scripts/extract-strings.py --list   # print all msgids
"""
import glob, re, sys, os

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
TR = re.compile(r'@tr\(\s*"((?:[^"\\]|\\.)*)"')

def ui_strings():
    out = []
    for path in sorted(glob.glob(os.path.join(ROOT, "ui", "**", "*.slint"), recursive=True)):
        for m in TR.finditer(open(path, encoding="utf-8").read()):
            if m.group(1) not in out:
                out.append(m.group(1))
    return out

def po_ids(path):
    ids = set()
    if os.path.exists(path):
        for m in re.finditer(r'^msgid "((?:[^"\\]|\\.)*)"', open(path, encoding="utf-8").read(), re.M):
            if m.group(1):
                ids.add(m.group(1))
    return ids

if __name__ == "__main__":
    strings = ui_strings()
    if "--list" in sys.argv:
        print("\n".join(strings))
        sys.exit(0)
    po = po_ids(os.path.join(ROOT, "lang", "es", "LC_MESSAGES", "gz-clean.po"))
    missing = [s for s in strings if s not in po]
    for s in missing:
        print("missing:", s)
    sys.exit(1 if missing else 0)
