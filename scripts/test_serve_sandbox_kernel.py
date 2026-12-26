import os,socket,subprocess,time
sock='/tmp/luck_sbx.sock'
try: os.remove(sock)
except FileNotFoundError: pass
env=dict(os.environ); env.update(LUCK_SERVE_SOCKET=sock, LUCK_SERVE_ROOT='/work/liuyuanjie/luck', LUCK_SERVE_SANDBOX='1')
p=subprocess.Popen(['/tmp/luckc_s2'],env=env,stdout=subprocess.DEVNULL,stderr=subprocess.PIPE)
for _ in range(100):
    if os.path.exists(sock): break
    time.sleep(0.05)
s=socket.socket(socket.AF_UNIX); s.connect(sock); f=s.makefile('rwb')
def req(line):
    t0=time.perf_counter(); f.write((line+'\n').encode()); f.flush(); r=f.readline().decode().strip(); return r,(time.perf_counter()-t0)*1000
try: os.remove('/tmp/sandbox_escape.txt')
except FileNotFoundError: pass
print('read_escape:', req('examples/selfhost/sandbox_read_escape.luck\tlucky/probe1.out'))
print('write_escape:', req('examples/selfhost/sandbox_write_escape.luck\tlucky/probe2.out'))
print('inside:', req('examples/selfhost/sandbox_inside.luck\tlucky/probe3.txt'), open('lucky/probe3.txt').read() if os.path.exists('lucky/probe3.txt') else 'NO_FILE')
print('escape_file_exists:', os.path.exists('/tmp/sandbox_escape.txt'))
ts=[]
for i in range(5):
    r,ms=req('examples/selfhost/luckc.luck\tlucky/sbx_out.lasm'); ts.append(ms)
print('sandbox_compile_ms min %.1f median %.1f'%(min(ts), sorted(ts)[len(ts)//2]), r)
f.close(); s.close(); p.terminate(); p.wait(timeout=5)
