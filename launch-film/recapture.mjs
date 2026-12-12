// Optional recapture in a checkout; included PNGs suffice for rendering.
import { chromium } from 'playwright-core'
import { createRelayServer } from '../scripts/relay-server.mjs'
import { createServer } from 'node:http'
import { readFile } from 'node:fs/promises'
import { once } from 'node:events'
import { fileURLToPath } from 'node:url'
const origin='http://127.0.0.1:4427';
const assets=fileURLToPath(new URL('./assets/',import.meta.url));
const app=createServer(async (req,res)=>{
 const url=req.url==='/'?'/index.html':req.url;
 if(!/^\/(?:assets\/)?[A-Za-z0-9.-]+\.(?:html|css|js|svg)$/.test(url)){res.writeHead(404).end();return}
 try {res.writeHead(200,{'content-type':{js:'text/javascript',css:'text/css',svg:'image/svg+xml',html:'text/html'}[url.split('.').pop()]}).end(await readFile('apps/desktop/dist-relay'+url))} catch {res.end()}
});
const relay=createRelayServer({appOrigin:origin});
for(const [s,port] of [[app,4427],[relay,4428]]){s.listen(port,'127.0.0.1'); await once(s,'listening')}
const browser=await chromium.launch({executablePath:process.env.CHROMIUM,headless:true});
try {
 const host=await browser.newPage({viewport:{width:700,height:700},deviceScaleFactor:2,reducedMotion:'reduce'}),
 guest=await browser.newPage({viewport:{width:600,height:720},deviceScaleFactor:2,reducedMotion:'reduce'});
 const btn=(p,name)=>p.getByRole('button',{name,exact:true}), field=(p,name)=>p.getByLabel(name,{exact:true});
 async function snap(p,id){
   await p.screenshot({path:assets+id+'.png',animations:'disabled',mask:id==='verify'?[p.locator('input')]:[],maskColor:'#bfc9f7'});
 }
 for(const p of [host,guest]){p.setDefaultTimeout(8500);await p.goto(origin);await btn(p,'Create a room').waitFor()}
 await snap(host,'start'); await btn(host,'Create a room').click(); await btn(host,'Reveal invite').waitFor({state:'attached'});if(await host.locator('details:not([open]) summary').isVisible())await host.locator('summary').click();await btn(host,'Reveal invite').click();
 const code=await field(host,'Invite code').inputValue(); const ownerPin=await field(host,'Your pin').inputValue();
 await btn(guest,'Join a room').click(); await field(guest,'Invite code').fill(code);await btn(guest,'Request to join').click();
 const guestPin=await field(guest,'Your pin').inputValue();
 await field(guest,'Host pin').fill(ownerPin);await btn(guest,'Verify host').click();
 await field(host,'Guest pin').fill(guestPin);await snap(host,'verify'); await btn(host,'Approve guest').click();
 const draft=p=>field(p,'Message #general');await draft(guest).waitFor();
 const lines=['Can I merge the login fix?', 'One red test. Give me a sec.', 'The empty email case?', 'That was it. All green!', 'Merging now.'];
 for(let i=0;i<lines.length;i++){const a=i%2===0?host:guest, b=a===host?guest:host; await draft(a).fill(lines[i]);await draft(a).press('Enter');await b.getByRole('log').getByText(lines[i],{exact:true}).waitFor()}
 await host.setViewportSize({width:700,height:861});await host.waitForTimeout(100); await snap(host,'chat');await host.setViewportSize({width:700,height:700});await btn(host,'End room').click();await snap(host,'end');await btn(host,'End room for everyone').click(); await btn(guest,'Start over').waitFor();
} finally {await browser.close();for(const s of [app,relay]){s.close();s.closeAllConnections()}}
