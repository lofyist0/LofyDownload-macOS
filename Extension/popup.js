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
let reels=false,feed=false,isWebsite=false,hasFrames=false,watch,tab,pattern,registration,items=[],visibleItems=[],item=null,kind='Video',prefs={};
const say=t=>$('status').textContent=t;
const call=message=>chrome.runtime.sendMessage(message);
const sendTab=type=>chrome.tabs.sendMessage(tab.id,{type});

function itemsForMode(mode){
 if(mode==='Video')return items.filter(x=>x.kind==='Video'||x.page);
 if(mode==='Audio'){
  const native=items.filter(x=>x.kind==='Audio');
  const extractable=items.filter(x=>x.kind==='Video'||x.page);
  return [...native,...extractable];
 }
 if(mode==='Image')return items.filter(x=>x.kind==='Image');
 return [];
}

function updateTabCounts(){
 document.querySelectorAll('nav button').forEach((b,i)=>{
  const m=b.dataset.mode||modes[i];
  const n=itemsForMode(m).length;
  const badge=b.querySelector('.cnt');
  if(badge)badge.textContent=n>0?String(n):'';
 });
}

function waitForPlayer(){
 item=null;
 $('send').disabled=true;
 $('send').textContent='Select a media source';
 $('fallback').hidden=true;
 [...$('items').children].forEach(b=>b.classList.toggle('on',false));
}

function choose(i){
 const next=visibleItems[i];
 if(!next){waitForPlayer();return;}
 $('send').textContent='↓ Send to LofyDownloader';
 item=next;
 $('fallback').hidden=!item.live;
 [...$('items').children].forEach((b,j)=>b.classList.toggle('on',i===j));
 $('send').disabled=false;
 say('');
}

function pickDefaultIndex(mode,list,preferredUrl){
 if(!list.length)return -1;
 if(preferredUrl){
  const idx=list.findIndex(x=>x.url===preferredUrl);
  if(idx>=0)return idx;
 }
 if(mode==='Video'){
  if(feed)return 0;
  if(isWebsite){
   const pageIdx=list.findIndex(x=>x.page);
   return pageIdx>=0?pageIdx:0;
  }
  const capIdx=list.findIndex(x=>x.captured);
  if(capIdx>=0)return capIdx;
  const vidIdx=list.findIndex(x=>x.kind==='Video');
  if(vidIdx>=0)return vidIdx;
  return 0;
 }
 return 0;
}

function setMode(k,opts={}){
 kind=k;
 document.querySelectorAll('nav button').forEach((b,i)=>{
  const m=b.dataset.mode||modes[i];
  b.classList.toggle('on',k===m);
  b.disabled=false;
 });
 $('format').replaceChildren(...options[k].map(x=>new Option(k==='Video'?'MP4   ·   '+(x==='Best'?'Best available':x+'p'):k==='Image'?'Best available image':x,x)));
 if(options[k].includes(prefs[k]))$('format').value=prefs[k];
 $('frames').hidden=k==='Image'||!hasFrames;
 if(k==='Image')$('players').replaceChildren();
 const prevUrl=opts.selectUrl!==undefined?opts.selectUrl:item?.url;
 drawRows();
 const idx=pickDefaultIndex(k,visibleItems,prevUrl);
 if(idx<0){
  waitForPlayer();
 }else if(k==='Video'&&!isWebsite&&!feed&&hasFrames&&!visibleItems.some(x=>x.kind==='Video')){
  waitForPlayer();
  say('No video detected yet. Start playback or scan embedded players.');
 }else{
  choose(idx);
 }
}

document.querySelectorAll('nav button').forEach((b,i)=>b.onclick=()=>setMode(b.dataset.mode||modes[i]));
$('format').onchange=()=>{prefs[kind]=$('format').value;chrome.storage.local.set({prefs})};
let sentToDesktop=false;
function bridgeState(connected){
 $('bridge').textContent=connected?'● Connected':'○ Not verified';
 $('bridge').classList.toggle('live',connected);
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

function buildGeneralItems(capturedList,found,pageTitle,pageUrl,siteFlag){
 const pageItem={page:true,title:pageTitle,url:pageUrl};
 const seen=new Set();
 const dedup=list=>list.filter(x=>{
  if(!x?.url||seen.has(x.url))return false;
  seen.add(x.url);return true;
 });
 if(siteFlag){
  const cap=dedup(capturedList);
  const rest=dedup(found);
  return [pageItem,...cap,...rest];
 }
 const cap=dedup(capturedList);
 seen.add(pageUrl);
 const rest=dedup(found);
 return [...cap,pageItem,...rest];
}

function chooseInitialMode(capturedItems){
 const hasNativeAudio=items.some(x=>x.kind==='Audio');
 const hasVideo=items.some(x=>x.kind==='Video');
 const hasImage=items.some(x=>x.kind==='Image');
 if(feed)return 'Video';
 if(hasNativeAudio&&!hasVideo&&!capturedItems.length)return 'Audio';
 if(!hasVideo&&!hasNativeAudio&&!capturedItems.length&&!isWebsite&&!hasFrames&&hasImage)return 'Image';
 return 'Video';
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
 isWebsite=WEBSITE_RE.test(u.hostname);
 reels=/(^|\.)instagram\.com$/i.test(u.hostname)&&/^\/(?:[\w.]+\/)?reels?(?:\/|$)/i.test(u.pathname);
 $('manual').placeholder=reels?'Paste an Instagram Reel link (optional)':'Paste a TikTok link (optional)';
 feed=reels||/(^|\.)tiktok\.com$/i.test(u.hostname);
 const capturedItems=feed?[]:mapCaptured(await call({type:'captured',tabId:tab.id}));
 items=feed?[found.find(x=>x.live)||{kind:'Video',live:true,title:'Open a video or paste its share link'},...found.filter(x=>!x.live)]:buildGeneralItems(capturedItems,found,tab.title||u.hostname,tab.url,isWebsite);
 $('players').replaceChildren();
 hasFrames=!feed&&await sendTab('frames');
 updateTabCounts();
 const startMode=chooseInitialMode(capturedItems);
 setMode(startMode,{selectUrl:null});
 if(!feed&&!isWebsite&&capturedItems.length&&startMode==='Video'){
  say('Detected '+capturedItems.length+' stream(s). Ready to download.');
 }
 if(feed){
  $('manual').value='';
  watch=setInterval(async()=>{
   try{
    let x=await sendTab('active');
    let title=x?.title||'Open a video or paste its share link';
    const liveItem=items.find(i=>i.live);
    if(liveItem&&liveItem.title!==title){
     if(!reels)$('manual').value='';
     liveItem.title=title;
     const row=kind==='Video'||kind==='Audio'?$('items').querySelector('.row'):null;
     if(row&&visibleItems[0]?.live){
      row.title=title;
      row.lastChild.textContent=title;
     }
    }
   }catch{}
  },600);
 }else if(!isWebsite){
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
    updateTabCounts();
    if(kind==='Image')return;
    drawRows();
    const keepIdx=prevUrl?visibleItems.findIndex(x=>x.url===prevUrl):-1;
    if(keepIdx>=0&&!visibleItems[keepIdx].page)choose(keepIdx);
    else if(nextCap.length){
     const capIdx=visibleItems.findIndex(x=>x.captured);
     if(capIdx>=0){choose(capIdx);say('Detected '+nextCap.length+' stream(s). Ready to download.');}
    }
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
 try{
  const selected=item,mode=kind,option=$('format').value;
  const manual=selected.live?manualLink():null;
  if(manual===false){say(reels?'Paste a valid Instagram Reel link.':'Paste a valid TikTok video or share link.');return;}
  const live=manual?{url:manual}:selected.live?await sendTab(reels?'resolveReel':'active'):selected;
  if(!live?.url){say(reels?'Open a Reel or paste its share link above.':'Open the video or paste its TikTok share link above.');return;}
  const ref=live.referrer||(live.url!==tab.url?tab.url:null);
  const order={url:live.url,kind:mode,option};
  if(ref)order.referrer=ref;
  if(live.headers&&Object.keys(live.headers).length)order.headers=live.headers;
  if((live.captured||live.embedded)&&tab?.title)order.title=tab.title;
  const reply=await call({type:'send',order});
  if(reply.ok){sentToDesktop=true;bridgeState(true);say('Queued in LofyDownloader. Check the desktop app for progress.')}
  else{if(!sentToDesktop)bridgeState(false);say(reply.message)}
  if(reply.ok&&manual)$('manual').value='';
 }
 catch{say('Run Connect.cmd and reopen this panel.')}
 finally{$('send').disabled=!item}
};

$('refresh').onclick=scan;
chrome.storage.local.get('prefs').then(r=>{prefs=r.prefs||{};return scan()});
call({type:'ping'}).then(r=>{globalThis.lofyTheme?.(r?.appearance);if(!sentToDesktop)bridgeState(!!r?.ok)}).catch(()=>{if(!sentToDesktop)bridgeState(false)});
call({type:'checkUpdate'}).then(r=>{if(r?.updateAvailable&&!$('status').textContent){say('Extension v'+r.updateAvailable+' installed. Load Extension from AppData\\Local\\Programs\\LofyDownload\\Extension for auto-updates.')}}).catch(()=>{});

function rowLabel(x){
 let host='';
 try{host=x.url?new URL(x.url).hostname:'';}catch{}
 if(kind==='Audio'){
  if(x.page)return 'Current page · Extract audio';
  if(x.live)return (reels?'Playing now · Reels':'Playing now · TikTok')+' · Extract audio';
  if(x.kind==='Audio')return (x.captured?'Stream · ':x.embedded?'Player · ':'')+'Audio   ·   '+(x.size||host);
  return 'Extract audio   ·   '+(x.size||host);
 }
 if(x.page)return 'Current page · Web address only';
 if(x.live)return reels?'Playing now · Reels':'Playing now · TikTok';
 return (x.captured?'Stream · ':x.embedded?'Player · ':'')+x.kind+'   ·   '+(x.size||host);
}

function drawRows(){
 visibleItems=itemsForMode(kind);
 $('items').replaceChildren();
 if(!visibleItems.length){
  const empty=document.createElement('div');
  empty.className='empty';
  empty.textContent=kind==='Video'?'No videos detected on this page.':kind==='Audio'?'No audio sources detected on this page.':'No images detected on this page.';
  $('items').append(empty);
  return;
 }
 visibleItems.forEach((x,i)=>{
  const row=document.createElement('button'),tag=document.createElement('span');
  tag.textContent=rowLabel(x);
  row.className=kind==='Image'?'row img-row':'row';
  if(kind==='Image'&&x.url){
   const thumb=document.createElement('img');
   thumb.className='thumb';
   thumb.src=x.url;
   thumb.loading='lazy';
   thumb.alt='';
   thumb.onerror=()=>thumb.remove();
   const meta=document.createElement('div');
   meta.className='meta';
   meta.append(tag,document.createTextNode(x.title));
   row.append(thumb,meta);
  }else{
   row.append(tag,document.createTextNode(x.title));
  }
  row.title=x.title;
  row.onclick=()=>choose(i);
  $('items').append(row);
 });
}

// Runs only in the player document selected in the popup.
function inspectPlayer(){
 const list=[],seen=new Set();let blocked=false,blob=false,videoHeight=0;
 function add(link,k,size){
  try{
   const u=new URL(link,location.href);
   if(!link||!/^https?:$/.test(u.protocol)||u.username||u.password||seen.has(u.href))return;
   seen.add(u.href);list.push({kind:k,url:u.href,referrer:location.href,size,title:document.title||location.hostname,embedded:true});
  }catch{}
 }
 if(innerWidth<180||innerHeight<100)return {list,small:true};
 for(const v of document.querySelectorAll('video,audio')){
  const k=v.tagName==='VIDEO'?'Video':'Audio';
  if(v.mediaKeys){blocked=true;continue}
  if(k==='Video'&&v.getBoundingClientRect().width<100)continue;
  if(k==='Video'&&v.videoHeight>videoHeight)videoHeight=v.videoHeight;
  const size=v.videoHeight?v.videoHeight+'p':location.hostname;
  const sources=[v.currentSrc,v.src,...Array.from(v.querySelectorAll('source[src]'),s=>s.src)];
  if(sources.some(s=>s?.startsWith('blob:')))blob=true;
  for(const s of sources)add(s,k,size);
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
 items=items.filter(i=>!i.embedded);
 updateTabCounts();
 drawRows();
 waitForPlayer();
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
     updateTabCounts();
     setMode('Video',{selectUrl:embedItems[0].url});
     $('items').scrollTop=0;$('players').replaceChildren();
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
  updateTabCounts();
  const nextMode=unique.every(x=>x.kind==='Audio')?'Audio':'Video';
  setMode(nextMode,{selectUrl:unique[0].url});
  $('items').scrollTop=0;$('players').replaceChildren();
  say('Found '+unique.length+' media source(s). Choose a format to send.');
 }catch{say('Unable to scan this player. Check site permissions.')}
}
$('frames').onclick=findPlayers;
