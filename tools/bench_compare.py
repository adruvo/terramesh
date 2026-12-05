"""Compare two benchmark result folders (base, head) and print a Markdown table.

Usage: python tools/bench_compare.py <base-dir> <head-dir> [--fail-above 10]
Exits non-zero when a total time regresses by more than the threshold (percent)
and the absolute difference is above 50 ms (to ignore noise on tiny runs).
"""
import json, pathlib, sys

def load(d):
    out = {}
    for f in sorted(pathlib.Path(d).glob("*.json")):
        t = json.loads(f.read_text())
        out[f.stem] = {s["stage"]: s for s in t["stages"]}
    return out

def main():
    base, head = load(sys.argv[1]), load(sys.argv[2])
    limit = float(sys.argv[sys.argv.index("--fail-above") + 1]) if "--fail-above" in sys.argv else 10.0
    rows = ["| area | stage | base ms | head ms | change | head peak MB |", "|---|---|---:|---:|---:|---:|"]
    failed = []
    for area in sorted(head):
        b, h = base.get(area, {}), head[area]
        bt = sum(s["millis"] for s in b.values())
        ht = sum(s["millis"] for s in h.values())
        for stage, s in h.items():
            bm = b.get(stage, {}).get("millis")
            ch = "new" if bm is None else (f"{(s['millis'] - bm) / bm * 100:+.1f}%" if bm > 0 else "-")
            rows.append(f"| {area} | {stage} | {bm if bm is None else round(bm, 1)} | {s['millis']:.1f} | {ch} | {s['peak_rss'] / 1048576:.1f} |")
        if bt and (ht - bt) / bt * 100 > limit and ht - bt > 50:
            failed.append(f"{area}: {bt:.0f} ms -> {ht:.0f} ms")
    print("\n".join(rows))
    if failed:
        print("\n**Regression above %.0f%%:** " % limit + ", ".join(failed))
        sys.exit(1)

main()
