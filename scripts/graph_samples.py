"""Generate lineage and cross-query examples for the browser regression tests."""
from contextlib import closing
from pathlib import Path
from tempfile import TemporaryDirectory
import sqlite3
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]


def generate(exe):
    folder = ROOT / 'target/graph15'
    folder.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory() as directory:
        temp = Path(directory)
        db = temp / 'orders.sqlite'
        with closing(sqlite3.connect(db)) as con:
            con.executescript((ROOT / 'examples/orders.sql').read_text(encoding='utf8'))
        report = temp / 'track.html'
        subprocess.run([exe, 'track', '--db', db, '--manifest', ROOT / 'examples/track.json',
                        '--source', 'orders=[102]', '--html', report], check=True, stdout=subprocess.DEVNULL)
        (folder / report.name).write_bytes(report.read_bytes())
        for name, fixture, key, focus, column, extra in [
            ('window', 'window', 'seq', '[102]', 'balance', ['--show-keys']),
            ('joint', 'causes', 'id', '[1]', 'total',
             ['--also-column', 'flagged', '--explain', '--scan-workers', '4', '--show-keys']),
            ('group', 'causes', 'id', '[1]', 'total', []),
        ]:
            db = temp / (name + '.sqlite')
            with closing(sqlite3.connect(db)) as con:
                con.executescript((ROOT / 'examples' / (fixture + '.sql')).read_text(encoding='utf8'))
            queries = [ROOT / 'examples' / f'{name}-{side}.sql' for side in ('before','after')]
            if name == 'group':
                queries = [temp / 'first.sql', temp / 'second.sql']
                queries[0].write_text('SELECT 1 id, MAX(id IN (11,12)) total FROM sales', encoding='utf8')
                queries[1].write_text('SELECT 1 id, MAX(id IN (11,13)) total FROM sales', encoding='utf8')
            out = temp / (name + '.html')
            subprocess.run([exe, 'audit', '--db', db, '--before', queries[0], '--after', queries[1],
                            '--key', key, '--lineage', '--trace-rows', '4', '--depth',
                            '2' if name == 'group' else '1', '--focus', focus, '--column', column,
                            '--html', out, *extra], check=True, stdout=subprocess.DEVNULL)
            (folder / out.name).write_bytes(out.read_bytes())


if __name__ == '__main__':
    generate(Path(sys.argv[1]).resolve())
