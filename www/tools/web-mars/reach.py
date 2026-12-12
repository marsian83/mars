import os,re,sys,glob,json
root=sys.argv[1]
q=os.path.join(root,'qml')
files={}
for dp,dn,fn in os.walk(q):
    for f in fn:
        if f.endswith('.qml') or f.endswith('.js'):
            p=os.path.join(dp,f); files.setdefault(f.rsplit('.',1)[0],[]).append(p)
tok=re.compile(r'[A-Z][A-Za-z0-9_]+')
def toks(p): return set(tok.findall(open(p,errors='ignore').read()))
seeds=set()
for p in glob.glob(root+'/src/**/*.cpp',recursive=True)+glob.glob(root+'/src/**/*.h',recursive=True):
    seeds|=toks(p)
seeds|={'Main','SettingsApp','StoreApp','WebTerminal'}
for n,ps in files.items():
    for p in ps:
        if 'pragma Singleton' in open(p,errors='ignore').read(): seeds.add(n)
for p in sys.argv[2:]: seeds|=toks(p)
# js imports by relative path
reach=set(); todo=[n for n in seeds if n in files]
while todo:
    n=todo.pop()
    if n in reach: continue
    reach.add(n)
    for p in files[n]:
        txt=open(p,errors='ignore').read()
        for t in tok.findall(txt):
            if t in files and t not in reach: todo.append(t)
        for m in re.findall(r'import\s+"([^"]+)"',txt):
            b=os.path.basename(m).rsplit('.',1)[0]
            if b in files and b not in reach: todo.append(b)
dead=sorted(os.path.relpath(p,root) for n,ps in files.items() if n not in reach for p in ps)
sys.stderr.write(f'{len(files)} names, {len(reach)} reachable, {len(dead)} dropped\n')
print('\n'.join(dead))
