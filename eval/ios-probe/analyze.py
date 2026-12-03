"""Usage: analyze.py manifest.jsonl run1.jsonl [run2.jsonl ...] -> per-run MER, RTF, footprint."""
import json, sys, statistics as st
import os; sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
from textnorm import normalize, edit_ops
man = {}
for l in open(sys.argv[1]):
    m = json.loads(l); man[m["id"]] = m["ref"]
for p in sys.argv[2:]:
    rows = [json.loads(l) for l in open(p) if l.startswith("{")]
    head = next(r for r in rows if r["event"] == "loaded")
    clips = [r for r in rows if r["event"] == "clip"][1:]  # drop warm-up clip
    E = N = 0
    for r in clips:
        ref = normalize(man[r["id"]], drop_fillers=True); hyp = normalize(r["text"], drop_fillers=True)
        s, d, i = edit_ops(ref, hyp); E += s + d + i; N += len(ref)
    wall = [r["wall_ms"] for r in clips]; aud = sum(r["audio_s"] for r in clips)
    print(f"{p.split('/')[-1]}: n={len(clips)} MER={E/N*100:.1f}% wall_med={st.median(wall):.0f}ms p90={sorted(wall)[int(len(wall)*.9)-1]:.0f}ms "
          f"RTF={sum(wall)/1000/aud:.3f} audio_med={st.median(r['audio_s'] for r in clips):.1f}s load={head['load_ms']:.0f}ms "
          f"fp_load={head['fp_after_load']:.0f}MB fp_peak={max(r['fp_peak'] for r in clips):.0f}MB")
