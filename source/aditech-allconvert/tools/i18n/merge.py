"""Merges tools/i18n/<lang>.json into src/i18n/locales/<lang>.ts and drops keys no longer used."""
import json, re, sys, os
ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
LANGS = ["en", "th", "zh", "ja", "ko", "vi", "id", "es", "pt", "fr", "de", "ru"]
OBSOLETE = re.compile(r'^\s*"(plan\.[^"]+|f\.[^"]+|ft\.(later|size_analyzer|duplicates|hash_checker|renamer|metadata_viewer|metadata_cleaner|folder_size|split_merge|compare|temp_cleaner|empty_folders))":.*\n', re.M)
ph = lambda s: sorted(set(re.findall(r"\{(\w+)(?::\d+)?\}", s)))
en_new = json.load(open(f"{ROOT}/tools/i18n/en.json", encoding="utf-8"))
bad = 0
for lang in LANGS:
    new = json.load(open(f"{ROOT}/tools/i18n/{lang}.json", encoding="utf-8"))
    missing = set(en_new) - set(new)
    if missing:
        print(lang, "missing", sorted(missing)); bad += 1
    for k, v in new.items():
        if k not in en_new:
            print(lang, "extra", k); bad += 1
        elif ph(v) != ph(en_new[k]):
            print(lang, "placeholders differ", k, ph(v), ph(en_new[k])); bad += 1
    path = f"{ROOT}/src/i18n/locales/{lang}.ts"
    src = open(path, encoding="utf-8").read()
    src = OBSOLETE.sub("", src)
    existing = set(re.findall(r'^\s*"([^"]+)":', src, re.M))
    add = "".join(f"  {json.dumps(k, ensure_ascii=False)}: {json.dumps(v, ensure_ascii=False)},\n" for k, v in new.items() if k not in existing)
    i = src.rindex("};")
    src = src[:i].rstrip() + "\n\n" + add + src[i:] if add else src
    open(path, "w", encoding="utf-8").write(src)
sys.exit(1 if bad else 0)
