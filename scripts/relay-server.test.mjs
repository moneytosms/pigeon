import test from 'node:test'
import assert from 'node:assert/strict'
import { randomBytes } from 'node:crypto'
import { createRelayServer } from './relay-server.mjs'
import { createLiveServer } from './live-server.mjs'

const appOrigin = 'https://app.example'
const opaque = (size=32) => randomBytes(size).toString('base64url')
async function fixture(t,local=false) {
  let clock = 1_900_000_000_000, elapsed = 0
  const server = (local ? createLiveServer : createRelayServer)({
    appOrigin, now:()=>clock, monotonic:()=>elapsed,
  })
  await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve))
  t.after(()=>new Promise(resolve=>{server.close(resolve);server.closeAllConnections()}))
  const address = 'http://127.0.0.1:' + server.address().port
  const origin = local ? address : appOrigin
  async function api(op,body,peer,status=200,headers={}) {
    const response = await fetch(address+'/api/'+op,{
      method:'POST',headers:{origin,'Content-Type':'application/json',
        ...(peer ? {Authorization:'Bearer '+peer.token} : {}),...headers},
      body:typeof body === 'string' ? body : JSON.stringify(body),
    })
    assert.equal(response.status,status,op)
    assert.equal(response.headers.get('cache-control'),'no-store')
    assert.equal(response.headers.get('access-control-allow-credentials'),null)
    assert.equal(response.headers.get('set-cookie'),null)
    if (status === 200) assert.equal(response.headers.get('access-control-allow-origin'),local ? null : appOrigin)
    const data = await response.json()
    if (status !== 200) assert.deepEqual(Object.keys(data),['error'])
    return data
  }
  const create = () => api('create',{mode:'relay',key:opaque()})
  const join = ({room,invite},status) => api('join',{room,invite,key:opaque()},null,status)
  const invite = async owner => ({room:owner.room,...await api('invite',{},owner)})
  const approve = (owner,guest) => api('approve',{member:guest.member},owner)
  const poll = (peer,after=0,status) => api('poll',{after},peer,status)
  const send = (peer,to,status,box=opaque()) => api('send',{to:to.member,box},peer,status)
  return {api,address,create,invite,join,approve,poll,send,tick:ms=>{elapsed+=ms},adjust:ms=>{clock+=ms}}
}

test('one canonical application origin only; no fallback to legacy room modes',async t=>{
  for (const origin of [null,undefined,'*','null','https://app.example/','https://app.example/x',
    'https://user@app.example','https://app.example?q=1','https://app.example#invite',
    'http://app.example','http://localhost:4317','http://127.0.0.1:0','file:///x','data:text/plain,hi']) {
    assert.throws(()=>createRelayServer({appOrigin:origin}))
  }
  const {api} = await fixture(t)
  for (const mode of ['host','server']) await api('create',{mode,key:opaque()},null,400)
  const local = await fixture(t,true)
  await local.api('create',{mode:'relay',key:opaque()},null,400)
})

test('relay is API-only; exact CORS preflight, no redirects, cookies, or wildcard',async t=>{
  const {address} = await fixture(t)
  const preflight = {origin:appOrigin,'access-control-request-method':'POST',
    'access-control-request-headers':'Content-Type, Authorization'}
  const request = (method,path,headers) => fetch(address+path,{method,headers,redirect:'error',
    ...(method === 'POST' ? {body:JSON.stringify({mode:'relay',key:opaque()})} : {})})
  const allowed = await request('OPTIONS','/api/poll',preflight)
  assert.equal(allowed.status,204)
  assert.equal(allowed.headers.get('access-control-allow-origin'),appOrigin)
  assert.equal(allowed.headers.get('access-control-allow-methods'),'POST')
  assert.equal(allowed.headers.get('access-control-allow-headers'),'Authorization, Content-Type')
  assert.equal(allowed.headers.get('access-control-allow-credentials'),null)
  assert.equal(allowed.headers.get('vary'),'Origin')
  for (const change of [{origin:'null'},{origin:'https://app.example.invalid'},
    {'access-control-request-method':'GET'},{'access-control-request-headers':'X-Custom, Content-Type'},
    {cookie:'ambient=1'},{authorization:'Bearer '+opaque()}]) {
    const denied = await request('OPTIONS','/api/poll',{...preflight,...change})
    assert.equal(denied.status,403)
    assert.equal(denied.headers.get('access-control-allow-origin'),null)
    await denied.text()
  }
  for (const headers of [{},{origin:'null'},{origin:'https://other.example'},
    {origin:appOrigin,cookie:'ambient=1'},{'x-forwarded-origin':appOrigin}]) {
    const denied = await request('POST','/api/create',{'content-type':'application/json',...headers})
    assert.equal(denied.status,403)
    assert.equal(denied.headers.get('access-control-allow-origin'),null)
    await denied.text()
  }
  for (const path of ['/','/index.html','/pigeon.svg','/api/create','/api/poll?token=secret']) {
    const denied = await request('GET',path,{origin:appOrigin})
    assert.equal(denied.status,400)
    assert.equal(denied.headers.get('access-control-allow-origin'),null)
    assert.deepEqual(await denied.json(),{error:'invalid'})
  }
})

test('single use joins; only host approves and routes; guests cannot see peers or contact one another',async t=>{
  const {api,create,join,invite,approve,poll,send} = await fixture(t)
  const owner = await create()
  const a = await join(owner)
  assert.equal(a.mode,'relay')
  await join(owner,403)
  const b = await join(await invite(owner))
  await send(a,owner,403)
  await send(owner,a,403)
  await api('approve',{member:b.member},a,403)
  await approve(owner,a)
  await approve(owner,b)
  assert.equal((await poll(owner)).members.length,3)
  assert.deepEqual((await poll(a)).members.map(m=>m.member),[owner.member,a.member])
  await send(a,b,403)
  await send(b,a,403)
  await send(a,await create(),403)
  await api('close',{},a,403)
  await api('remove',{member:b.member},a,403)
  await api('invite',{},a,403)
  await api('send',{to:owner.member,box:'message in clear'},a,400)
  await api('send',{to:owner.member,box:opaque(49153)},a,400)
  await send(a,owner)
  await send(owner,b)
  assert.equal((await poll(owner)).messages.length,1)
  await api('remove',{member:a.member},owner)
  assert.deepEqual((await poll(owner)).messages,[])
  await poll(a,0,403)
  assert.equal((await poll(b)).messages.length,1)
})

test('owner close, explicit leave or lost lease end the whole room, including outstanding invites',async t=>{
  const {api,create,join,invite,approve,poll,tick,adjust,send} = await fixture(t)
  for (const action of ['close','leave','timeout']) {
    const owner = await create(), guest = await join(owner)
    await approve(owner,guest)
    await send(owner,guest)
    const unused = await invite(owner)
    if (action === 'timeout') {
      tick(29_999)
      await poll(owner)
      adjust(-60_000)
      tick(29_999)
      await poll(guest)
      tick(1)
    } else await api(action,{},owner)
    await poll(guest,0,403)
    await poll(owner,0,403)
    await join(unused,403)
    await send(guest,owner,403)
  }
})

test('poll cursor only acknowledges previously offered packets; full queues apply backpressure',async t=>{
  const {create,join,approve,poll,send,tick} = await fixture(t)
  for (const [count,size] of [[64,32],[16,49152]]) {
    const owner = await create(), guest = await join(owner)
    await approve(owner,guest)
    const box = opaque(size)
    for (let i=0;i<count;i++) await send(owner,guest,200,box)
    tick(1000)
    await send(owner,guest,409)
    await poll(guest,1,400)
    const page = await poll(guest)
    assert.equal(page.messages.length,16)
    assert.equal(page.messages[0].seq,1)
    assert.equal(page.messages[0].box,box)
    assert.deepEqual((await poll(guest)).messages,page.messages)
    await poll(guest,17,400)
    await poll(guest,16)
    await send(owner,guest)
    assert.ok((await poll(guest)).messages.every(m=>m.seq > 16))
  }
})

test('nine guests and one host: repeated fan-out, reconnect, cursor cleanup and lease end',async t=>{
  const {create,join,invite,approve,poll,send,tick} = await fixture(t)
  const owner = await create()
  const guests = []
  for (let i=0;i<9;i++) {
    const guest = await join(i ? await invite(owner) : owner)
    await approve(owner,guest)
    guests.push(guest)
  }
  await join(await invite(owner),409)
  const cursors = new Map()
  async function receive(peer,expected) {
    const {messages} = await poll(peer,cursors.get(peer))
    assert.deepEqual(messages.map(m=>m.box).sort(),expected.sort())
    const cursor = messages.at(-1).seq
    cursors.set(peer,cursor)
    assert.deepEqual((await poll(peer,cursor)).messages,[])
    assert.deepEqual((await poll(peer,0)).messages,[])
  }
  for (let round=0;round<10;round++) {
    tick(1000)
    const requests = guests.map(()=>opaque())
    const replies = guests.map(()=>opaque())
    await Promise.all(guests.map((guest,i)=>send(guest,owner,200,requests[i])))
    await receive(owner,requests)
    await Promise.all(guests.map((guest,i)=>send(owner,guest,200,replies[i])))
    await Promise.all(guests.map((guest,i)=>receive(guest,[replies[i]])))
  }
  tick(29_999)
  const held = opaque()
  await send(guests[0],owner,200,held)
  await receive(owner,[held])
  tick(29_999)
  // Failed cursor validation must not refresh the owner's lease.
  await poll(owner,cursors.get(owner)+1,400)
  tick(1)
  await Promise.all([owner,...guests].map(peer=>poll(peer,0,403)))
})

test('renewed host room survives the old cutoff; stale invitations and disconnected hosts do not',async t=>{
  const {create,join,invite,approve,poll,tick,send,api} = await fixture(t)
  const host = await create(), guest = await join(host)
  assert.equal(host.expires,0)
  assert.equal(guest.expires,0)
  await approve(host,guest)
  const oldCode = await invite(host)
  // Two hours of valid authenticated polls, no wall-clock sleeps.
  for (let i=1;i<=360;i++) {
    tick(20_000)
    assert.equal((await poll(host)).expires,0)
    assert.equal((await poll(guest)).members.length,2)
    if (i===6) await join(oldCode,403)
  }
  const late = await join(await invite(host))
  await approve(host,late)
  await send(late,host)
  assert.equal((await poll(host)).messages[0].from,late.member)
  await send(host,guest)
  assert.equal((await poll(guest)).messages[0].from,host.member)
  tick(29_999)
  await poll(guest)
  tick(1)
  await poll(host,0,403)
  await poll(guest,0,403)
  await api('invite',{},host,403)
})
