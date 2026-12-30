"""Aynı özeti veren farklı girdileri ara. Python 3.10+, ek paket gerekmez."""

from collections import Counter
from contextlib import closing
from datetime import datetime, timezone
from pathlib import Path
import argparse
import sqlite3


def summary(rows):
    # Tamsayı toplamı ve sayı eşitse aritmetik ortalamalar da tam eşittir.
    values = [v for _, v in rows]
    return len(values), sum(values), min(values, default=None), max(values, default=None)


def compare(before, after):
    left, right = Counter(before), Counter(after)
    if summary(before) != summary(after):
        status = "ÖZET DEĞİŞTİ"
    elif left != right:
        status = "KATKI DEĞİŞTİ"
    else:
        status = "AYNI"
    return status, left - right, right - left


def orders():
    # Sabit, sentetik örnek. Bağlantı yalnızca bellekte yaşıyor.
    with closing(sqlite3.connect(":memory:")) as db:
        db.executescript("""
            CREATE TABLE orders(id INTEGER PRIMARY KEY, amount INTEGER NOT NULL);
            CREATE TABLE labels(order_id INTEGER, label TEXT);
            INSERT INTO orders VALUES (101, 500), (102, 500), (103, 250);
            INSERT INTO labels VALUES (101, 'a'), (101, 'b'), (103, 'c');
        """)
        original = "SELECT id, amount FROM orders"
        changed = original + " JOIN labels ON labels.order_id = orders.id"
        def evaluate():
            return db.execute(original).fetchall(), db.execute(changed).fetchall()
        left, right = evaluate()
        status, removed, added = compare(left, right)
        print("Sentetik siparişler |", status)
        print("Adet, toplam, min, maks:", summary(left), "→", summary(right))
        print("Eksilen (sipariş, tutar):", list(removed.elements()))
        print("Fazladan sayılan:", list(added.elements()))
        db.execute("UPDATE orders SET amount = amount + 1 WHERE id = 101")
        a, b = evaluate()
        print("101'in tutarı 1 artarsa toplamlar:", summary(a)[1], "ve", summary(b)[1])


def hours(base, window):
    start, stop = map(int, window.split(":"))
    # Yarı açık aralığın iki sınırını da ilk tam saate yukarı yuvarla.
    return range(base + (start + 3599) // 3600, base + (stop + 3599) // 3600)


def weather(path):
    # Civil Day Atlas 1.2.0, Meteostat ve NOAA ISD Lite. Kaynaklar PROJE.md'de.
    counts, examples = Counter(), []
    with closing(sqlite3.connect(path.resolve().as_uri() + "?mode=ro", uri=True)) as db:
        observations = dict()
        for station, hour, temp in db.execute("SELECT station, utc_hour, temp_tenths_c FROM readings"):
            if temp is not None:
                observations[station, hour] = temp
        sql = """SELECT station, day, previous, version, base_hour, old_window, new_window
                 FROM targets ORDER BY day, station, version"""
        for station, day, old, new, base, w1, w2 in db.execute(sql):
            counts["targets"] += 1
            a, b = hours(base, w1), hours(base, w2)
            if not a or not b:
                continue
            try:
                left = [(h, observations[station, h]) for h in a]
                right = [(h, observations[station, h]) for h in b]
            except KeyError:
                continue  # İki pencerenin de bütün saatleri gözlenmiş olmalı.
            status, removed, added = compare(left, right)
            counts["complete"] += 1
            counts[status] += 1
            if status == "KATKI DEĞİŞTİ":
                counts["equal_values"] += sorted(v for _, v in left) == sorted(v for _, v in right)
                examples.append((station, day, old, new, summary(left), removed, added))
    print("Atlas | aday:", counts["targets"], "| eksiksiz saatlik çift:", counts["complete"])
    for status in ("ÖZET DEĞİŞTİ", "KATKI DEĞİŞTİ", "AYNI"):
        print(status, counts[status])
    print("Değerler tekrarlı ve sırasız karşılaştırıldığında da eşit:", counts["equal_values"])
    if examples:
        station, day, old, new, stats, removed, added = examples[0]
        print(station, day, old, "→", new, "| ölçüm sayısı:", stats[0],
              "| ortalama °C:", stats[1] / (10 * stats[0]))
        for label, diff in [("Çıkan", removed), ("Giren", added)]:
            for hour, value in diff.elements():
                print(label, datetime.fromtimestamp(hour * 3600, timezone.utc).isoformat(), value / 10, "°C")
    return counts


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--atlas", type=Path, help="Civil Day Atlas release/weather/weather.sqlite")
    args = parser.parse_args()
    orders()
    if args.atlas:
        weather(args.atlas)
