(()=>{
if(globalThis.__lofyActive)return;
globalThis.__lofyActive=true;
const formats={Video:['Best','2160','1440','1080','720','480'],Audio:['MP3','WAV','M4A','FLAC','Opus'],Image:['Original']};
const website=/(^|\.)(youtube\.com|youtu\.be|instagram\.com|tiktok\.com|facebook\.com|soundcloud\.com|x\.com|vimeo\.com)$/i.test(location.hostname);
const urlOf=s=>{try{const u=new URL(s);return /^https?:$/.test(u.protocol)&&!u.username&&!u.password?u.href:null}catch{return null}};
const tiktok=/(^|\.)tiktok\.com$/i.test(location.hostname);
const instagram=/(^|\.)instagram\.com$/i.test(location.hostname);
function isReels(){return instagram&&/^\/(?:[\w.]+\/)?reels?(?:\/|$)/i.test(location.pathname)}
function tracked(){return tiktok||isReels()}
function reelURL(raw){
 try{
  const u=new URL(raw,location.href);
  if(!/^https?:$/.test(u.protocol)||!/(^|\.)instagram\.com$/i.test(u.hostname)||u.username||u.password||u.port)return null;
  if(/^\/share\/reel\/[\w-]{5,64}\/?$/i.test(u.pathname))return u.origin+u.pathname;
  const m=u.pathname.match(/^\/(?:(?!share\/)[\w.]+\/)?reels?\/([\w-]{5,32})\/?$/i);
  if(m&&m[1]!=='audio'&&m[1]!=='create')return 'https://www.instagram.com/reel/'+m[1]+'/';
 }catch{}
 return null;
}
let reelPlayer=null,reelAddress=null,reelSource='',lastMotion=0;
function reelItem(){
 const v=currentPlayer();
 const page=reelURL(location.href);
 let local=null;
 if(v){
  for(let scope=v,n=0;scope&&n<14&&scope!==document.body;scope=scope.parentElement,n++){
   if(scope!==v&&scope.querySelectorAll('video').length>1)break;
   const urls=new Set([...scope.querySelectorAll('a[href]')].map(a=>reelURL(a.href)).filter(Boolean));
   if(scope.tagName==='A'&&reelURL(scope.href))urls.add(reelURL(scope.href));
   if(urls.size===1){local=[...urls][0];break}
   if(scope.matches('article,main,[role="dialog"]'))break;
  }
 }
 const url=page||local;
 if(!url)return null;
 const src=v?.currentSrc||v?.src||'';
 if(page&&local!==page&&reelPlayer&&v&&v!==reelPlayer&&reelAddress===page&&reelSource!==src&&reelPlayer.isConnected)return null;
 if(v){reelPlayer=v;reelAddress=page;reelSource=src}
 return {live:true,kind:'Video',url,title:'Reel · '+url.split('/').filter(Boolean).at(-1),size:v?.videoHeight?v.videoHeight+'p':'Instagram'};
}
async function settledReel(){
 for(let n=0;n<6;n++){
  const before=location.href;
  const v=currentPlayer();
  await new Promise(resolve=>setTimeout(resolve,120));
  if(before===location.href&&v===currentPlayer()&&Date.now()-lastMotion>=170){
   const item=reelItem();
   if(item)return item;
  }
 }
 return null;
}


function pinVideo(link){
 try{
 const u=new URL(link,location.href);
 const m=u.pathname.match(/^\/(@[\w.-]+)\/video\/(\d{15,22})\/?$/);
 if(m&&/(^|\.)tiktok\.com$/i.test(u.hostname))return 'https://www.tiktok.com/'+m[1]+'/video/'+m[2];
 }catch{}
 return null;
}
function currentPlayer(){
 let winner=null,score=0;
 for(const v of document.querySelectorAll('video')){
  if(!v.isConnected||v.closest('[hidden]'))continue;
  const r=v.getBoundingClientRect(),x=Math.max(0,r.left),y=Math.max(0,r.top),w=Math.min(innerWidth,r.right)-x,h=Math.min(innerHeight,r.bottom)-y;
  if(w<80||h<85||v.checkVisibility?.({visibilityProperty:true})===false)continue;
  const area=w*h,mid=y+h/2;
  const stack=document.elementsFromPoint(x+w/2,mid);
  const front=stack.find(e=>e.tagName==='VIDEO');
  if(front&&front!==v)continue;
  const center=1-Math.abs(mid-innerHeight/2)/innerHeight;
  const s=area*center*(!v.paused&&!v.ended?1.17:1)*(v.closest('[role="dialog"]')?1.5:1);
  if(s>score){winner=v;score=s}
 }
 return winner;
}
function tiktokItem(v){
 if(!v)return null;
 const directId=playerId(v);if(directId)return asVideo(playerLink(directId,v),v);
 const card=v.closest('article,[data-e2e="recommend-list-item-container"],[data-e2e="feed-item"],[id^="one-column-item-"],[role="listitem"]');
 let scope=v,id='',author='',url=null;
 for(let n=0;scope&&scope!==document.body&&n<14;n++,scope=scope.parentElement){
  if(scope!==v&&scope.querySelectorAll('video').length>1)break;
  const nodes=[scope,...scope.querySelectorAll('[data-video-id],[data-item-id],[data-aweme-id],[id^="xgwrapper"],[id^="video-"]')];
  for(const node of nodes){
   const value=['data-video-id','data-item-id','data-aweme-id','id'].map(a=>node.getAttribute(a)||'').join(' ');
   const m=value.match(/(?:^|[^\d])(\d{15,22})(?!\d)/);
   if(m){id=m[1];break}
  }
  const links=[...scope.querySelectorAll('a[href]')].map(a=>a.href);
  if(scope.tagName==='A')links.unshift(scope.href);
  const pins=[...new Set(links.map(pinVideo).filter(Boolean))];
  url=pins.find(p=>id&&p.endsWith('/'+id))||(!id&&pins.length===1?pins[0]:null);
  if(!author)author=links.map(a=>a.match(/^https?:\/\/(?:[\w-]+\.)*tiktok\.com\/(@[\w.-]+)\/?(?:[?#].*)?$/i)?.[1]).find(Boolean)||'';
  if(url||scope===card||scope.matches('main,[role="dialog"]'))break;
 }
 if(!url&&id)url='https://www.tiktok.com/'+(author||'@_')+'/video/'+id;
 if(!url&&(!card||document.querySelectorAll('video').length===1))url=pinVideo(location.href);
 if(!url){
  const src=urlOf(v.currentSrc||v.src);
  if(src&&/(^|\.)(tiktokcdn(?:-us|-eu)?\.com|tiktokv\.com|byteoversea\.com|tiktokcdn\.us)$/i.test(new URL(src).hostname))url=src;
 }
 if(!url)return null;
 return {live:true,kind:'Video',url,title:pinVideo(url)?url.slice(url.indexOf('/@')+1):'Current TikTok video',size:v.videoHeight?v.videoHeight+'p':'TikTok'};
}
function playerId(v){
 return v?.closest('[id^="xgwrapper-"]')?.id?.match(/-(\d{15,22})$/)?.[1]||'';
}
function playerLink(id,v){
 const path=pinVideo(location.href);
 if(path?.endsWith('/'+id))return path;
 const card=v.closest('article,[data-e2e="feed-video"]');
 const links=Array.from(card?.querySelectorAll('a[href]')||[],a=>a.href);
 const link=links.map(pinVideo).find(x=>x?.endsWith('/'+id));
 if(link)return link;
 const authors=[...document.querySelectorAll('a[data-e2e="video-author-avatar"][href]')].map(a=>a.href).filter(Boolean);
 const handles=[...new Set([...links,...authors].map(x=>x.match(/^https?:\/\/(?:[\w-]+\.)*tiktok\.com\/(@[\w.-]+)\/?(?:[?#].*)?$/i)?.[1]).filter(Boolean))];
 return 'https://www.tiktok.com/'+(handles.length===1?handles[0]:'@_')+'/video/'+id;
}
function asVideo(url,v){
 return {live:true,kind:'Video',url,title:url.split('/').slice(-3).join('/'),size:v?.videoHeight?v.videoHeight+'p':'TikTok'};
}
function activeItem(){
 if(isReels())return reelItem();
 const v=currentPlayer();
 const id=playerId(v);
 if(id)return asVideo(playerLink(id,v),v);
 const detail=pinVideo(location.href);
 if(detail)return asVideo(detail,v);
 if(v){
  const item=tiktokItem(v);
  if(item)return item;
 }
 // Some TikTok layouts mount the player before the video element.
 const visible=[];
 for(const box of document.querySelectorAll('[id^="xgwrapper-"]')){
  const key=box.id?.match(/-(\d{15,22})$/)?.[1];
  if(!key)continue;
  const section=box.closest('[data-e2e="feed-video"],article,[id^="media-card-"]')||box;
  if(v&&!section.contains(v))continue;
  const r=section.getBoundingClientRect();
  const area=Math.max(0,Math.min(r.bottom,innerHeight)-Math.max(0,r.top))*Math.max(0,Math.min(r.right,innerWidth)-Math.max(0,r.left));
  if(area>7000)visible.push({key,box,area});
 }
 const best=visible.sort((a,b)=>b.area-a.area)[0];
 if(best)return asVideo(playerLink(best.key,best.box),v);
 return null;
}



function findStream(){
 if(typeof performance==='undefined'||!performance.getEntriesByType)return null;
 const entries=performance.getEntriesByType('resource');
 const candidates=[];
 for(let idx=entries.length-1;idx>=0;idx--){
  const name=entries[idx]?.name;
  if(!name||!/^https?:\/\//i.test(name))continue;
  try{
   const u=new URL(name);
   if(u.username||u.password)continue;
   const p=u.pathname.toLowerCase(),q=u.search.toLowerCase();
   if(/\.(?:ts|m4s|vtt|srt|jpg|jpeg|png|webp|gif|svg|js|css|woff2?|ico|json)(?:$|\?)/i.test(p))continue;
   const isM3u8=/\.m3u8(?:$|[/?#])/i.test(p)||/(?:^|[?&])[^=]*=[^&]*\.m3u8/i.test(q)||/[?&]type=m3u8\b/i.test(q);
   const isMpd=/\.mpd(?:$|[/?#])/i.test(p);
   const isDirect=/\.(?:mp4|webm|m4v|mov)$/i.test(p);
   if(!isM3u8&&!isMpd&&!isDirect)continue;
   const isMaster=isM3u8&&/(?:master|index|playlist)/i.test(p);
   const score=isMaster?3:(isM3u8||isMpd)?2:1;
   candidates.push({url:u.href,score,idx});
  }catch{}
 }
 candidates.sort((a,b)=>b.score-a.score||b.idx-a.idx);
 return candidates[0]?.url||null;
}
function get(el){
 if(isReels()&&el.tagName==='VIDEO')return {kind:'Video'};
 if(tiktok&&el.tagName==="VIDEO")return tiktokItem(el)||{kind:"Video"};
 let image=el.tagName==='IMG',kind=image?'Image':el.tagName==='AUDIO'?'Audio':'Video';
 let url=urlOf(el.currentSrc||el.src);
 if(image){
 let list=(el.srcset||'').split(/,\s*(?=https?:\/\/)/).map(s=>s.trim().split(/\s+/)).map(([s,w])=>({url:urlOf(s),weight:parseFloat(w)||1})).filter(x=>x.url);
 if(list.length){
 let orig=list.find(x=>/^https:\/\/i\.pinimg\.com\/originals\//i.test(x.url));
 url=(orig||list.sort((a,b)=>b.weight-a.weight)[0]).url;
 }
 if(!url||Math.max(el.naturalWidth,el.width)<120||Math.max(el.naturalHeight,el.height)<80)return;
 }else{
 if(!website&&el.tagName==='VIDEO'){
  if(el.mediaKeys)return;
  if(!url){
   const stream=findStream();
   if(stream)return {kind:'Video',url:stream,referrer:location.href,title:(document.title||'Video').slice(0,90),size:(el.videoHeight?el.videoHeight+'p · ':'')+( /\.m3u8/i.test(stream)?'HLS':/\.mpd/i.test(stream)?'DASH':location.hostname)};
  }
 }
 let a=urlOf(el.closest('a[href]')?.href);
 if(website||!url)url=a&&new URL(a).origin===location.origin?a:location.href;
 }
 return {kind,url,title:(el.alt||el.title||document.title||kind).slice(0,90),size:image?el.naturalWidth+' × '+el.naturalHeight:el.videoHeight?el.videoHeight+'p':''};
}
function collect(){
 let a=[],seen=new Set(); if(tracked()){const live=activeItem();if(live)a.push(live)}
 for(let el of document.querySelectorAll('video,audio,img')){
 if(!el.getClientRects().length)continue;
 if(tracked()){if(el.tagName!=='IMG')continue;const r=el.getBoundingClientRect();if(r.bottom<=0||r.top>=innerHeight||r.right<=0||r.left>=innerWidth)continue;}
 let item=get(el);
 if(!item||seen.has(item.url))continue;
 seen.add(item.url);a.push(item);if(a.length===80)break;
 }
 return a;
}
chrome.runtime.onMessage.addListener((m,s,reply)=>{
 if(m.type==='resolveReel'){if(!isReels()){reply(null);return}settledReel().then(reply,()=>reply(null));return true}
 if(m.type==='active')reply(tracked()?activeItem():null);
 if(m.type==='frames')reply([...document.querySelectorAll('iframe')].some(f=>{const r=f.getBoundingClientRect();return r.width>=180&&r.height>=100}));
 if(m.type==='scan')reply(collect());
 if(m.type==='disable'){disabled=true;hide();reply(true)}
 if(m.type==='enable'){disabled=false;syncPlayer();reply(true)}
});
let target,disabled=false,timer,host=document.createElement('div');
host.style.cssText='all:initial!important;position:fixed!important;z-index:2147483647!important;display:none!important;';
let shadow=host.attachShadow({mode:'closed'});
shadow.innerHTML='<style>*{box-sizing:border-box;font:600 13px Segoe UI,sans-serif;color:white}section{background:#191722;border-radius:13px;padding:6px;box-shadow:0 4px 18px #0005;display:flex;gap:5px;align-items:center}button,select{border:0;background:#312c40;border-radius:8px;cursor:pointer;padding:7px}button{background:linear-gradient(115deg,#7342ee,#974ee7);padding:7px 12px}button:hover{filter:brightness(1.18)}option{background:#201c2c}span{display:block;max-width:230px;background:#191722;border-radius:8px;padding:7px}span:empty{display:none}</style><section><select aria-label="Format"></select><button>↓ Lofy</button></section><span></span>';
let select=shadow.querySelector('select'),btn=shadow.querySelector('button'),status=shadow.querySelector('span');
function hide(){target=null;host.style.setProperty('display','none','important')}
function place(){
 if(!target)return;
 let r=target.getBoundingClientRect();
 if(!target.isConnected||r.bottom<15||r.top>innerHeight||r.right<10||r.left>innerWidth)return hide();
 host.style.setProperty('top',Math.max(6,Math.min(innerHeight-54,r.top+9))+'px','important');
 host.style.setProperty('left',Math.max(5,Math.min(innerWidth-host.offsetWidth-6,r.right-host.offsetWidth-9))+'px','important');
}
function show(el){
 let item=get(el);if(!item)return hide();
 if(!host.isConnected)document.documentElement.append(host);
 target=el;status.textContent='';select.replaceChildren();
 for(let kind of item.kind==='Video'?['Video','Audio']:[item.kind]){
 for(let x of formats[kind])select.add(new Option(kind==='Video'?'MP4 · '+(x==='Best'?x:x+'p'):x,kind+'|'+x));
 }
 host.style.setProperty('display','block','important');place();
}
document.addEventListener('pointermove',e=>{
 if(disabled||!e.isTrusted)return;
 if(e.composedPath().includes(host)){clearTimeout(timer);return}
 if(tracked()){const v=currentPlayer();if(v){const r=v.getBoundingClientRect();if(e.clientX>=r.left&&e.clientX<=r.right&&e.clientY>=r.top&&e.clientY<=r.bottom){clearTimeout(timer);if(v!==target)show(v);return}}}
 let el=e.target.closest?.('img,video,audio');
 if(!el){let found=document.elementsFromPoint(e.clientX,e.clientY);el=found.find(x=>x.matches('img,video,audio')&&(x.parentElement?.contains(e.target)||e.target.contains(x)||x.closest('a')?.contains(e.target)))}
 clearTimeout(timer);
 if(el){if(el!==target)show(el)}
 else if(target&&!(tracked()&&target.tagName==='VIDEO'))timer=setTimeout(hide,450);
},{passive:true,capture:true});
let scheduled=false,lastPlayer,lastSrc,skipPlayer;
function syncPlayer(){
 if(disabled||document.hidden)return;
 if(!tracked()){if(instagram&&lastPlayer){lastPlayer=null;hide()}else place();return}
 const v=currentPlayer();const src=v?.currentSrc||v?.src;
 if(!v){if(target?.tagName==='VIDEO')hide();lastPlayer=null;return}
 if(v!==lastPlayer||src!==lastSrc){skipPlayer=null;lastPlayer=v;lastSrc=src;status.textContent='';clearTimeout(timer)}
 if(v===skipPlayer)return;
 if(target!==v){let old=select.value;show(v);if(old&&old!=='Image|Original')select.value=old;}else place();
}
function update(){if(scheduled)return;scheduled=true;requestAnimationFrame(()=>{scheduled=false;if(instagram||tiktok)syncPlayer();else place()})}
addEventListener('scroll',()=>{if(isReels())lastMotion=Date.now();update()},true);addEventListener('resize',update);
if(instagram){addEventListener('popstate',update);let previous=location.pathname;setInterval(()=>{if(!disabled&&!document.hidden&&previous!==location.pathname){previous=location.pathname;update()}},350)}
if(tiktok||instagram){if(typeof MutationObserver!=='undefined'){new MutationObserver(changes=>{if(changes.some(c=>c.type==='attributes'||[...c.addedNodes].some(n=>n.nodeType===1&&(n.matches('video,[id^=xgwrapper]')||n.querySelector('video')))))update()}).observe(document.documentElement,{subtree:true,childList:true,attributes:true,attributeFilter:['id','src']})}for(const name of ['play','playing','loadedmetadata','emptied','visibilitychange','scrollend','transitionend'])document.addEventListener(name,update,true);update();}
addEventListener('keydown',e=>{if(e.key==='Escape'){skipPlayer=target;hide()}});
btn.onclick=async e=>{
 if(!e.isTrusted||!target)return;
 const video=tracked()&&target.tagName==='VIDEO';const choice=select.value;btn.disabled=true;
 let item=video?(isReels()?await settledReel():activeItem()):get(target);btn.disabled=false;if(!item?.url){status.textContent='Use Share → Copy link, then paste in the Lofy panel.';return;}
 let [kind,option]=choice.split('|');btn.disabled=true;
 const order={url:item.url,kind,option};
 if(item.referrer||(!website&&item.url!==location.href))order.referrer=item.referrer||location.href;
 try{let res=await chrome.runtime.sendMessage({type:'send',order});status.textContent=res.message}
 catch{status.textContent='Refresh this tab and try again.'}
 finally{btn.disabled=false;clearTimeout(timer);timer=setTimeout(()=>{if(tracked()&&target?.tagName==='VIDEO')status.textContent='';else hide()},2800)}
};
})();


