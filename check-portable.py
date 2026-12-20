"""Run portable behavioral checks and mutations in an isolated source copy."""
import os,shutil,subprocess,tempfile
from pathlib import Path
root=Path.cwd()
with tempfile.TemporaryDirectory() as temp:
    path=Path(temp)
    shutil.copytree('src',path/'src')
    # The small harness has no Win32 linker dependencies. Exercise the
    # portable profile implementation here and the Win32 path in cargo test.
    if os.name=='nt':
        file=path/'src/profile.rs'
        source=file.read_text(encoding='utf8')
        file.write_text(source.replace('cfg(not(windows))','cfg(all())').replace('cfg(windows)','cfg(any())'),encoding='utf8')
    (path/'portable').mkdir()
    shutil.copytree('assets',path/'assets')
    for f in ['portable/tests.rs','portable/Cargo.toml','portable/Cargo.lock','profile.ini']:shutil.copy(f,path/f)
    def test():
        return subprocess.run(['cargo','test','--offline','--locked','--quiet','--manifest-path','portable/Cargo.toml','--target-dir',str(root/'portable'/'target')],cwd=path,capture_output=True,text=True,encoding="utf-8",errors="replace")
    result=test()
    if result.returncode:raise RuntimeError(result.stderr+result.stdout)
    print(result.stdout)
    for name,old,new in [
        ('icons','longest.min(512)','longest.min(64)'),
        ('icons','(side - img.height()) / 2','(side - img.height()) / 3'),
        ('icons','.take(6)','.take(9)'),
        ('devices','*n <= 100','*n < 100'),
        ('devices','row["connected"] == false','row["connected"] == true'),
        ('devices','seen.insert(d.id)','!seen.insert(d.id)'),
        ('battery','[90, 83, 75, 255]','[210, 210, 210, 255]'),
        ('tray_decode','size < 952','size < 951'),
        ('profile','if self.bar_dark {','if !self.bar_dark {'),
        ('backup','old.serialize().as_bytes()','p.serialize().as_bytes()'),
        ('tray_protocol','word.eq_ignore_ascii_case("incy")','false'),
        ('tray_protocol','matches.next().is_none().then_some(*found)','Some(*found)'),
        ('profile','value.clamp(16, 40)','value.clamp(16, 80)'),
        ('profile','self.tray_size + 16 + self.tray_gap','self.tray_size + 18 + self.tray_gap'),
        ('profile','1..=5 if self.menu_modes','1..=99 if self.menu_modes'),
        ('profile','self.key != "trash"','true'),
        ('behavior','"ask:restart" => self.0 = Some("restart")','"ask:restart" => self.0 = Some("shutdown")'),
        ('tray_protocol','version == Some(4)','version == Some(3)'),
        ('tray_protocol','r.pid == pid','r.pid != pid'),
        ('tray_protocol','msg.operation == 0 || r.callback == 0','true'),
        ('tray_decode','0x34753423','0x34753424'),
        ('behavior','>= u64::from(delay)','> u64::from(delay)'),('behavior','(x as f32 - cx) * travel','(x as f32 - cx) * 0.9 * travel'),('layout','if media_visible && p.show_media','if !media_visible && p.show_media'),('layout','(width - cw) / 2','(width - cw) / 3'),('behavior','t * t * t *','t * t *'),('behavior','corner >= 2','corner == 2'),('behavior','pins.insert(i, id)','pins.insert(i.min(0), id)'),('profile','clamp(30, 100)','clamp(20, 100)'),('layout','(available - width) / 2','(available - width) / 3'),('profile','clamp(22, 52)','clamp(22, 95)'),('profile','value.clamp(0, 3)','value.clamp(0, 6)'),('battery','i32::from(n)','i32::from(n.min(0))'),('backup','model["version"] != 1','model["version"] == 1')]:
        src=path/'src'/(name+'.rs')
        original=src.read_text(encoding='utf8')
        assert old in original,old
        src.write_text(original.replace(old,new,1),encoding='utf8')
        result=test()
        assert 'test result: FAILED' in result.stdout,(name,old,result.stderr)
        print('killed',name,old,flush=True)
        src.write_text(original,encoding='utf8')
