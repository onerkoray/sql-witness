"""Check pointwise interval coverage on a game with a known permutation oracle."""
import json
import sqlite3
import subprocess
import sys
import tempfile
from contextlib import closing
from pathlib import Path
from statistics import mean
from causal_test import ROOT, FLAGS, oracle, SALES


def check(exe, seeds=100, samples=512):
    truth, _ = oracle()
    measurements = {i: [] for i in SALES}
    with tempfile.TemporaryDirectory() as temp:
        db = Path(temp) / 'sales.sqlite'
        with closing(sqlite3.connect(db)) as conn:
            conn.executescript((ROOT/'examples/causes.sql').read_text(encoding='utf8'))
        for seed in range(seeds):
            args = [exe, 'audit', '--db', db, '--worlds', '1', '--show-keys',
                    '--before', ROOT/'examples/causes-before.sql',
                    '--after', ROOT/'examples/causes-after.sql', *FLAGS,
                    '--explain-budget', '4', '--shapley-samples', str(samples),
                    '--shapley-seed', str(seed)]
            graph = json.loads(subprocess.check_output(args, timeout=10))['lineage']
            for row in graph['explanation']['records']:
                key = graph['sources'][row['source']]['id'][0]
                actual = float(truth[key][1] - truth[key][0])
                result = row['estimate']['gap_share']
                interval = result['interval']
                covered = interval is not None and interval[0] <= actual <= interval[1]
                measurements[key].append((abs(actual-result['mean']),covered))
    return dict(engine=subprocess.check_output([exe,'--version'],text=True).strip(),
                data='examples/causes.sql', seeds=seeds, permutations=samples,
                nominal=0.95, method='normal_approximation',
                results={i:dict(known_share=float(truth[i][1]-truth[i][0]),
                                mean_absolute_error=mean(error for error,_ in vals),
                                covered=sum(hit for _,hit in vals))
                         for i,vals in measurements.items()})


if __name__ == '__main__':
    print(json.dumps(check(Path(sys.argv[1]).resolve()),indent=2))
