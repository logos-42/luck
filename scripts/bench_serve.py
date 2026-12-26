import subprocess,time,os
src=open('examples/selfhost/luckc.luck').read(); path='/tmp/luckc_e3.luck'
def wait_ok(p):
    while True:
        l=p.stdout.readline()
        if l.startswith('OK') or l.startswith('ERR'): return l.strip()
def bench(kind,n=15):
    env=dict(os.environ); env['LUCK_SERVE']='1'; env['LUCK_CACHE']='1'
    p=subprocess.Popen(['/tmp/luckc_s2'],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,env=env,text=True,bufsize=1)
    if kind=='comment': open(path,'w').write(src)
    srcpath=path if kind=='comment' else 'examples/selfhost/luckc.luck'
    p.stdin.write(srcpath+'\t/tmp/so.lasm\n'); p.stdin.flush(); wait_ok(p)
    ts=[]
    for i in range(n):
        if kind=='comment': open(path,'w').write(src+'\n# c%d\n'%i)
        t0=time.perf_counter(); p.stdin.write(srcpath+'\t/tmp/so.lasm\n'); p.stdin.flush(); r=wait_ok(p); ts.append((time.perf_counter()-t0)*1000)
    p.stdin.close(); p.wait(); ts.sort(); print(kind,'min %.3f median %.3f mean %.3f'%(ts[0],ts[len(ts)//2],sum(ts)/len(ts)),r)
bench('same',30); bench('comment',20)
