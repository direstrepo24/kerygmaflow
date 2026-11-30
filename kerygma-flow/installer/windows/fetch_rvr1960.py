#!/usr/bin/env python3
"""Fetches the 66 authentic RVR1960 Spanish Bible books and writes a single JSON for kf-bible-compile."""
import json
import sys
import urllib.request

BOOKS = [
    ("gn", "genesis"), ("ex", "exodo"), ("lv", "levitico"), ("nm", "numeros"),
    ("dt", "deuteronomio"), ("js", "josue"), ("jud", "jueces"), ("rt", "rut"),
    ("1sm", "1_samuel"), ("2sm", "2_samuel"), ("1kgs", "1_reyes"), ("2kgs", "2_reyes"),
    ("1ch", "1_cronicas"), ("2ch", "2_cronicas"), ("ezr", "esdras"), ("ne", "nehemias"),
    ("et", "ester"), ("job", "job"), ("ps", "salmos"), ("prv", "proverbios"),
    ("ec", "eclesiastes"), ("so", "cantares"), ("is", "isaias"), ("jr", "jeremias"),
    ("lm", "lamentaciones"), ("ez", "ezequiel"), ("dn", "daniel"), ("ho", "oseas"),
    ("jl", "joel"), ("am", "amos"), ("ob", "abdias"), ("jn", "jonas"),
    ("mi", "miqueas"), ("na", "nahum"), ("hk", "habacuc"), ("zp", "sofonias"),
    ("hg", "hageo"), ("zc", "zacarias"), ("ml", "malaquias"), ("mt", "mateo"),
    ("mk", "marcos"), ("lk", "lucas"), ("jo", "juan"), ("act", "hechos"),
    ("rm", "romanos"), ("1co", "1_corintios"), ("2co", "2_corintios"), ("gl", "galatas"),
    ("eph", "efesios"), ("ph", "filipenses"), ("cl", "colosenses"),
    ("1ts", "1_tesalonicenses"), ("2ts", "2_tesalonicenses"), ("1tm", "1_timoteo"),
    ("2tm", "2_timoteo"), ("tt", "tito"), ("phm", "filemon"), ("hb", "hebreos"),
    ("jm", "santiago"), ("1pe", "1_pedro"), ("2pe", "2_pedro"), ("1jo", "1_juan"),
    ("2jo", "2_juan"), ("3jo", "3_juan"), ("jd", "judas"), ("re", "apocalipsis"),
]

BASE = "https://raw.githubusercontent.com/xtiam57/church-utils/master/dist/biblia/"


def clean(text: str) -> str:
    return text.replace("__", "").replace("_", "").replace("/n", "\n").strip()


def main() -> None:
    out_path = sys.argv[1] if len(sys.argv) > 1 else "rvr1960_full.json"
    out = []
    total_verses = 0
    for abbrev, slug in BOOKS:
        url = f"{BASE}{slug}.json"
        with urllib.request.urlopen(url, timeout=30) as resp:
            raw = json.loads(resp.read().decode("utf-8"))
        chapters_raw = raw["chapters"] if isinstance(raw, dict) else raw
        chapters = []
        for ch in chapters_raw:
            verses = [
                clean(v["text"] if isinstance(v, dict) else str(v))
                for v in ch
            ]
            total_verses += len(verses)
            chapters.append(verses)
        out.append({"abbrev": abbrev, "chapters": chapters})

    with open(out_path, "w", encoding="utf-8") as f:
        json.dump(out, f, ensure_ascii=False)
    print(f"Assembled {len(out)} RVR1960 books ({total_verses} verses) -> {out_path}")


if __name__ == "__main__":
    main()
