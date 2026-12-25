# MISSION64 G1 negative evidence: break the checklist one law at a time and
# check that tests/checklist_laws.rs fails the test named for that law.
#   python3 -I g1-mutants.py <dol checkout> [cargo target dir]
import subprocess, os, re, sys
R = sys.argv[1]
TARGET = sys.argv[2] if len(sys.argv) > 2 else R + '/target'
ref=open(R+'/worlds/apps/checklist.dol').read()
mutants = {
 'L1 duplicate ids':          ('    return 101 + i\n', '    return 101\n'),
 'L2 miscount':               ('item_done(0) + item_done(1) + item_done(2) + item_done(3) }', 'item_done(0) + item_done(1) + item_done(2) }'),
 'L3 publish incomplete':     ('when { PUBLISHED == 1 || item_count() == 0 || done_count() < item_count() }', 'when { PUBLISHED == 1 || item_count() == 0 }'),
 'L3 no publication event':   ('    let r = vcil_record_event(', '    let r = 0 + 0 * vcil_record_event_disabled('),
 'L4 toggle after publish':   ('toggle(by, item) when { PUBLISHED == 1 }', 'toggle(by, item) when { PUBLISHED == 7 }'),
 'L5 outsider toggles':       ('norm checklist.outsider_toggle { prohibit checklist.outsider to toggle(by, item) }\n', ''),
 'L5 unknown item allowed':   ('when { item < 0 || item >= item_count() }', 'when { item < 0 }'),
 'L6 double publish':         ('when { PUBLISHED == 1 || item_count() == 0 ||', 'when { item_count() == 0 ||'),
 'click wrong row':           ('return 80 + 60 * i', 'return 80 + 50 * i'),
}
for name,(a,b) in mutants.items():
    if a not in ref: print(f'{name:26s} -> PATTERN NOT FOUND'); continue
    src=ref.replace(a,b,1)
    if name=='L3 no publication event':  # drop the whole call line instead
        src=re.sub(r'\n    let r = vcil_record_event\([^\n]*\n','\n',ref,count=1)
    d=f'{R}/target/mut'; os.makedirs(d, exist_ok=True); p=f'{d}/checklist.dol'; open(p,'w').write(src)
    r=subprocess.run(['cargo','test','--quiet','--features','wasm','--test','checklist_laws'],cwd=R,
        env={**os.environ,'CHECKLIST_DOL':p,'CARGO_TARGET_DIR':TARGET},capture_output=True,text=True)
    out=r.stdout+r.stderr
    failed=sorted(set(re.findall(r'^    ([a-z0-9_]+)$', out, re.M)))
    res=[l for l in out.splitlines() if l.startswith('test result')]
    comp=[l for l in out.splitlines() if 'compiles:' in l or 'resolves:' in l][:1]
    print(f'{name:26s} -> {(res[0][13:40] if res else "NO RESULT")} | failed: {", ".join(failed)} {comp}')
