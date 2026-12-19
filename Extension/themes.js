(()=>{
const palettes=[
"080F1D 111F34 72D9FF 1551BF 007DA7",
"190E10 2C181A FFB34F B82228 B94B08",
"120F21 231B36 D9AEFF 6841B2 9951B7",
"180E1A 30192A FFD177 AD176C 9F5A10",
"1C1019 321D2D FFA7CB BB3269 973E87",
"081719 102A2E 8AEDE7 126574 008076",
"16130D 2A251C FAD189 765030 996414",
"08170F 13291D 93F6AE 176C40 267C54",
"0F1020 1B1E36 B4C4FF 4146A4 6762C0",
"101015 1B1A22 C5A9FF 7243EB 9149D7"].map(x=>x.split(' '));
const body=document.body,style=body.style;
let current=0,received=false;
function position(){
 const width=body.clientWidth,height=body.offsetHeight;
 const edge=Math.ceil(Math.max(width,height)*1.035);
 style.setProperty('--sheet-size',edge*3+'px');
 style.setProperty('--sheet-x',Math.round((width-edge)/2-(current%3)*edge)+'px');
 style.setProperty('--sheet-y',Math.round((height-edge)/2-Math.floor(current/3)*edge)+'px');
}
function paint([i,a]){
 current=i;
 ['base','panel','accent','from','to'].forEach((k,n)=>style.setProperty('--'+k,'#'+palettes[n<2||a===-1?i:a][n]));
 style.setProperty('--art',i===9?'none':'url("portraits.png")');
 position();
}
function valid(x){return Array.isArray(x)&&Number.isInteger(x[0])&&x[0]>=0&&x[0]<=9&&Number.isInteger(x[1])&&x[1]>=-1&&x[1]<=9}
globalThis.lofyTheme=x=>{
 if(!valid(x))return;
 received=true;paint(x);
 chrome.storage.local.set({desktopTheme:x}).catch(()=>{});
};
paint([0,-1]);
new ResizeObserver(position).observe(body);
chrome.storage.local.get(['desktopTheme','appearance']).then(({desktopTheme,appearance})=>{
 if(received)return;
 const previous=Array.isArray(appearance)?[appearance[0],appearance[1]-1]:null;
 if(valid(desktopTheme))paint(desktopTheme);else if(valid(previous))paint(previous);
});
})();
