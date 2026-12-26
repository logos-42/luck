import subprocess,time,os
src=open('examples/selfhost/luckc.luck').read(); path='/tmp/luckc_codeedit.luck'
def wait_ok(p):
    while True:
        l=p.stdout.readline()
        if l.startswith('OK') or l.startswith('ERR'): return l.strip()
env=dict(os.environ); env['LUCK_SERVE']='1'; env['LUCK_CACHE']='1'
p=subprocess.Popen(['/tmp/luckc_s2'],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,env=env,text=True,bufsize=1)
open(path,'w').write(src)
p.stdin.write(path+'\t/tmp/se.lasm\n'); p.stdin.flush(); wait_ok(p)
ts=[]
for i in range(12):
    # change one literal in gen_one_fn_mode body
    s2=src.replace('"FUNC " + name','"FUNC%d " + name'%i,1)
    open(path,'w').write(s2)
    t0=time.perf_counter(); p.stdin.write(path+'\t/tmp/se.lasm\n'); p.stdin.flush(); r=wait_ok(p); ts.append((time.perf_counter()-t0)*1000)
p.stdin.close(); p.wait(); ts.sort()
print('code-edit', 'min %.3f median %.3f mean %.3f'%(ts[0],ts[len(ts)//2],sum(ts)/len(ts)), r)
