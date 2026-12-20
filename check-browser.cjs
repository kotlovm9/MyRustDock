const assert=require('node:assert/strict'),fs=require('fs');
(async()=>{
 const chromium=process.platform==='win32'?null:(await import('@sparticuz/chromium')).default;
 const browser=await require('playwright-core').chromium.launch(chromium?{args:chromium.args,executablePath:await chromium.executablePath(),headless:true}:{headless:true});
 try {
 const p=await browser.newPage({viewport:{width:1160,height:800}});
 const errors=[];p.on('pageerror',err=>errors.push(err.message));
 const html=name=>fs.readFileSync('src/'+name+'.html','utf8').replace('/*tray-ui*/',()=>fs.readFileSync('src/tray-ui.js','utf8'));
 const setup=async name=>{
   await p.goto('about:blank');
   await p.evaluate(()=>{window.log=[];window.chrome??={};window.chrome.webview={postMessage:s=>window.log.push(s),addEventListener:(_,fn)=>window.update=data=>fn({data})}});
   await p.setContent(html(name))
 };
 const update=data=>p.evaluate(m=>window.update(m),data);
 const log=()=>p.evaluate(()=>window.log);
 const tray={icons:[['7','Steam',''],['9','Telegram',''],['21','ABC','']],pinned:['7','9']};
 await setup('settings');
 await update({tray,order:['power','cpu','media','clock','tray','lang','battery'],options:{max:100,size:70,gap:4,bar_height:28,bar_opacity:80,bar_tray:1,bar_tools:1,battery_pct:1,notify_position:1},pins:[],other:[]});
 const drag=async(a,b)=>{
   const center=async sel=>{const r=await p.locator(sel).boundingBox();return [r.x+r.width/2,r.y+r.height/2]};
   await p.mouse.move(...await center(a));await p.mouse.down();await p.mouse.move(...await center(b),{steps:10});await p.mouse.up()
 };
 await p.locator('nav button').nth(6).click();
 await drag('[data-tool=cpu]','[data-tool=media]');
 assert.equal((await log()).at(-1),'order:power,media,cpu,clock,tray,lang,battery');
 await p.locator('nav button').nth(7).click();
 await drag('[data-key="7"]','[data-key="9"]');assert.equal((await log()).at(-1),'tray:7,9');
 await drag('[data-key="21"]','[data-key="9"]');assert.equal((await log()).at(-1),'tray:21,9');
 await update({tray:{...tray,pinned:[]},order:['clock','tray'],options:{tray_size:30,tray_gap:6,tray_columns:5,bar_dark:1,bar_opacity:87,bar_height:30},pins:[],other:[]});
 await drag('[data-key="7"]','[data-key="21"]');assert.equal((await log()).at(-1),'hidden:7,21');
 await setup('flyout');
 const checkSurface=async(kind,rgb)=>{
   const image=(await p.screenshot({omitBackground:true})).toString('base64');
   const samples=await p.evaluate(async bytes=>{
     const image=new Image();image.src='data:image/png;base64,'+bytes;await image.decode();
     const canvas=document.createElement('canvas');canvas.width=image.width;canvas.height=image.height;
     const c=canvas.getContext('2d');c.drawImage(image,0,0);
     return [[0,0],[0,image.height-1],[image.width-1,0],[image.width-1,image.height-1],[15,15]].map(([x,y])=>Array.from(c.getImageData(x,y,1,1).data));
   },image);
   // The native window owns the silhouette. No part of WebView may expose
   // the rectangular system backdrop, including a partial pixel at the edge.
   for(const color of samples.slice(0,4))
     assert.deepEqual(color,[...rgb,255],kind+' corner shows the backing surface: '+color);
   assert.equal(samples[4][3],255,kind+' interior must be opaque');
 };
 for(const [kind,width,data] of [
 ['language',224,[['Русский','1'],['Английский','2']]],
 ['wifi',360,{enabled:false}],['wifi',360,{enabled:true,problem:true,rows:[['TP-Link_6BE0','Подключено · 4/5','']]}],['tray',174,null],['trash',292,{count:3,mb:25}],
 ['dev-0000000000000001',300,{name:'Razer Viper Ultimate',kind:'mouse',percent:100,via:'2.4 GHz',charging:false}],
 ['media',400,{title:'Skrilla',artist:'Kodak Black',tone:'#49382c',source:'Spotify',playing:false,level:0,mixer:[[18,'Spotify',100]],position:132,duration:215}],
 ['clock',312,null],['calculator',312,null],['sound',292,{level:48,mute:false}],
 ['power',248,{sleep:true,hibernate:true}],['preferences',224,null],
 ['battery',292,{plans:[['1','Сбалансированная',true],['2','Высокая производительность',false]]}],
 ['bluetooth',360,{enabled:true,rows:[['AirPods','Сопряжено','quick']]}],
 ['notifications',360,{list:[]}]]){
   await p.setViewportSize({width,height:kind==='notifications'?426:300});
   await update({kind,data,tray,dark:true,opacity:58});await p.waitForTimeout(140);
   const fit=async()=>+(await log()).filter(s=>s.startsWith('fit:'+kind+':')).at(-1)?.split(':')[2];
   if(kind==='notifications'){await checkSurface(kind,[36,41,46]);assert.ok(Number.isNaN(await fit()));continue}
   const height=await fit();assert.ok(height>44&&height<600,kind+' '+height);
   await p.setViewportSize({width,height});await p.waitForTimeout(130);
   await checkSurface(kind,[36,41,46]);
   const overflow=await p.locator('main').evaluate(el=>[el.scrollHeight-el.clientHeight,el.scrollWidth-el.clientWidth]);
   console.log(kind,width,height,overflow);
   assert.ok(overflow[0]<=2&&overflow[1]<=2,kind+' overflow '+overflow);
   assert.equal(await p.locator('#close').count(),0);
   if(kind==='wifi'||kind==='bluetooth'){
    const sw=p.getByRole('switch'),rect=await sw.boundingBox(),title=await p.locator('strong').boundingBox();
    assert.ok(rect.width<=38&&rect.x-title.x-title.width<15&&Math.abs(rect.y-title.y)<6);
    if(process.env.QUAYDOCK_RENDER_DIR)await p.screenshot({path:process.env.QUAYDOCK_RENDER_DIR+'/'+kind+'.png'});
    await sw.click();assert.equal((await log()).at(-1),data.enabled?'radio:off':'radio:on')
   }
   if(kind==='tray'){
     if(process.env.QUAYDOCK_RENDER_DIR)await p.screenshot({path:process.env.QUAYDOCK_RENDER_DIR+'/tray.png'});
     await p.locator('#quick').click();assert.equal((await log()).at(-1),'windows-settings');
     await p.locator('#refresh').click();assert.equal((await log()).at(-1),'rescan');
     await p.locator('[data-key="21"]').click({button:'right'});assert.equal((await log()).at(-1),'native:21')
   }
   if(kind.startsWith('dev-')){
    assert.equal(await p.locator('progress').evaluate(el=>el.value),100);
    if(process.env.QUAYDOCK_RENDER_DIR)await p.screenshot({path:process.env.QUAYDOCK_RENDER_DIR+'/device.png',omitBackground:true});
    await p.locator('#refresh').click();assert.equal((await log()).at(-1),'device-refresh');
    await p.getByText('Скрыть с панели').click();assert.equal((await log()).at(-1),'device-hide')
   }
   if(kind==='power'){
     await p.getByText('Выключить',{exact:true}).click();
     await p.waitForTimeout(210);const expanded=await fit();assert.ok(expanded>height);
     await p.setViewportSize({width,height:expanded});await p.waitForTimeout(90);
     const yes=p.getByText('Да',{exact:true});
     assert.ok((await yes.evaluate(el=>getComputedStyle(el).boxShadow))!=='none');
     if(process.env.QUAYDOCK_RENDER_DIR)await p.screenshot({path:process.env.QUAYDOCK_RENDER_DIR+'/power.png'});
     await p.getByText('Нет',{exact:true}).click();await p.waitForTimeout(120);
     assert.equal(await fit(),height);
   }
   if(kind==='media'){
    if(process.env.QUAYDOCK_RENDER_DIR)await p.screenshot({path:process.env.QUAYDOCK_RENDER_DIR+'/player.png'});
    await p.locator('summary').click();await p.waitForTimeout(150);assert.ok(await fit()>height)
   }
 }
 for(const [size,columns,gap,count] of [[24,6,6,15],[16,3,2,7],[24,6,6,19],[40,12,12,25],[32,5,8,11]]){
   const width=Math.max(174,32+(size+16+gap)*columns-gap);
   await p.setViewportSize({width,height:500});
   const icons=Array.from({length:count},(_,i)=>[String(i),'App '+(i+1),'']);
   await update({kind:'tray',tray:{icons,pinned:[],size,columns,gap},dark:false,opacity:84,rgb:[241,243,247]});
   await p.waitForTimeout(100);
   if(count===15){
     await p.setViewportSize({width:302,height:199});
     await checkSurface('tray-light',[241,243,247]);
     await update({kind:'tray',tray:{icons,pinned:[],size,columns,gap},dark:true,opacity:15});
     await checkSurface('tray-dark',[36,41,46]);
   }
   const coords=await p.locator('.zone button').evaluateAll(nodes=>nodes.map(b=>b.getBoundingClientRect()));
   assert.equal(coords[0].width,size+16);
   assert.equal(coords.filter(b=>b.y===coords[0].y).length,columns);
   assert.equal(coords[columns].y-coords[0].y,size+16+gap);
   assert.equal(await p.locator('main').evaluate(el=>el.scrollWidth-el.clientWidth),0);
 }
 assert.deepEqual(errors,[]);
 console.log('Pointer drag and content sizing passed')
 }finally{await browser.close()}
})().catch(err=>{console.error(err);process.exitCode=1})
