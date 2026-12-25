function manualLink(){
 const raw=$('manual').value.trim();
 if(!raw)return null;
 const text=raw.match(/https?:\/\/[^\s<>"']+/i)?.[0];
 if(!text)return false;
 try{
 const u=new URL(text);
 if(u.username||u.password||u.port)return false;
 const host=u.hostname;
 if(reels){if(!/(^|\.)instagram\.com$/i.test(host))return false;
 const m=u.pathname.match(/^\/(?:(?!share\/)[\w.]+\/)?reels?\/([\w-]{5,32})\/?$/i);
 if(m&&!['audio','create'].includes(m[1]))return 'https://www.instagram.com/reel/'+m[1]+'/';
 const share=u.pathname.match(/^\/share\/reel\/([\w-]{5,64})\/?$/i);return share?'https://www.instagram.com/share/reel/'+share[1]+'/':false;}
 const full=u.pathname.match(/^\/(@[\w.-]+)\/video\/(\d{15,22})/);
 if(full&&/(^|\.)tiktok\.com$/i.test(host))return 'https://www.tiktok.com/'+full[1]+'/video/'+full[2];
 const short=/^(vm|vt)\.tiktok\.com$/i.test(host)?u.pathname.match(/^\/([A-Za-z0-9_-]+)\/?/):null;
 if(short)return 'https://'+host+'/'+short[1]+'/';
 const t=/^(?:www\.)?tiktok\.com$/i.test(host)&&u.pathname.match(/^\/t\/([A-Za-z0-9_-]+)\/?/);
 if(t)return 'https://www.tiktok.com/t/'+t[1]+'/';
 }catch{}
 return false;
}


const $=id=>document.getElementById(id),modes=['Video','Audio','Image'],options={Video:['Best','2160','1440','1080','720','480'],Audio:['MP3','WAV','M4A','FLAC','Opus'],Image:['Original']};
const WEBSITE_RE=/(^|\.)(youtube\.com|youtu\.be|instagram\.com|tiktok\.com|facebook\.com|soundcloud\.com|x\.com|vimeo\.com)$/i;
let reels=false,feed=false,watch,tab,pattern,registration,items=[],item,kind='Video',prefs={};
const say=t=>$('status').textContent=t;
const call=message=>chrome.runtime.sendMessage(message);
const sendTab=type=>chrome.tabs.sendMessage(tab.id,{type});
function setMode(k){
 kind=k;
 document.querySelectorAll('nav button').forEach((b,i)=>{b.classList.toggle('on',k===modes[i]);b.disabled=item?.kind==='Image'?i!==2:item?.kind==='Audio'?i!==1:item?.kind==='Video'?i===2:false});
 $('format').replaceChildren(...options[k].map(x=>new Option(k==='Video'?'MP4   ·   '+(x==='Best'?'Best available':x+'p'):k==='Image'?'Best available image':x,x)));
 if(options[k].includes(prefs[k]))$('format').value=prefs[k];
}
document.querySelectorAll('nav button').forEach((b,i)=>b.onclick=()=>setMode(modes[i]));
$('format').onchange=()=>{prefs[kind]=$('format').value;chrome.storage.local.set({prefs})};
let sentToDesktop=false;
function bridgeState(connected){
 $('bridge').textContent=connected?'● Connected':'○ Not verified';
 $('bridge').classList.toggle('live',connected);
}
function waitForPlayer(){
 item=null;
 $('send').disabled=true;
 $('send').textContent='Select a media source';
 $('fallback').hidden=true;
 [...$('items').children].forEach(b=>b.classList.toggle('on',false));
}
function choose(i){
 $('send').textContent='↓ Send to LofyDownloader';
 item=items[i];$('fallback').hidden=!item.live;setMode(item.kind||'Video');
 [...$('items').children].forEach((b,j)=>b.classList.toggle('on',i===j));
 $('send').disabled=false;say('');
}
function mapCaptured(list){
 return (Array.isArray(list)?list:[]).map(c=>({
  captured:true,
  kind:c.kind||'Video',
  url:c.url,
  referrer:c.referrer||tab.url,
  headers:c.headers||{},
  title:(tab.title||c.host||'Stream').slice(0,120),
  size:[c.mediaType,c.res,c.sizeText,c.host].filter(Boolean).join(' · ')
 }));
}
function buildGeneralItems(capturedList,found,pageTitle,pageUrl,isWebsite){
 const pageItem={page:true,title:pageTitle,url:pageUrl};
 const seen=new Set();
 const dedup=list=>list.filter(x=>{
  if(!x?.url||seen.has(x.url))return false;
  seen.add(x.url);return true;
 });
 if(isWebsite){
  const cap=dedup(capturedList);
  const rest=dedup(found);
  return [pageItem,...cap,...rest];
 }
 const cap=dedup(capturedList);
 seen.add(pageUrl);
 const rest=dedup(found);
 return [...cap,pageItem,...rest];
}
async function scan(){
 clearInterval(watch);
 $('send').disabled=true;
 try{
 [tab]=await chrome.tabs.query({active:true,currentWindow:true});
 if(!/^https?:\/\//.test(tab.url||''))throw Error();
 const u=new URL(tab.url);$('site').textContent=u.hostname;
 pattern=u.protocol+'//'+u.hostname+'/*';registration='lofy-'+u.protocol.slice(0,-1)+'-'+u.hostname.replace(/[^a-z0-9.-]/gi,'-');
 await chrome.scripting.executeScript({target:{tabId:tab.id},files:['media.js']});
 await sendTab('enable');
 let found=await sendTab('scan');
 const isWebsite=WEBSITE_RE.test(u.hostname);
 reels=/(^|\.)instagram\.com$/i.test(u.hostname)&&/^\/(?:[\w.]+\/)?reels?(?:\/|$)/i.test(u.pathname);
 $('manual').placeholder=reels?'Paste an Instagram Reel link (optional)':'Paste a TikTok link (optional)';
 feed=reels||/(^|\.)tiktok\.com$/i.test(u.hostname);
 const capturedItems=feed?[]:mapCaptured(await call({type:'captured',tabId:tab.id}));
 items=feed?[found.find(x=>x.live)||{kind:'Video',live:true,title:'Open a video or paste its share link'},...found.filter(x=>!x.live)]:buildGeneralItems(capturedItems,found,tab.title||u.hostname,tab.url,isWebsite);
 $('players').replaceChildren();$('frames').hidden=feed||!await sendTab('frames');
 drawRows();
 if(feed){choose(0);}
 else if(!isWebsite&&capturedItems.length){choose(0);say('Detected '+capturedItems.length+' stream(s). Ready to download.');}
 else{
  const videoIndex=items.findIndex(x=>x.kind==='Video');
  const pageIndex=items.findIndex(x=>x.page);
  choose(isWebsite?(pageIndex>=0?pageIndex:0):videoIndex>=0?videoIndex:!$('frames').hidden?Math.max(0,pageIndex):found.length?Math.min(1,items.length-1):0);
  if(!$('frames').hidden&&videoIndex<0&&!found.some(x=>x.kind==='Audio')){
   waitForPlayer();
   say('No video detected yet. Start playback or scan embedded players.');
  }
 }
 if(feed){$('manual').value='';watch=setInterval(async()=>{try{let x=await sendTab('active');const row=$('items').firstElementChild;let title=x?.title||'Open a video or paste its share link';if(row&&row.title!==title){if(!reels)$('manual').value='';row.title=title;row.lastChild.textContent=title}}catch{}},600);}
 else if(!isWebsite){
  let lastSig=capturedItems.map(x=>x.url).join('\n');
  watch=setInterval(async()=>{
   try{
    const nextCap=mapCaptured(await call({type:'captured',tabId:tab.id}));
    const sig=nextCap.map(x=>x.url).join('\n');
    if(sig===lastSig)return;
    const prevUrl=item?.url;
    lastSig=sig;
    const keepDom=items.filter(x=>!x.captured&&!x.page);
    items=buildGeneralItems(nextCap,keepDom,tab.title||u.hostname,tab.url,false);
    drawRows();
    const keepIdx=prevUrl?items.findIndex(x=>x.url===prevUrl):-1;
    if(keepIdx>=0&&!items[keepIdx].page)choose(keepIdx);
    else if(nextCap.length){choose(0);say('Detected '+nextCap.length+' stream(s). Ready to download.');}
   }catch{}
  },1200);
 }
 $('always').checked=(await chrome.scripting.getRegisteredContentScripts({ids:[registration]})).length>0;
 $('always').disabled=false;
 }catch{say('Open a regular web page, then scan again.')}
}
$('always').onchange=async()=>{
 let on=$('always').checked;
 try{
 if((await chrome.scripting.getRegisteredContentScripts({ids:[registration]})).length)await chrome.scripting.unregisterContentScripts({ids:[registration]});
 if(on)await chrome.scripting.registerContentScripts([{id:registration,js:['media.js'],matches:[pattern],runAt:'document_idle'}]);
 await sendTab(on?'enable':'disable');
 say(on?'Buttons enabled for this site.':'Automatic buttons disabled.');
 }catch{$('always').checked=!on;say('Could not change site access. Check Chrome permissions.')}
};
$('send').onclick=async()=>{
 if(!item){say('Select a media source first.');return}
 $('send').disabled=true;say('Sending…');
 try{const selected=item,mode=kind,option=$('format').value;
 const manual=selected.live?manualLink():null;
 if(manual===false){say(reels?'Paste a valid Instagram Reel link.':'Paste a valid TikTok video or share link.');return;}
 const live=manual?{url:manual}:selected.live?await sendTab(reels?'resolveReel':'active'):selected;
 if(!live?.url){say(reels?'Open a Reel or paste its share link above.':'Open the video or paste its TikTok share link above.');return;}
 const ref=live.referrer||(live.url!==tab.url?tab.url:null);
 const order={url:live.url,kind:mode,option};
 if(ref)order.referrer=ref;
 if(live.headers&&Object.keys(live.headers).length)order.headers=live.headers;
 if((live.captured||live.embedded)&&tab?.title)order.title=tab.title;
 const reply=await call({type:'send',order});if(reply.ok){sentToDesktop=true;bridgeState(true);say('Queued in LofyDownloader. Check the desktop app for progress.')}else{if(!sentToDesktop)bridgeState(false);say(reply.message)}if(reply.ok&&manual)$('manual').value='';}
 catch{say('Run Connect.cmd and reopen this panel.')}
 finally{$('send').disabled=!item}
};
$('refresh').onclick=scan;
chrome.storage.local.get('prefs').then(r=>{prefs=r.prefs||{};return scan()});
call({type:'ping'}).then(r=>{globalThis.lofyTheme?.(r?.appearance);if(!sentToDesktop)bridgeState(!!r?.ok)}).catch(()=>{if(!sentToDesktop)bridgeState(false)});
call({type:'checkUpdate'}).then(r=>{if(r?.updateAvailable&&!$('status').textContent){say('Extension v'+r.updateAvailable+' installed. Load Extension from AppData\\Local\\Programs\\LofyDownload\\Extension for auto-updates.')}}).catch(()=>{});


function drawRows(){
 $('items').replaceChildren();
 items.forEach((x,i)=>{
 const row=document.createElement('button'),tag=document.createElement('span');
 tag.textContent=x.page?'Current page · Web address only':x.live?(reels?'Playing now · Reels':'Playing now · TikTok'):(x.captured?'Stream · ':x.embedded?'Player · ':'')+x.kind+'   ·   '+(x.size||new URL(x.url).hostname);
 row.className='row';row.append(tag,document.createTextNode(x.title));row.title=x.title;row.onclick=()=>choose(i);$('items').append(row);
 });
}
// Runs only in the player document selected in the popup.
function inspectPlayer(){
 const list=[],seen=new Set();let blocked=false,blob=false,videoHeight=0;
 function add(link,kind,size){
  try{
   const u=new URL(link,location.href);
   if(!link||!/^https?:$/.test(u.protocol)||u.username||u.password||seen.has(u.href))return;
   seen.add(u.href);list.push({kind,url:u.href,referrer:location.href,size,title:document.title||location.hostname,embedded:true});
  }catch{}
 }
 if(innerWidth<180||innerHeight<100)return {list,small:true};
 for(const v of document.querySelectorAll('video,audio')){
  const kind=v.tagName==='VIDEO'?'Video':'Audio';
  if(v.mediaKeys){blocked=true;continue}
  if(kind==='Video'&&v.getBoundingClientRect().width<100)continue;
  if(kind==='Video'&&v.videoHeight>videoHeight)videoHeight=v.videoHeight;
  const size=v.videoHeight?v.videoHeight+'p':location.hostname;
  const sources=[v.currentSrc,v.src,...Array.from(v.querySelectorAll('source[src]'),s=>s.src)];
  if(sources.some(s=>s?.startsWith('blob:')))blob=true;
  for(const s of sources)add(s,kind,size);
 }
 if(blocked)return {list:[],blocked:true,blob};
 if(typeof performance!=='undefined'&&performance.getEntriesByType){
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
    candidates.push({url:u.href,score,idx,isM3u8,isMpd});
   }catch{}
  }
  candidates.sort((a,b)=>b.score-a.score||b.idx-a.idx);
  for(const c of candidates.slice(0,12)){
   const label=(videoHeight?videoHeight+'p · ':'')+(c.isM3u8?'HLS':c.isMpd?'DASH':location.hostname);
   add(c.url,'Video',label);
  }
 }
 if(!list.length){
  for(const link of document.querySelectorAll('a[download][href]')){
   if(/\.(mp4|webm|mov|m4v)(?:[?#]|$)/i.test(link.href))add(link.href,'Video',location.hostname);
  }
 }
 return {list,blocked,blob};
}
function resetPlayer(){
 items=items.filter(i=>!i.embedded);drawRows();waitForPlayer();
}
async function findPlayers(){
 resetPlayer();
 try{
  const allowed=await chrome.permissions.request({permissions:['webNavigation']});
  if(!allowed){say('Frame access is needed to list embedded players.');return}
  const frames=await chrome.webNavigation.getAllFrames({tabId:tab.id});
  const skipHost=/(^|\.)(challenges\.cloudflare\.com|doubleclick\.net|googlesyndication\.com|googletagmanager\.com|google\.com|gstatic\.com|recaptcha\.net|hcaptcha\.com|disqus\.com|facebook\.com|platform\.twitter\.com)$/i;
  const groups=new Map();
  for(const f of frames||[]){
   if(!f.frameId||f.errorOccurred||!/^https?:\/\//.test(f.url))continue;
   const u=new URL(f.url);
   if(skipHost.test(u.hostname))continue;
   const origin=u.protocol+'//'+u.hostname+'/*';
   if(!groups.has(origin))groups.set(origin,[]);
   groups.get(origin).push(f);
  }
  $('players').replaceChildren();
  for(const [origin,frames] of groups){
   const b=document.createElement('button');
   b.className='row';b.textContent='Scan · '+new URL(origin).hostname;
   b.onclick=()=>readPlayers(origin,frames);
   $('players').append(b);
  }
  say(groups.size?'Choose the player domain to scan.':'Start playback first, then scan players again.');
 }catch{say('Unable to list players. Reopen the extension and try again.')}
}
async function readPlayers(origin,frames){
 resetPlayer();
 try{
  const granted=await chrome.permissions.contains({origins:[origin]})||await chrome.permissions.request({origins:[origin]});
  if(!granted){say('Player site access was not granted.');return}
  say('Checking player…');
  const results=await Promise.all(frames.map(async f=>{
   try{
    const target=f.documentId?{tabId:tab.id,documentIds:[f.documentId]}:{tabId:tab.id,frameIds:[f.frameId]};
    const [data]=await chrome.scripting.executeScript({target,func:inspectPlayer});
    return {frame:f,data:data.result};
   }catch{return {frame:f,data:null}}
  }));
  const media=results.flatMap(r=>r.data?.list||[]);
  if(!media.length){
   const hasBlocked=results.some(r=>r.data?.blocked);
   const nonSmallFrames=results.filter(r=>r.data&&!r.data.small).map(r=>r.frame);
   if(!hasBlocked&&nonSmallFrames.length){
    const embedItems=[],seenEmbed=new Set();
    for(const f of nonSmallFrames){
     if(seenEmbed.has(f.url))continue;
     seenEmbed.add(f.url);
     const host=new URL(f.url).hostname;
     embedItems.push({kind:'Video',url:f.url,referrer:tab.url,size:'Embed · '+host,title:'Player · '+host,embedded:true});
    }
    if(embedItems.length){
     items=[items[0],...embedItems,...items.slice(1).filter(i=>!i.embedded&&!embedItems.some(x=>x.url===i.url))];
     drawRows();choose(1);$('items').scrollTop=0;$('players').replaceChildren();
     say('No direct stream detected yet. Start playback and rescan, or try sending the embedded player link.');
     return;
    }
   }
   waitForPlayer();
   say(hasBlocked?'Protected video detected. No download available.':
    results.some(r=>r.data?.blob)?'Stream only. No direct file URL is available.':
    results.every(r=>!r.data)?'Player changed or access was denied. Scan players again.':
    'No direct media found here. Start playback and retry.');
   return;
  }
  const unique=[...new Map(media.map(x=>[x.url,x])).values()];
  items=[items[0],...unique,...items.slice(1).filter(i=>!i.embedded&&!unique.some(x=>x.url===i.url))];
  drawRows();choose(1);$('items').scrollTop=0;$('players').replaceChildren();
  say('Found '+unique.length+' media source(s). Choose a format to send.');
 }catch{say('Unable to scan this player. Check site permissions.')}
}
$('frames').onclick=findPlayers;
