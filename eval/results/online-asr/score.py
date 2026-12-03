import sys, csv, statistics as st
sys.path.insert(0, str(__import__('pathlib').Path(__file__).resolve().parents[2]))
from textnorm import normalize, edit_ops
for path in sys.argv[1:]:
    rows=list(csv.DictReader(open(path), delimiter='\t'))
    E=N=0; lat=[]; by=[]; secs=[]; errs=0
    for r in rows:
        if r['hyp'].startswith('ERROR'): errs+=1; continue
        ref=normalize(r['ref'], drop_fillers=True); hyp=normalize(r['hyp'], drop_fillers=True)
        s,d,i=edit_ops(ref,hyp); E+=s+d+i; N+=len(ref)
        lat.append(int(r['latency_ms'])); by.append(int(r['bytes'])); secs.append(float(r['audio_secs']))
    lat.sort()
    q=lambda p: lat[min(len(lat)-1,int(p*len(lat)))]
    print(f"{path.split('/')[-1]}: n={len(rows)} errors={errs} MER={E/N:.1%} latency p50={q(.5)} p90={q(.9)} max={lat[-1]} ms; bytes/sec={sum(by)/sum(secs):.0f}; avg secs={st.mean(secs):.2f}")
