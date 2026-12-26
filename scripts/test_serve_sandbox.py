import os,socket,subprocess,time,stat,glob
sock='/tmp/luck_sandbox.sock'
try: os.remove(sock)
except FileNotFoundError: pass
env=dict(os.environ); env.update(LUCK_SERVE_SOCKET=sock, LUCK_CACHE='1', LUCK_SERVE_ROOT='/work/liuyuanjie/luck')
p=subprocess.Popen(['/tmp/luckc_s2'],env=env,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
for _ in range(100):
    if os.path.exists(sock): break
    time.sleep(0.05)
mode=stat.S_IMODE(os.stat(sock).st_mode)
print('socket_mode=%o'%mode)
s=socket.socket(socket.AF_UNIX); s.connect(sock); f=s.makefile('rwb')
def req(line):
    f.write((line+'\n').encode()); f.flush(); return f.readline().decode().strip()
print('outside_out:', req('examples/selfhost/luckc.luck\t/tmp/evil.lasm'))
print('outside_src:', req('/etc/passwd\tlucky/evil.lasm'))
print('inside:', req('examples/selfhost/luckc.luck\tlucky/out_test.lasm'))
f.close(); s.close(); p.terminate(); p.wait(timeout=5)
key='lucky/.cache_key'
print('key_exists', os.path.exists(key), 'key_mode=%o'%(stat.S_IMODE(os.stat(key).st_mode) if os.path.exists(key) else 0))
caches=glob.glob('lucky/hull_v3_*.lasm')
print('cache_count', len(caches), 'cache_mode=%o'%(stat.S_IMODE(os.stat(caches[0]).st_mode) if caches else 0))
