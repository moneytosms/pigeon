import test from 'node:test'
import assert from 'node:assert/strict'
import { randomBytes } from 'node:crypto'
import { request } from 'node:http'
import { createLiveServer } from './live-server.mjs'

const random = () => randomBytes(32).toString('base64url')
const pending = {after:0}
async function fixture(t) {
  let clock = 1_900_000_000_000, elapsed = 0
  const server = createLiveServer({now:()=>clock, monotonic:()=>elapsed})
  await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve))
  t.after(()=>new Promise(resolve=>{server.close(resolve);server.closeAllConnections()}))
  const origin = 'http://127.0.0.1:' + server.address().port
  async function call(name, input, auth, expected=200, headers={}) {
    const body = typeof input === 'string' ? input : JSON.stringify(input)
    const res = await new Promise((resolve,reject)=>{
      const req = request(origin+'/api/'+name,{method:'POST',headers:{
        origin,'content-type':'application/json','content-length':Buffer.byteLength(body),
        ...(auth ? {authorization:'Bearer '+auth.token}:{}),...headers,
      }},resolve)
      req.on('error',reject)
      req.end(body)
    })
    assert.equal(res.statusCode,expected,name)
    assert.equal(res.headers['cache-control'],'no-store')
    assert.equal(res.headers['access-control-allow-origin'],undefined)
    let text=''
    for await (const chunk of res) text+=chunk
    const value=JSON.parse(text)
    if (expected!==200) assert.deepEqual(Object.keys(value),['error'])
    return value
  }
  const create = (mode='server')=>call('create',{mode,key:random()})
  const join = ({room,invite},status)=>call('join',{room,invite,key:random()},null,status)
  const next = async owner => ({room:owner.room,...await call('invite',{},owner)})
  const approve = (owner,guest)=>call('approve',{member:guest.member},owner)
  return {origin,call,create,join,next,approve,advance:ms=>{clock+=ms},tick:ms=>{elapsed+=ms}}
}

test('strict same-origin, exact shape, no secret paths, cookie or plaintext fallback', async t=>{
  const {call,create,origin} = await fixture(t)
  const owner = await create()
  for (const headers of [{origin:''},{origin:'null'},{origin:'http://localhost'},{host:'example.invalid'},
    {'sec-fetch-site':'cross-site'},{cookie:'ambient=1'}]) {
    await call('poll',pending,owner,403,headers)
  }
  await call('poll',pending,owner,400,{'content-type':'text/plain'})
  await call('poll',pending,null,403)
  await call('poll','{"after":1,"after":0}',owner,400)
  await call('poll',{after:0,token:owner.token},owner,400)
  await call('poll',{after:-1},owner,400)
  await call('send',{to:random(),box:'hello world from a peer'},owner,400)
  await call('send',{to:random(),box:'A'.repeat(65537)},owner,400)
  await call('poll?token=x',pending,owner,400)
  for (const path of ['/SPEC.md','/assets/file.map','/assets/%2e%2e%2Findex.html','/api/poll','/?invite=test']) {
    const res = await fetch(origin+path)
    assert.equal(res.status,400)
    await res.text()
  }
})

test('one-use rotation, pending privacy, approval and immediate recipient revocation',async t=>{
  const {call,create,join,next,approve} = await fixture(t)
  const owner = await create()
  const first = await next(owner)
  await join(owner,403)
  const a = await join(first)
  await join(first,403)
  const b = await join(await next(owner))
  assert.equal((await call('poll',pending,owner)).members.length,3)
  assert.deepEqual((await call('poll',pending,a)).members.map(m=>m.member),[owner.member,a.member])
  await call('approve',{member:a.member},b,403)
  await call('send',{to:owner.member,box:random()},a,403)
  await approve(owner,a)
  await call('send',{to:b.member,box:random()},a,403)
  await approve(owner,b)
  const box=random()
  await call('send',{to:b.member,box},a)
  assert.deepEqual((await call('poll',pending,b)).messages,[{seq:1,from:a.member,to:b.member,box}])
  assert.deepEqual((await call('poll',pending,owner)).messages,[])
  const other = await create()
  await call('send',{to:other.member,box},a,403)
  await call('remove',{member:a.member},owner)
  assert.deepEqual((await call('poll',pending,b)).messages,[])
  await call('poll',pending,a,403)
  await call('close',{},owner)
  await call('poll',pending,b,403)
})

test('host has exactly one guest; expiry cannot be revived after a clock rollback',async t=>{
  const {call,create,join,next,approve,tick,advance}=await fixture(t)
  const owner=await create('host')
  const a=await join(owner)
  await approve(owner,a)
  await join(await next(owner),409)
  tick(29_000)
  await call('poll',pending,owner)
  advance(-60_000)
  tick(30_000)
  await call('poll',pending,owner,403)
  await call('poll',pending,a,403)
})

test('approved peers continue without server owner; no new admission until return',async t=>{
  const {call,create,join,next,approve,advance}=await fixture(t)
  const owner=await create()
  const a=await join(owner), b=await join(await next(owner))
  await approve(owner,a)
  await approve(owner,b)
  const stale=await next(owner)
  advance(30_000)
  await join(stale,403)
  assert.deepEqual((await call('poll',pending,b)).members.map(m=>m.member),[a.member,b.member])
  await call('send',{to:owner.member,box:random()},a,403)
  await call('send',{to:a.member,box:random()},owner,403)
  await call('send',{to:b.member,box:random()},a)
  assert.equal((await call('poll',pending,b)).messages.length,1)
  await call('poll',pending,owner)
  await call('leave',{},owner)
  await call('poll',pending,owner,403)
  await call('send',{to:a.member,box:random()},b)
  assert.equal((await call('poll',pending,a)).messages.length,1)
  advance(1_800_000)
  await call('poll',pending,a,403)
  await call('poll',pending,owner,403)
})

test('bounded rolling mailbox, per-sender rate and cursor; expired invite rejected',async t=>{
  const {call,create,join,next,approve,advance}=await fixture(t)
  const owner=await create()
  const guest=await join(owner)
  await approve(owner,guest)
  const stale=await next(owner)
  for (let i=0;i<64;i++) await call('send',{to:guest.member,box:random()},owner)
  await call('send',{to:guest.member,box:random()},owner,429)
  advance(1000)
  await call('send',{to:guest.member,box:random()},owner)
  const page=(await call('poll',pending,guest)).messages
  assert.equal(page.length,16)
  assert.equal(page[0].seq,2)
  assert.equal((await call('poll',{after:17},guest)).messages[0].seq,18)
  for (let i=0;i<6;i++) {advance(20_000);await call('poll',pending,owner)}
  await join(stale,403)
  await call('poll',pending,guest,403)
})

test('local modes outlive 30 minutes, then relinquish idle slots and credentials',async t=>{
  const {create,join,approve,call,tick}=await fixture(t)
  for (const mode of ['host','server']) {
    const owner=await create(mode), guest=await join(owner)
    await approve(owner,guest)
    for(let i=0;i<100;i++) {
      tick(20_000)
      assert.equal((await call('poll',pending,owner)).expires,0)
      await call('poll',pending,guest)
    }
    await call('send',{to:owner.member,box:random()},guest)
    assert.equal((await call('poll',pending,owner)).messages.length,1)
    tick(120_000)
    await call('poll',pending,owner,403)
    await call('poll',pending,guest,403)
  }
})
