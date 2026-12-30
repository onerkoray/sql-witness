"""Independent oracle for minimum interventions and integer attribution."""
from contextlib import closing
from fractions import Fraction
from itertools import permutations, combinations
from pathlib import Path
import json
import sqlite3
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
SALES = {11: 60, 12: 40, 13: 25, 14: 15}
FLAGS = ["--key","id","--lineage","--focus","[1]","--column","total","--explain",
         "--trace-rows","4","--depth","1"]


def outputs(ids):
    subtotal = sum(SALES[i] for i in ids)
    return subtotal, subtotal - (30 if subtotal >= 80 else 0)


def oracle():
    # Unlike the engine's weighted subsets, this enumerates every order
    # of adding records. Keep fractions exact throughout.
    shares = {i:[0,0] for i in SALES}
    orders = list(permutations(SALES))
    for order in orders:
        for j, i in enumerate(order):
            a,b = outputs(order[:j]),outputs(order[:j+1])
            for side in range(2):
                shares[i][side] += Fraction(b[side]-a[side],len(orders))
    hits = {}
    for size in range(1,len(SALES)+1):
        for dropped in combinations(SALES,size):
            a,b = outputs(SALES.keys()-set(dropped))
            if a==b:
                hits[dropped]=[str(a),str(b)]
        if hits:
            break
    return shares, hits


def exercise(run, folder, pg, publish, examples):
    a,b = [(examples/f"causes-{side}.sql").read_text(encoding="utf-8") for side in ["before","after"]]
    html = folder/"causal.html"
    def check(*args):
        return run(a,b,*FLAGS,*args)
    g = check("--show-keys","--html",html)["lineage"]
    exp = g["explanation"]
    ids = [s["id"][0] for s in g["sources"]]
    assert len(ids)==4 and set(ids)==set(SALES)
    assert g["tested"]==4 and g["prioritized"]==4
    assert exp["status"]=="minimum_found" and exp["goal"]=="equalize"
    assert exp["minimum_size"]==2 and exp["minimum_count"]==4
    assert exp["examined"]==exp["space"]==15 and exp["rejected"]==0
    assert exp["exhaustive"] and exp["ties_complete"] and exp["replayed"]
    assert exp["baseline_gap"]=="-30" and exp["residual_gap"]=="0"
    assert exp["attribution"]=="exact_shapley"
    shares, hits = oracle()
    solutions = {tuple(sorted(ids[i] for i in sol["sources"])):[v["display"] for v in sol["result"]]
                 for sol in exp["solutions"]}
    assert solutions==hits
    total_share = 0
    for r in exp["records"]:
        i = ids[r["source"]]
        assert r["direct"]["delta"]==[str(-SALES[i])]*2
        assert r["direct"]["gap"]=="-30" and r["responsibility"]=="1/2"
        assert r["shapley"]==[str(v) for v in shares[i]]
        assert Fraction(r["gap_share"])==shares[i][1]-shares[i][0]
        total_share += Fraction(r["gap_share"])
        together = [ids[j] for j in r["contingency"]] + [i]
        assert tuple(sorted(together)) in hits
    assert total_share==-30
    # A small prefix cannot prove a solution. Random probes must not be
    # counted as ordered evidence, even when all masks are cached.
    def monte(seed):
        return check("--show-keys","--explain-budget","4","--shapley-samples","4096",
                     "--shapley-seed",str(seed))["lineage"]["explanation"]
    sampled=monte(23)
    assert sampled == monte(23) and sampled["records"] != monte(24)["records"]
    assert sampled["status"]=="budget_exhausted" and sampled["minimum_count"]==0
    assert sampled["sampling"]["additional_masks"]==11 and sampled["examined"]==4
    assert sampled["sampling"]["interval_method"]=="normal_approximation"
    assert sampled["attribution"]=="sampled_shapley"
    gap=0
    for r in sampled["records"]:
        i=ids[r["source"]]
        estimate=r["estimate"]
        assert estimate["shapley"][0]["mean"]==SALES[i]
        assert estimate["shapley"][0]["interval"] is None
        x=estimate["gap_share"]
        assert abs(x["mean"]-float(shares[i][1]-shares[i][0])) < 1.0
        assert abs(x["interval"][1]-x["mean"]-1.959963984540054*x["standard_error"])<1e-10
        assert x["standard_error"]==estimate["shapley"][1]["standard_error"]
        gap+=x["mean"]
    assert gap==-30
    hidden=check("--explain-budget","4","--shapley-samples","64")["lineage"]["explanation"]
    assert hidden["attribution"]=="redacted" and "sampling" not in hidden
    assert not any("estimate" in r for r in hidden["records"])
    complete=check("--show-keys","--shapley-samples","64")["lineage"]["explanation"]
    assert complete==exp
    masked = check()["lineage"]["explanation"]
    assert masked["attribution"]=="redacted"
    for key in ("display","baseline_gap","gap_share","shapley","delta","residual_gap"):
        assert f'"{key}"' not in json.dumps(masked)
    counts = check("--counts-only")
    assert counts["minimum_size"]==2 and counts["minimum_count"]==4
    assert counts["explanation_examined"]==15 and "lineage" not in counts
    for budget,count in [(4,0),(5,1),(10,4)]:
        part = check("--show-keys","--explain-budget",str(budget))["lineage"]["explanation"]
        assert part["examined"]==budget and part["minimum_count"]==count
        assert part["attribution"]=="incomplete" and not part["exhaustive"]
        assert part["ties_complete"]==(budget==10)
        assert part["status"]==("minimum_found" if count else "budget_exhausted")
        assert all("gap_share" not in r for r in part["records"])
    # The extra flag requires excluding sale 13. Only two of the four
    # minimum pairs that resolve the total also resolve this second cell.
    qa,qb = [(examples/f"joint-{side}.sql").read_text(encoding="utf-8") for side in ["before","after"]]
    joint_html=folder/"joint.html"
    joint=run(qa,qb,*FLAGS,"--also-column","flagged","--show-keys","--html",joint_html)["lineage"]
    grouped=joint["explanation"]
    secondary,=grouped["additional"]
    keys=[s["id"][0] for s in joint["sources"]]
    assert [cell["column"] for cell in joint["cells"]]==["total","flagged"]
    assert grouped["examined"]==15 and grouped["minimum_size"]==2 and grouped["minimum_count"]==2
    assert secondary["replayed"] and secondary["baseline_gap"]=="-1"
    assert secondary["attribution"]=="exact_shapley"
    assert {tuple(sorted(keys[i] for i in sol["sources"])) for sol in grouped["solutions"]}=={(11,13),(12,13)}
    for total,flag in zip(grouped["solutions"],secondary["solutions"],strict=True):
        assert total["sources"]==flag["sources"]
        assert total["gap"]==flag["gap"]=="0"
    for row in secondary["records"]:
        key=keys[row["source"]]
        assert row["gap_share"]==("-1" if key==13 else "0")
        assert row["responsibility"]==("0" if key==14 else "1/2")
    counts=run(qa,qb,*FLAGS,"--also-column","flagged","--counts-only")
    assert counts["explanation_targets"]==2 and counts["minimum_count"]==2
    if publish:
        joint_name = "SQL-Witness-Joint-Postgres.html" if pg else "SQL-Witness-Joint.html"
        (ROOT/joint_name).write_bytes(joint_html.read_bytes())
        name = "SQL-Witness-Causes-Postgres.html" if pg else "SQL-Witness-Causes.html"
        (ROOT/name).write_bytes(html.read_bytes())
    return {"minimum_size":2,"solutions":len(solutions),"subsets":exp["examined"],
            "permutations":24,"gap_share_sum":str(total_share),"replayed":True,
            "budget_checked":True,"redaction":True,"joint_solutions":grouped["minimum_count"]}


def sqlite(exe,publish=True,run_root=ROOT):
    samples = run_root/"examples"
    with tempfile.TemporaryDirectory() as temp:
        folder=Path(temp)
        db=folder/"sales.sqlite"
        with closing(sqlite3.connect(db)) as conn:
            conn.executescript((samples/"causes.sql").read_text(encoding="utf-8"))
        initial=db.read_bytes()
        def run(a,b,*args):
            paths=[folder/"left.sql",folder/"right.sql"]
            for path,sql in zip(paths,[a,b]):
                path.write_text(sql,encoding="utf-8")
            cmd=[exe,"audit","--db",db,"--before",paths[0],"--after",paths[1],"--worlds","1",*args]
            return json.loads(subprocess.check_output(cmd,timeout=20))
        result=exercise(run,folder,False,publish,samples)
        assert initial==db.read_bytes()
        # Exercise explanations beyond the three-record forward trace.
        # At ten records, the first 100 examples must not cap the count.
        for n,minimum,count in [(8,4,70),(10,5,252)]:
            with closing(sqlite3.connect(db)) as conn:
                conn.executescript("DROP TABLE IF EXISTS batch; CREATE TABLE batch(id INTEGER PRIMARY KEY);")
                conn.executemany("INSERT INTO batch VALUES (?)",[(i,) for i in range(n)])
                conn.commit()
            initial=db.read_bytes()
            left="SELECT 1 AS id, COUNT(*) AS total FROM batch"
            right=f"SELECT 1 AS id, COUNT(*) + (COUNT(*) > {n-minimum}) AS total FROM batch"
            data=run(left,right,*FLAGS[:-4],"--depth","1","--trace-rows",str(n),
                     "--explain-budget",str(2**n-1),"--show-keys")
            deep=data["lineage"]["explanation"]
            assert deep["minimum_size"]==minimum and deep["minimum_count"]==count
            assert deep["ties_complete"] and deep["ties_truncated"]==(count>100)
            assert len(deep["solutions"])==min(100,count) and deep["replayed"]
            assert deep["examined"]==2**n-1 and deep["exhaustive"]
            assert all(r["responsibility"]==f"1/{minimum}" and r["gap_share"]==f"1/{n}"
                       for r in deep["records"])
            assert initial==db.read_bytes()
            result.setdefault("deep_cases",[]).append({"records":n,"minimum_size":minimum,
                "solutions":count,"subsets":deep["examined"]})
        result.update(engine=subprocess.check_output([exe,"--version"],text=True).strip(),source_unchanged=True)
        return result


if __name__=="__main__":
    if not __debug__:
        raise SystemExit("Run without -O")
    print(json.dumps(sqlite(Path(sys.argv[1]).resolve()),indent=2))
