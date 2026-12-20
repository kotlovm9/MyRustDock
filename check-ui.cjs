const fs=require('fs'),assert=require('node:assert/strict');
const html=fs.readFileSync('src/settings.html','utf8');
const js=html.split('<script>')[1].split('</script>')[0];
new Function(js);
const view=new Function(js.split('const pages=')[1]?'return '+js.split('const pages=')[1].split(';\n')[0]:'return []')();
for(const key of ['island','cpu','bar_height','hide','opacity','genie_ms','seconds','previews','startup','reveal_delay','show_media','hide_taskbar','bar_reserve','battery_pct','show_notifications','bar_tray','genie']){
 assert.equal(view.flat(Infinity).filter(s=>s===key).length,1,key);
}
assert.equal(new Set(view.map(a=>a[0])).size,view.length);
console.log(view.length+' sections checked')
