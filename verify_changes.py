from pathlib import Path
from shutil import copytree,copy2
from subprocess import run,PIPE
from tempfile import TemporaryDirectory
from difflib import SequenceMatcher
import re,itertools,os
root=Path.cwd()
fns=[]
for p in Path('src').glob('*.rs'):
    body=p.read_text('utf8').split('#[cfg(test)]\nmod tests')[0]
    for f in re.finditer(r'(?m)^([ ]*)(?:pub.*? )?(?:unsafe )?fn (\w+)\(.*?^\1}',body,re.S):
        lines=[l.strip() for l in f[0].splitlines() if len(l.strip())>3]
        if len(lines)>=8:fns.append((p.stem+'::'+f[2],lines))
print('Scanned',len(fns),'Similar',[(x[0],y[0])for x,y in itertools.combinations(fns,2)if SequenceMatcher(None,x[1],y[1]).ratio()>=.8],flush=True)
mutants=[
 ('behavior','>= u64::from(delay)','> u64::from(delay)','delay_restarts'),
 ('effects','Some(Kind::Minimize)','Some(Kind::Open)','animated_only_on_real'),
 ('popup','x >= close.left','x < close.left','close_button_only'),
 ('profile','clamp(22, 52)','clamp(22, 95)','legacy_profile_enables'),
 ('layout','(width - cw) / 2','(width - cw) / 3','clock_remains_centered'),
 ('surface','cx: 256, cy: 256','cx: 32, cy: 32','loads_native_large'),
 ('meters','total.saturating_sub(idle)','total.saturating_add(idle)','cpu_uses_deltas'),
 ('menu','id == 13 && p.hide','id == 13 && !p.hide','commands_match_pinning')]
with TemporaryDirectory(dir=root) as scratch:
    tmp=Path(scratch)
    for d in ('src','assets'):copytree(root/d,tmp/d)
    for f in ('Cargo.lock','Cargo.toml','profile.ini'):copy2(root/f,tmp/f)
    def test(name):
        result=run(['cargo','test','--release','--locked','--offline','--quiet','--target-dir',os.environ.get('CARGO_TARGET_DIR',str(root/'target')),name],cwd=tmp,stdout=PIPE,stderr=PIPE)
        if result.returncode and b'test result: FAILED' not in result.stdout:raise RuntimeError(result.stderr.decode('utf8','replace')[:600])
        return result.returncode
    assert test('')==0
    for name,old,new,filter in mutants:
        f=tmp/'src'/f'{name}.rs'
        body=f.read_text('utf8')
        assert old in body,old
        try:
            f.write_text(body.replace(old,new,1),'utf8')
            print(filter,'killed' if test(filter) else 'SURVIVED',flush=True)
        finally:f.write_text(body,'utf8')
