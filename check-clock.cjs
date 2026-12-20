const fs=require("fs"),assert=require("node:assert/strict");
(async()=>{
 const chromium=process.platform==='win32'?null:(await import('@sparticuz/chromium')).default;
 const browser=await require('playwright-core').chromium.launch(chromium?{args:chromium.args,executablePath:await chromium.executablePath(),headless:true}:{headless:true});
 try {
 const p=await browser.newPage({viewport:{width:656,height:408},locale:'ru-RU',timezoneId:'Europe/Moscow'});
 const errors=[];p.on('pageerror',e=>errors.push(e.message));
 const setup=async file=>{
  await p.goto('about:blank');
  await p.evaluate(()=>{window.log=[];window.chrome??={};window.chrome.webview={postMessage:s=>window.log.push(s),addEventListener:(_,f)=>window.update=m=>f({data:m})}});
  await p.setContent(fs.readFileSync('src/'+file+'.html','utf8').replace('/*app-logo*/','data:image/x-icon;base64,'+fs.readFileSync('assets/logo.ico').toString('base64')).replace('/*tray-ui*/',()=>fs.readFileSync('src/tray-ui.js','utf8')));
 };
 const update=m=>p.evaluate(m=>window.update(m),m);
 const messages=()=>p.evaluate(()=>window.log);
 const save=async name=>{if(process.env.QUAYDOCK_RENDER_DIR)await p.screenshot({path:process.env.QUAYDOCK_RENDER_DIR+'/'+name+'.png'})};
 await setup('flyout');
 const m={kind:'clock',dark:true};
 await update(m);await p.locator('#tasks-connect').click();
 assert.equal(JSON.parse((await messages()).at(-1).slice(6)).op,'connect');
 const date=await p.locator('.week .on').getAttribute('data-date');
 m.data={list:'one',lists:[{id:'one',title:'Мои задачи'}],items:[
 {id:'a',title:'Проверить сборку MyRustDock',due:date},
 {id:'b',title:'Подготовить заметки к выпуску',due:date},
 {id:'c',title:'Обновить список приложений',due:''},
 {id:'d',title:'Сохранить резервную копию',due:'',done:true}]};
 await update(m);await p.waitForTimeout(140);
 const fit=+(await messages()).filter(s=>s.startsWith('fit:clock:')).at(-1).split(':').at(-1);
 assert.ok(fit>285&&fit<540,fit);
 await p.setViewportSize({width:656,height:fit});await p.waitForTimeout(125);
 assert.ok(await p.evaluate(()=>document.querySelector('.agenda').getBoundingClientRect().left>document.querySelector('.month').getBoundingClientRect().right));
 await save("calendar");
 await p.locator('.week .on').click();assert.equal(await p.locator('.task-row').count(),2);
 await p.locator('.task-text').first().click();await p.locator('.edit input').first().fill('Новая задача');
 await p.getByText('Сохранить',{exact:true}).click();
 assert.equal(JSON.parse((await messages()).at(-1).slice(6)).op,'edit');
 await update(m);await p.locator('.task-text').first().click();
 await p.getByText('Удалить',{exact:true}).click();
 const before=(await messages()).filter(s=>s.startsWith('tasks:')).length;
 await p.getByText('Отмена',{exact:true}).click();
 assert.equal((await messages()).filter(s=>s.startsWith('tasks:')).length,before);
 await p.setViewportSize({width:380,height:700});await update({...m,dark:false});
 assert.ok(await p.evaluate(()=>document.querySelector('.agenda').getBoundingClientRect().top>=document.querySelector('.month').getBoundingClientRect().bottom));
 await setup('settings');await p.setViewportSize({width:1160,height:950});

 const options={bar_length:100,bar_radius:0,bar_height:28,bar_dark:1,bar_opacity:87,island:1};
 const config={options,tray:{icons:[],pinned:[]},order:['power','clock','tray'],pins:[],other:[]};
 await update(config);
 const title=p.locator('#caption');
 assert.equal(await title.count(),1);
 assert.ok(await title.locator('img').evaluate(i=>i.naturalWidth>0));
 assert.ok(await title.evaluate(t=>getComputedStyle(t).backgroundColor===getComputedStyle(document.body).backgroundColor));
 assert.ok(await title.evaluate(t=>t.getBoundingClientRect().bottom<=document.querySelector('main').getBoundingClientRect().top));
 for(const action of ['minimize','maximize','close']){
    await p.locator('#caption [data-window='+action+']').click();
    assert.equal((await messages()).at(-1),'window:'+action);
 }
 await title.locator('.drag').dblclick();
 assert.equal((await messages()).at(-1),'window:maximize');
 await update({frameMaximized:true});assert.equal(await title.locator('[data-window=maximize]').getAttribute('title'),'Восстановить');
 await update({frameMaximized:false});await save('settings');
 await p.locator('nav button').nth(5).click();
 assert.equal(await p.locator('#hyperglass').count(),0);
 const bar=p.locator('#stage .top');
 const width=(await bar.boundingBox()).width;
 for(const [key,n] of [['bar_length',73],['bar_radius',50]]){
   await p.locator('#'+key).fill(String(n),{timeout:1800});
   assert.equal((await messages()).at(-1),key+':'+n);
   options[key]=n;
   await update(config);
 }
 assert.ok(Math.abs((await bar.boundingBox()).width-width*.73)<2);
 assert.equal(await bar.evaluate(el=>el.style.borderRadius),'14px');
 await save('bar');
 assert.deepEqual(errors,[]);console.log('Calendar, date filter, edit, cancel delete, layout and bar geometry passed',fit);
 } finally {await browser.close()}
})().catch(err=>{console.error(err);process.exitCode=1})
