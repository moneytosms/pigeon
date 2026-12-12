// Disposable browser coordination only. No external listener, provider,
// filesystem RPC, plaintext routes, key escrow, durable ACK or access log.
import { createHash, randomBytes } from 'node:crypto'
import { createServer } from 'node:http'
import { lstatSync, readFileSync } from 'node:fs'
import { extname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const LOOPBACK = '127.0.0.1'
const ROOT = fileURLToPath(new URL('../apps/desktop/dist-live', import.meta.url))
const LEASE = 30_000
const MAX_INPUT = 70_000
const routes = {
  create: ['mode','key'], join: ['room','invite','key'], poll: ['after'],
  invite: [], approve: ['member'], remove: ['member'], send: ['to','box'],
  leave: [], close: [],
}
const errors = {invalid:400, denied:403, expired:410, full:409, limited:429}
function requireThat(value, reason = 'invalid') {
  if (!value) throw new Error(reason)
}
const id = () => randomBytes(32).toString('base64url')
const digest = value => createHash('sha256').update(value).digest('hex')
const identifier = s => typeof s === 'string' && /^[A-Za-z0-9_-]{43}$/.test(s)
const opaque = (s, limit) => typeof s === 'string' && s.length >= 16 &&
  s.length <= limit && /^[A-Za-z0-9_-]+$/.test(s) &&
  Buffer.from(s,'base64url').toString('base64url') === s

function bucket(cap, perSecond) {
  let remaining = cap, last = 0
  return now => {
    remaining = Math.min(cap, remaining + Math.max(0, now - last) * perSecond / 1000)
    last = now
    requireThat(remaining >= 1, 'limited')
    remaining--
  }
}

function coordinator(relay) {
  const rooms = new Map()
  const tokens = new Map()
  const enter = bucket(50, 5)
  function remove(room, member) {
    tokens.delete(member.digest)
    room.members.delete(member.member)
    for (const recipient of room.members.values()) {
      recipient.mail = recipient.mail.filter(m => m.from !== member.member)
    }
  }
  function close(room) {
    for (const m of room.members.values()) tokens.delete(m.digest)
    rooms.delete(room.room)
  }
  function detach(r) {
    r.lease = 0
    r.invite = null
    r.members.get(r.owner).mail = []
    for (const m of r.members.values()) {
      if (m.status === 'pending') remove(r,m)
    }
  }
  function sweep(now) {
    for (const r of rooms.values()) {
      if (r.mode !== 'server' && now >= r.lease) {
        close(r)
        continue
      }
      if (r.lease && now >= r.lease) detach(r)
      for (const m of r.members.values()) {
        if (m.member !== r.owner && now >= m.until) remove(r,m)
      }
      // A detached server room only exists while approved guests are live.
      if (!r.lease && r.members.size === 1) close(r)
    }
  }
  function add(r, key, status, now) {
    requireThat(r.admissions < 128 && r.members.size < (r.mode === 'host' ? 2 : 10), 'full')
    requireThat(![...r.members.values()].some(m => m.key === key), 'denied')
    const token = id(), member = id()
    const m = {member, key:Buffer.from(key,"ascii").toString("ascii"), status, digest:digest(token), mail:[], until:now + 120_000,
      read:bucket(16,5), write:bucket(64,16), control:bucket(32,4)}
    r.admissions++
    r.members.set(member,m)
    tokens.set(m.digest,{r,m})
    return {room:r.room, member, token, expires:r.expires}
  }
  function issue(r,now) {
    r.inviteUntil = now + 120_000
    const invite = id()
    r.invite = digest(invite)
    return invite
  }
  function request(op, body, token, now) {
    sweep(now)
    if (op === 'create' || op === 'join') {
      enter(now)
      requireThat(!token && opaque(body.key,4096))
      if (op === 'create') {
        requireThat(relay ? body.mode === 'relay' : ['host','server'].includes(body.mode))
        requireThat(rooms.size < 8,'full')
        const r = {room:id(),mode:body.mode,members:new Map(),seq:0,admissions:0,
          expires:0,lease:now + LEASE}
        const owner = add(r,body.key,'approved',now)
        r.owner = owner.member
        rooms.set(r.room,r)
        return {...owner,invite:issue(r,now)}
      }
      requireThat(identifier(body.room) && identifier(body.invite))
      const r = rooms.get(body.room)
      requireThat(r && now < r.inviteUntil && r.invite === digest(body.invite) && now < r.lease, 'denied')
      const guest = add(r,body.key,'pending',now)
      r.invite = null
      return {...guest,owner:r.owner,ownerKey:r.members.get(r.owner).key,mode:r.mode}
    }
    const auth = tokens.get(digest(token))
    requireThat(auth,'denied')
    const {r,m} = auth
    const owner = r.owner === m.member
    if (op === 'poll') {
      m.read(now)
      requireThat(Number.isSafeInteger(body.after) && body.after >= 0)
      // The authenticated reader advances the relay cursor. No archive after
      // the next poll acknowledges these packets, even while the room is active.
      if (relay) {
        requireThat(body.after <= (m.offered ?? 0))
        m.mail = m.mail.filter(x => x.seq > body.after)
      }
      if (owner) r.lease = now + LEASE
      else if (m.status === 'approved') m.until = now + 120_000
      const members = [...r.members.values()]
        .filter(x => x.member !== r.owner || r.lease > now)
        .filter(x => owner || x === m || x.member === r.owner ||
          (!relay && m.status === 'approved' && x.status === 'approved'))
        .map(({member,key,status}) => ({member,key,status}))
      const messages = m.mail.filter(x => x.seq > body.after).slice(0,16)
      if (relay && messages.length) m.offered = messages.at(-1).seq
      return {mode:r.mode,owner:r.owner,expires:r.expires,status:m.status,members,messages}
    }
    if (op === 'send') {
      m.write(now)
      requireThat(!owner || r.lease > now,'denied')
      requireThat(identifier(body.to) && opaque(body.box,65536))
      const to = r.members.get(body.to)
      requireThat(!relay || owner || body.to === r.owner,'denied')
      requireThat(m.status === 'approved' && to?.status === 'approved' && to !== m,'denied')
      requireThat(to.member !== r.owner || r.lease > now,'denied')
      // Only the local preview may drop the oldest packet. On the relay,
      // return backpressure rather than evicting an unread packet.
      // Up to 8 rooms x 10 members, bounded independently of box count.
      // Heartbeats are packets too. Do not exhaust a healthy live room after
      // a few hours; rate limits and bounded recipient queues still apply.
      requireThat(r.seq < Number.MAX_SAFE_INTEGER,'full')
      let size = to.mail.reduce((n,p)=>n+p.box.length,body.box.length)
      if (relay) requireThat(size <= 1_048_576 && to.mail.length < 64,'full')
      while (size > 1_048_576) size -= to.mail.shift().box.length
      // Only opaque packets, scoped to the authenticated sender. Endpoints
      // must authenticate, decrypt and deduplicate before displaying anything.
      const seq = ++r.seq
      to.mail.push({seq,from:m.member,to:to.member,box:Buffer.from(body.box,"ascii").toString("ascii")})
      if (to.mail.length > 64) to.mail.shift()
      return {seq}
    }
    m.control(now)
    if (op === 'leave') {
      if (!owner) remove(r,m)
      else if (r.mode !== 'server') close(r)
      else {
        detach(r)
        tokens.delete(m.digest) // Explicit departure cannot be undone by a late poll.
      }
      return {ok:true}
    }
    requireThat(owner,'denied')
    if (op === 'close') close(r)
    else if (op === 'invite') {
      requireThat(r.lease > now,'denied')
      return {invite:issue(r,now)}
    } else {
      const target = r.members.get(body.member)
      requireThat(target && target !== m,'denied')
      if (op === 'remove') remove(r,target)
      else {
        requireThat(op === 'approve' && target.status === 'pending','denied')
        target.status = 'approved'
        target.until = now + 120_000
      }
    }
    return {ok:true}
  }
  return {request,sweep,clear:()=>{rooms.clear(); tokens.clear()}}
}

const types = {'.html':'text/html; charset=utf-8','.js':'text/javascript; charset=utf-8',
  '.css':'text/css; charset=utf-8','.woff2':'font/woff2','.svg':'image/svg+xml','.png':'image/png'}
function serveAsset(req,res) {
  const index = req.url === '/' || req.url === '/index.html'
  const icon = req.url === '/pigeon.svg'
  requireThat(index || icon || /^\/assets\/[a-zA-Z0-9_-][a-zA-Z0-9._-]{0,149}\.(?:js|css|woff2|svg|png)$/.test(req.url))
  const path = join(ROOT,index ? 'index.html' : req.url.slice(1))
  requireThat(lstatSync(ROOT).isDirectory() && (index || icon || lstatSync(join(ROOT,'assets')).isDirectory()))
  const info = lstatSync(path)
  requireThat(info.isFile() && info.nlink === 1 && info.size <= 5_000_000)
  const asset = readFileSync(path)
  res.writeHead(200, {'Content-Type':types[extname(path)]})
  res.end(asset)
}

function json(res,status,value) {
  res.writeHead(status, {'Content-Type':'application/json; charset=utf-8'})
  res.end(JSON.stringify(value))
}

async function parse(req, fields) {
  const length = Number(req.headers['content-length'])
  requireThat(Number.isSafeInteger(length) && length > 0 && length <= MAX_INPUT)
  requireThat(!req.headers['transfer-encoding'] && !req.headers['content-encoding'])
  requireThat(/^application\/json(?:;\s*charset=utf-8)?$/i.test(req.headers['content-type'] ?? ''))
  const chunks = []
  for await (const chunk of req) chunks.push(chunk)
  const raw = new TextDecoder('utf-8',{fatal:true}).decode(Buffer.concat(chunks))
  // Only flat scalars from a restricted alphabet. Count separators before
  // parsing, so duplicate object keys cannot silently replace earlier ones.
  requireThat(!/[^a-zA-Z0-9_{}:," \t\r\n-]/.test(raw) &&
    raw.split(':',fields.length + 2).length === fields.length + 1)
  const body = JSON.parse(raw)
  requireThat(body && typeof body === 'object' && !Array.isArray(body) &&
    Object.keys(body).length === fields.length && fields.every(f=>Object.hasOwn(body,f)))
  return body
}

export function createLiveServer({now=Date.now, monotonic=()=>performance.now()}={}) {
  return service(now,monotonic,null)
}

// Never derive the permitted app origin from request headers, URL parameters,
// invites or forwarded headers. The optional relay is an independent process.
export function createRelayServer({appOrigin, now=Date.now, monotonic=()=>performance.now()}={}) {
  const app = new URL(appOrigin)
  requireThat(app.origin === appOrigin && (app.protocol === 'https:' ||
    (app.protocol === 'http:' && app.hostname === LOOPBACK && app.port && app.port !== '0')))
  return service(now,monotonic,appOrigin)
}

function service(now,monotonic,appOrigin) {
  const relay = appOrigin !== null
  const state = coordinator(relay)
  const calls = bucket(512,200)
  // Never revive a room when wall time jumps backwards.
  let last = now(), tick = monotonic()
  const time = () => {
    const current = monotonic()
    last = Math.max(last + Math.max(0,current - tick),now())
    tick = current
    return Math.floor(last)
  }
  const server = createServer({maxHeaderSize:8192,headersTimeout:5000,
    requestTimeout:8000,connectionsCheckingInterval:1000},async (req,res) => {
    res.setHeader('Cache-Control','no-store')
    res.setHeader('X-Content-Type-Options','nosniff')
    res.setHeader('Referrer-Policy','no-referrer')
    res.setHeader('Cross-Origin-Resource-Policy','same-origin')
    res.setHeader('Cross-Origin-Opener-Policy','same-origin')
    res.setHeader('X-Frame-Options','DENY')
    res.setHeader('Permissions-Policy','camera=(), microphone=(), geolocation=(), display-capture=()')
    res.setHeader('Content-Security-Policy',"default-src 'none'; script-src 'self'; style-src 'self'; font-src 'self'; img-src 'self' data:; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'")
    try {
      const host = LOOPBACK + ':' + req.socket.localPort
      requireThat(req.socket.localAddress === LOOPBACK && req.socket.remoteAddress === LOOPBACK &&
        req.headers.host === host && !req.headers.cookie && !req.headers.upgrade,'denied')
      for (const h of ['host','origin','authorization','content-type']) {
        requireThat((req.headersDistinct[h]?.length ?? 0) <= 1,'denied')
      }
      calls(time())
      if (!relay && req.method === 'GET' && !req.headers.authorization) {
        requireThat(!req.headers['content-length'] && !req.headers['transfer-encoding'])
        return serveAsset(req,res)
      }
      const op = req.url.slice(5)
      requireThat(req.url.startsWith('/api/') && Object.hasOwn(routes,op))
      if (relay) {
        requireThat(appOrigin !== 'http://' + host && req.headers.origin === appOrigin &&
          !req.headersDistinct.cookie,'denied')
        res.setHeader('Vary','Origin')
        if (req.method === 'OPTIONS') {
          requireThat(!req.headersDistinct.authorization && !req.headers['transfer-encoding'] &&
            (!req.headers['content-length'] || req.headers['content-length'] === '0') &&
            req.headers['access-control-request-method'] === 'POST','denied')
          const requested = (req.headers['access-control-request-headers'] ?? '')
            .toLowerCase().split(',').map(h=>h.trim())
          requireThat(requested.includes('content-type') &&
            requested.every(h=>h === 'content-type' || h === 'authorization'),'denied')
          res.writeHead(204, {
            'Access-Control-Allow-Origin':appOrigin,
            'Access-Control-Allow-Methods':'POST',
            'Access-Control-Allow-Headers':'Authorization, Content-Type',
            'Access-Control-Max-Age':'120',
          })
          return res.end()
        }
        requireThat(req.method === 'POST')
        res.setHeader('Access-Control-Allow-Origin',appOrigin)
      } else {
        requireThat(req.method === 'POST')
        requireThat(req.headers.origin === 'http://' + host &&
          (!req.headers['sec-fetch-site'] || req.headers['sec-fetch-site'] === 'same-origin'),'denied')
      }
      const auth = req.headers.authorization
      const token = auth?.startsWith('Bearer ') ? auth.slice(7) : ''
      requireThat(op === 'create' || op === 'join' ? auth === undefined : identifier(token),'denied')
      const body = await parse(req,routes[op])
      json(res,200,state.request(op,body,token,time()))
    } catch (e) {
      if (res.headersSent || res.destroyed) return
      const error = Object.hasOwn(errors,e.message) ? e.message : 'invalid'
      res.setHeader('Connection','close')
      json(res,errors[error],{error})
    }
  })
  server.maxConnections = 48
  server.maxRequestsPerSocket = 250
  server.setTimeout(10_000)
  server.on('checkContinue',(_,res)=>res.writeHead(417,{Connection:'close'}).end())
  const timer = setInterval(()=>state.sweep(time()),1000).unref()
  server.once('close',()=>{clearInterval(timer);state.clear()})
  return server
}

if (import.meta.main) {
  const args = process.argv.slice(2)
  if (args.length && (args.length !== 2 || args[0] !== '--port' ||
      !/^\d{1,5}$/.test(args[1]) || Number(args[1]) > 65535)) {
    console.error('Usage: node scripts/live-server.mjs [--port 0..65535]')
    process.exit(2)
  }
  const server = createLiveServer()
  server.on('error',()=>{console.error('Cannot open the local room service.');process.exit(1)})
  server.listen(Number(args[1] ?? 4317), LOOPBACK,()=>console.log('http://' + LOOPBACK + ':' + server.address().port))
}
