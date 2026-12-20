const {JSDOM}=require('jsdom'),fs=require('fs'),assert=require('node:assert/strict');
function load(file){
 let dispatch;const messages=[];
 const src=fs.readFileSync('src/'+file+'.html','utf8').replace('/*tray-ui*/',()=>fs.readFileSync('src/tray-ui.js','utf8'));
 const doc=new JSDOM(src,{runScripts:'dangerously',beforeParse(win){
  win.chrome={webview:{postMessage:s=>messages.push(s),addEventListener:(k,f)=>dispatch=f}}
 }}).window.document;
 assert.equal(messages.shift(),'ready');
 return {doc,messages,update:data=>dispatch({data}),q:s=>doc.querySelector(s),all:s=>[...doc.querySelectorAll(s)]};
}
const tray={icons:[['9007199254740995','One',''],['7','Two','']],pinned:['7']};
const {q,all,messages,update}=load('flyout');
const show=(kind,data=null,dark=true)=>update({kind,data,tray,dark,battery:42,charging:true});
function click(label){const b=all('button').find(b=>b.textContent===label);assert.ok(b,label);b.click()}
for(const [kind,data] of Object.entries({wifi:[['Home','OK']],bluetooth:[['Headphones','OK']],clock:null,tray:null,power:null,language:[['RU','9']],sound:{level:22},trash:{count:1,mb:2},notifications:{request:true},calculator:null,battery:null})){
 show(kind,data);assert.ok(q('strong').textContent&&q('main').children.length,kind)
}
assert.equal(q('progress').value,42);
show('dev-0000000000000001',{name:'Razer Viper Ultimate',kind:'mouse',percent:100,charging:true,via:'2.4 GHz'});
assert.equal(q('progress').value,100);assert.ok(q('main').textContent.includes('Razer Viper Ultimate'));
show('dev-0000000000000002',{name:'Headset',kind:'headset',percent:0});
assert.equal(q('progress').value,0);assert.ok(!q('main').textContent.includes('Razer Viper Ultimate'));
show('dev-0000000000000002',{name:'Headset',kind:'headset',percent:null,asleep:true});
assert.ok(!q('progress')&&q('main').textContent.includes('Сон'));
for(const [title,action] of [['Выключить','shutdown'],['Перезагрузить','restart']]){
 show('power',{sleep:true,hibernate:true});
 const choice=all('main>button').find(b=>b.textContent.includes(title));
 assert.ok(choice,title);choice.click();
 assert.equal(messages.pop(),'ask:'+action);
 assert.equal(choice.nextElementSibling.querySelector('.yes').textContent,'Да');
 click('Нет');assert.equal(messages.pop(),'cancel-power');assert.equal(q('.yes'),null);
 choice.click();messages.pop();const yes=q('.yes');yes.click();yes.click();
 assert.deepEqual(messages.splice(0),[action+'-confirmed']);
}
show('power');const off=all('main>button').find(b=>b.textContent.includes('Выключить'));
off.click();off.click();assert.equal(q('.yes'),null);assert.deepEqual(messages.splice(0),['ask:shutdown','cancel-power']);
show('calculator');for(const k of ['8','÷','2','='])click(k);assert.equal(q('output').textContent,'4');
for(const k of ['÷','0','='])click(k);assert.equal(q('output').textContent,'Ошибка');
show('clock');const month=q('.line').textContent;click('›');assert.notEqual(q('.line').textContent,month);click('‹');assert.equal(q('.line').textContent,month);
show('sound',{level:12});q('input').value=76;q('input').oninput();assert.equal(messages.pop(),'volume:76');
show('notifications',{list:[['<img src=x>','ok']]},false);assert.ok(q('html.light'));assert.equal(q('.card').firstChild.textContent,'<img src=x>');assert.equal(q('main img'),null);
show('notifications',{unavailable:true});click('Центр уведомлений Windows');assert.equal(messages.pop(),'native-notices');
show('notifications',{request:true});click('Запросить доступ');assert.equal(messages.pop(),'allow');
show('tray');assert.equal(q('strong').textContent,'Трей');assert.equal(all('.zone').length,1);assert.equal(q('main').textContent.includes('Системный трей'),false);
assert.equal(q('.zone button').dataset.key,'9007199254740995');
q('.zone button').click();assert.equal(messages.pop(),'native:9007199254740995');
show('trash',{count:3,mb:23});click('Очистить корзину');assert.equal(messages.length,0);click('Отмена');assert.equal(messages.length,0);click('Очистить корзину');click('Да, очистить');assert.equal(messages.pop(),'empty-confirmed');
show('notifications',{list:[['Message','Hi']]});click('Очистить уведомления');assert.equal(messages.length,0);click('Да, очистить');assert.equal(messages.pop(),'clear-confirmed');
show('power', {sleep:true,hibernate:true});for(const name of ['Сон','Гибернация','Заблокировать','Выключить'])assert.ok(q('main').textContent.includes(name));
show('battery',{plans:[['1','Экономия',false],['2','Баланс',true]]});click('Экономия');assert.equal(messages.pop(),'plan:1');
show('wifi',{enabled:true,rows:[['Home','70%','join:1']]});assert.equal(q('header [role=switch]').getAttribute('aria-checked'),'true');q('header [role=switch]').click();assert.equal(messages.pop(),'radio:off');
show('bluetooth',{enabled:false,rows:[]});assert.equal(q('header [role=switch]').getAttribute('aria-checked'),'false');q('header [role=switch]').click();assert.equal(messages.pop(),'radio:on');
show('media',{title:'Track',artist:'Artist',playing:true,level:63});assert.equal(q('.master').value,'63');assert.ok(q('main').textContent.includes('Track'));
show('media',{title:'Paused',source:'Spotify',artist:'Artist',playing:false,level:33,position:72,duration:230,mixer:[[18,'Spotify',42]]});
assert.equal(q('.seek').value,'72');assert.ok(q('[aria-label="Играть"]'));assert.equal(q('.playing'),null);
q('.seek').value=95;q('.seek').onchange();assert.equal(messages.pop(),'transport:seek:95');
q('.app-volume').value=75;q('.app-volume').oninput();assert.equal(messages.pop(),'mix:18:75');
show('preferences');q('main button').click();assert.equal(messages.pop(),'preferences');
for(const kind of ['power','media','wifi','tray','notifications']){
 update({kind,dark:false,opacity:58,rgb:[241,243,247],tray,data:null});
 assert.ok(q('html.light'));assert.equal(q('html').style.getPropertyValue('--bg'),'rgb(241,243,247)',kind);
}
const s=load('settings');
const model={order:['power','cpu','media','clock','tray','lang','battery'],options:{max:100,size:70,gap:4,bar_height:28,bar_opacity:80,bar_tray:1,bar_tools:1,battery_pct:1,notify_position:1},tray,other:[],pins:[['k','x','',false],['divider','y','',true]],test:'start'};
s.update(model);assert.equal(s.messages.pop(),'delay:1350');model.options.delay=1350;model.test='end';s.update(model);assert.equal(s.messages.pop(),'rendered');
s.all('nav button')[3].click();
const menus=s.all('section button').filter(b=>b.textContent==='Иконки…');
assert.equal(menus.length,1);menus[0].click();assert.equal(s.messages.pop(),'icons:k');
s.all('nav button')[6].click();s.q('#battery_pct').click();assert.equal(s.messages.pop(),'battery_pct:0');
s.q('select').value=3;s.q('select').onchange();assert.equal(s.messages.pop(),'notify_position:3');
s.all('nav button')[0].click();s.q('#hide_taskbar').click();assert.equal(s.messages.pop(),'hide_taskbar:1');
for(const [text,cmd] of [['Сохранить…','backup'],['Восстановить…','restore']]){
 s.all('section button').find(b=>b.textContent===text).click();assert.equal(s.messages.pop(),cmd)
}

s.all('nav button')[7].click();
for(const [id,value] of [['tray_columns',5],['tray_size',32],['tray_gap',8]]){
 const el=s.q('#'+id);assert.ok(el,id);el.value=value;el.oninput();el.onchange();
 assert.equal(s.messages.pop(),id+':'+value);
}
const zones=s.all('.zone'),drag=zones[1].querySelector('button');
function dragTo(view,el,target){
 view.doc.elementFromPoint=()=>target;
 for(const [type,x] of [['pointerdown',0],['pointermove',20],['pointerup',20]]){
   const event=new view.doc.defaultView.MouseEvent(type,{bubbles:true,button:0,clientX:x,clientY:x});
   (x===0?el:target).dispatchEvent(event)
 }
}
dragTo(s,drag,zones[0].querySelector('button'));assert.equal(s.messages.pop(),'tray:9007199254740995,7');
s.all('nav button')[6].click();const tools=s.all('[data-tool]');assert.equal(tools.length,model.order.length);
dragTo(s,tools[0],tools[2]);assert.equal(s.messages.pop(),'order:cpu,media,power,clock,tray,lang,battery');

const key=(el,k)=>el.dispatchEvent(new el.ownerDocument.defaultView.KeyboardEvent('keydown',{key:k,altKey:true,bubbles:true,cancelable:true}));
key(tools[1],'ArrowRight');assert.equal(s.messages.pop(),'order:power,media,cpu,clock,tray,lang,battery');
s.all('nav button')[7].click();s.update({...model,tray:{...tray,pinned:['7','9007199254740995']}});
key(s.q('.zone button'),'ArrowRight');assert.equal(s.messages.pop(),'tray:7,9007199254740995');
s.update({...model,tray:{icons:[['7','Steam',''],['9007199254740995','INCY','']],pinned:['7'],incy:'9007199254740995',modes:{},registered:['7','9007199254740995']}});
assert.equal(s.q('#menu-icon').value,'9007199254740995');
const mode=s.q('#menu-mode');mode.value='2';mode.onchange();
assert.equal(s.messages.pop(),'menu_mode:9007199254740995,2');
s.q('#menu-icon').value='7';s.q('#menu-icon').onchange();
assert.equal(s.q('#menu-mode').value,'0');
show('wifi',{enabled:true,rows:[['Home','Подключено','']],clients:['Legion','Phone']});
assert.ok(q('main').textContent.includes('Legion'));assert.equal(q('button.network').disabled,true);
show('wifi',{enabled:false,rows:[]});q('header [role=switch]').click();assert.equal(messages.pop(),'radio:on');
for(const kind of ['wifi','bluetooth','sound','tray','notifications','power','clock','language','trash','media','preferences','battery','calculator']){
 const payload=['wifi','bluetooth'].includes(kind)?{enabled:true,problem:true,rows:[['TP-Link_6BE0','Подключено · 4/5','']]}:null;
 show(kind,payload);
 assert.equal(q('#close'),null,kind);
 assert.ok(!q('main').textContent.includes('Быстрые настройки Windows'));
 assert.ok(!q('main').textContent.includes('Поиск недоступен'));
 assert.equal(q('#quick').hidden,kind!=='tray');
 assert.equal(q('#refresh').hidden,!['wifi','bluetooth','tray'].includes(kind),kind);
 assert.equal(q('[role=switch]').hidden,!payload);
 if(payload)assert.ok(q('main').textContent.includes('TP-Link_6BE0'));
}
show('tray');q('#quick').click();assert.equal(messages.pop(),'windows-settings');
q('#refresh').click();assert.equal(messages.pop(),'rescan');
show('wifi',{enabled:null,unavailable:true});assert.ok(q('[role=switch]').disabled);
const mouse={id:'dev-0000000000000001',name:'Razer Viper Ultimate',kind:'mouse',percent:100,charging:true,visible:true};
const headset={id:'dev-0000000000000002',name:'Headset',kind:'headset',percent:0,visible:true};
s.update({...model,test:null,options:{...model.options,device_monitor:1},order:['clock',mouse.id,headset.id],devices:[mouse,headset]});
s.all('nav button')[6].click();
const first=s.q('[data-tool="'+mouse.id+'"]'),second=s.q('[data-tool="'+headset.id+'"]');
assert.ok(first.textContent.includes('100')&&second.textContent.includes('0'));
dragTo(s,first,second);assert.equal(s.messages.pop(),'order:clock,'+headset.id+','+mouse.id);
s.q('#switch-'+mouse.id).click();assert.equal(s.messages.pop(),'show_device:'+mouse.id+',0');
console.log('BatteryHub devices: separate menus, levels, order and visibility');
console.log('13 flyouts, settings, drag and drop, large IDs, access refusal and escaped text passed')
