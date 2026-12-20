let pointerBusy=false;
function movable(tile,selector,drop,step) {
 tile.draggable=false;tile.style.touchAction='none';tile.style.userSelect='none';
 tile.onkeydown=e=>{
  if(e.altKey&&['ArrowLeft','ArrowRight'].includes(e.key)){
   e.preventDefault();step(e.key==='ArrowLeft'?-1:1);
  }
 };
 tile.onpointerdown=e=>{
  if(e.button!==0||pointerBusy)return;
  pointerBusy=true;
  const controller=new AbortController(),options={capture:true,signal:controller.signal};
  let moved=false,target=null;
  const clear=()=>{
   pointerBusy=false;controller.abort();target?.classList.remove('over');tile.classList.remove('moving');
   if(window.pendingModel){const data=window.pendingModel;window.pendingModel=null;queueMicrotask(()=>receive({data}))}
  };
  const at=p=>document.elementFromPoint(p.clientX,p.clientY)?.closest(selector);
  document.addEventListener('pointermove',p=>{
   if(p.pointerId!==e.pointerId||(!moved&&Math.hypot(p.clientX-e.clientX,p.clientY-e.clientY)<4))return;
   moved=true;tile.classList.add('moving');target?.classList.remove('over');
   target=at(p);target?.classList.add('over');
   const strip=tile.closest('.arrange');
   if(strip){const r=strip.getBoundingClientRect();strip.scrollLeft+=p.clientX>r.right-22?14:p.clientX<r.left+22?-14:0}
  },options);
  document.addEventListener('pointerup',p=>{
   if(p.pointerId!==e.pointerId)return;
   if(moved){
    const node=at(p);
    document.addEventListener('click',ev=>{if(ev.target.closest(selector)){ev.preventDefault();ev.stopImmediatePropagation()}},{once:true,capture:true,signal:AbortSignal.timeout(90)});
    clear();drop(node)
   }else clear()
  },options);
  document.addEventListener('pointercancel',clear,options);
  window.addEventListener('blur',clear,{signal:controller.signal});
  if(tile.setPointerCapture)tile.setPointerCapture(e.pointerId)
 }
}
function trayGrid(zone,size=24,columns=6,gap=6){
 if(!zone)return;
 const cell=size+16,compact=document.body.dataset.kind==='tray';
 zone.style.setProperty('--tray-size',size+'px');
 zone.style.setProperty('--tray-cell',cell+'px');
 zone.style.gap=gap+'px';
 zone.style.maxWidth=(columns*(cell+gap)-gap+(compact?0:18))+'px';
 zone.style.marginInline=compact?'auto':'0';
 zone.style.minHeight=(cell+(compact?0:18))+'px';
}
function trayEditor(parent,model,compact=false){
 const el=(tag,root,label='',cls='')=>{const a=document.createElement(tag);a.textContent=label;a.className=cls;root.append(a);return a};
 const container=el('div',parent,'','tray-editor');
 const style=el('style',container);
 style.textContent='.tray-editor{margin:12px 0;font-size:12px}.tray-editor p{margin:9px 2px;color:var(--muted)}.zone{display:flex;align-items:center;flex-wrap:wrap;gap:5px;min-height:59px;background:var(--card);padding:8px;border:1px solid var(--border);border-radius:9px}.zone button{display:flex;align-items:center;justify-content:center;min-width:40px;min-height:40px;padding:7px}.zone img{height:var(--tray-size,24px);width:var(--tray-size,24px);object-fit:contain}.zone[data-pinned=false] button{min-width:0;min-height:0;flex:0 0 var(--tray-cell,40px);width:var(--tray-cell,40px);height:var(--tray-cell,40px);padding:6px;overflow:hidden}.zone.over,.zone button.over{outline:2px solid #168fff}.zone span{margin:auto;color:var(--muted)}';
 const items=new Map(model.icons.map(([key,label,url])=>[key,{label,url}]));

 for(const pinned of compact?[false]:[true,false]){
  if(!compact)el('p',container,pinned?'На панели':'В трее');
  const zone=el('div',container,'','zone');
  if(!pinned)trayGrid(zone,model.size,model.columns,model.gap);
  const ids=pinned?model.pinned:(model.hidden??model.icons.map(a=>a[0]).filter(k=>!model.pinned.includes(k)));
  if(!ids.length)el('span',zone,pinned?'Перетащите значок сюда':'Нет доступных значков');
  zone.dataset.pinned=String(pinned);
  for(const id of ids){
   const item=items.get(id),b=el('button',zone,'','');
   b.dataset.key=id;b.title=(item?.label||'Недоступный значок '+id)+' · '+(pinned?'Открепить':'Закрепить');
   if(compact){b.title=(item?.label||'Приложение')+' · Меню';b.oncontextmenu=e=>{e.preventDefault();send('native:'+id)}}
   b.setAttribute('aria-label',b.title);
   if(item?.url){const img=el('img',b);img.src=item.url;img.draggable=false}else b.textContent=item?.label?.slice(0,2)||'×';
   b.onclick=()=>send(compact?'native:'+id:'tray:'+id+','+(pinned?'off':'end'));if(!compact){
    const move=(to,pin)=>send((pin?'tray:':'hidden:')+id+','+to);
    movable(b,'.zone button,.zone',dest=>{
     if(!dest){send('pinoutside:'+id);return}
     if(dest===b)return;
     move(dest.dataset.key||'end',dest.closest('.zone').dataset.pinned==='true');
    },dir=>{const to=ids[ids.indexOf(id)+dir];if(to)move(to,pinned)})
   }else{
    b.draggable=!!item;b.ondragstart=e=>{e.dataTransfer.setData('text/plain',id);e.dataTransfer.effectAllowed='move'};
    b.ondragend=e=>{if(e.dataTransfer.dropEffect==='none')send('pinoutside:'+id)}
   }
  }
 }
 if(!compact)el('p',container,'Перетащите значок на нужное место. Alt + ← / → меняет порядок. Щелчок закрепляет или убирает значок.');
}
