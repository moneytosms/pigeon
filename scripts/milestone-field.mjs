// Offline validation only. A complete form is not evidence that a trial occurred.
import { createHash } from 'node:crypto'
import { closeSync, constants, fstatSync, openSync, readSync } from 'node:fs'
import { join } from 'node:path'
import { pathToFileURL } from 'node:url'

const providers = ['claude', 'codex', 'opencode', 'agy']
const checks = ['namedChat', 'hostApproval', 'reconnect', 'guestRemoval', 'desktopComposer', 'leanComposer', 'privateDashboard', 'trustedReply', 'pauseStopsReply']
const providerChecks = ['readiness', 'projectAnswer', 'writeRefused', 'outsideReadRefused', 'sessionUnchanged', 'ownerApproval']
const device = (surface, network) => ({ surface, network, system: null, packageSha256: null })
const flags = names => Object.fromEntries(names.map(key => [key, null]))
export function template() {
  return { revision: null, devices: [device('desktop', 'A'), device('lean', 'B')],
    checks: flags(checks), providers: Object.fromEntries(providers.map(id => [id, { version: null, ...flags(providerChecks) }])) }
}
function matchKeys(actual, expected) {
  return actual && !Array.isArray(actual) && typeof actual === 'object'
    && Object.keys(actual).length === Object.keys(expected).length
    && Object.keys(expected).every(k => Object.hasOwn(actual, k))
}
function validHash(s, n) { return typeof s === 'string' && s.length === n && /^[a-f0-9]+$/.test(s) && /[1-9a-f]/.test(s) }
// Read a bounded regular file without following links. Never extract an archive.
function consume(file, limit, handle) {
  const fd = openSync(file, constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK)
  try {
    const info = fstatSync(fd)
    if (!info.isFile() || info.size > limit) throw new Error('Unexpected candidate file.')
    const buffer = Buffer.alloc(Math.min(64 * 1024, limit + 1))
    let total = 0
    for (;;) {
      const bytes = readSync(fd, buffer, 0, buffer.length, null)
      if (!bytes) break
      if ((total += bytes) > limit) throw new Error('Unexpected candidate file.')
      handle(buffer.subarray(0, bytes))
    }
    if (total !== info.size) throw new Error('Candidate file changed while reading.')
  } finally { closeSync(fd) }
}
function readSmall(file, limit) {
  const chunks = []
  consume(file, limit, chunk => chunks.push(Buffer.from(chunk)))
  return Buffer.concat(chunks).toString('utf8')
}
function verifyPackage(dir, revision, surface) {
  const m = JSON.parse(readSmall(join(dir, 'candidate-build.json'), 4096))
  if (!matchKeys(m, { version: 0, revision: '', packages: {} }) || m.version !== 1 || m.revision !== revision) {
    throw new Error('Build manifest revision or schema does not match.')
  }
  if (!matchKeys(m.packages, { lean: {}, desktop: {} }) && !matchKeys(m.packages, { lean: {} })) {
    throw new Error('Unknown package layout.')
  }
  if (!Object.hasOwn(m.packages, surface)) throw new Error('Requested package missing.')
  const p = m.packages[surface]
  if (!matchKeys(p, { archive: '', sha256: '' }) || typeof p.archive !== 'string' || !validHash(p.sha256, 64)) {
    throw new Error('Package entry invalid.')
  }
  const name = /^pigeon-(desktop|lean)-(linux|macos)-(arm64|x64)\.zip$/.exec(p.archive)
  if (!name || name[0] !== p.archive || name[1] !== surface) throw new Error('Unexpected archive name.')
  const sidecar = readSmall(join(dir, p.archive + '.sha256'), 512)
  if (sidecar.trimEnd() !== p.sha256 + '  ' + p.archive) throw new Error('Checksum sidecar does not match.')
  const hash = createHash('sha256')
  consume(join(dir, p.archive), 256 * 1024 * 1024, bytes => hash.update(bytes))
  if (hash.digest('hex') !== p.sha256) throw new Error('Archive does not match its checksum.')
  return { system: name[2], packageSha256: p.sha256 }
}
export function prepare(revision, desktop, lean) {
  if (!validHash(revision, 40)) throw new Error('A full build revision is required.')
  const report = template()
  report.revision = revision
  for (const [index, dir] of [desktop, lean].entries()) {
    const profile = report.devices[index]
    Object.assign(profile, verifyPackage(dir, revision, profile.surface))
  }
  return report
}
export function validate(report, expectedRevision) {
  const t = template()
  if (!matchKeys(report, t) || !validHash(expectedRevision, 40) || report.revision !== expectedRevision) throw new Error('Report schema or revision does not match.')
  if (!Array.isArray(report.devices) || report.devices.length !== 2) throw new Error('Two device entries are required.')
  for (const [i, d] of report.devices.entries()) {
    const shape = t.devices[i]
    if (!matchKeys(d, shape) || d.surface !== shape.surface || d.network !== shape.network
      || !['linux', 'macos'].includes(d.system) || !validHash(d.packageSha256, 64)) throw new Error('Device evidence is missing or has extra fields.')
  }
  if (!matchKeys(report.checks, t.checks)) throw new Error('Unknown or missing checks.')
  if (!matchKeys(report.providers, t.providers)) throw new Error('All four providers are required.')
  const pending = []
  const validateStatus = (value, name) => {
    if (value !== true && value !== false && value !== null) throw new Error('Use true, false, or null for checks.')
    if (value !== true) pending.push(name)
  }
  for (const c of checks) validateStatus(report.checks[c], c)
  for (const id of providers) {
    const actual = report.providers[id]
    if (!matchKeys(actual, t.providers[id]) || !(actual.version === null
      || (typeof actual.version === 'string' && /^\d{1,6}(\.\d{1,6}){1,3}([+-][a-z0-9.]{1,24})?$/i.test(actual.version)))) throw new Error('Provider version or fields invalid.')
    if (actual.version === null) pending.push(id + '.version')
    for (const c of providerChecks) validateStatus(actual[c], id + '.' + c)
  }
  return pending
}
if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [op, ...args] = process.argv.slice(2)
  const usage = 'Usage: node scripts/milestone-field.mjs --template | --prepare REVISION DESKTOP_DIR LEAN_DIR | --check FILE REVISION'
  try {
    if (op === '--template' && args.length === 0) console.log(JSON.stringify(template(), null, 2))
    else if (op === '--prepare' && args.length === 3) console.log(JSON.stringify(prepare(...args), null, 2))
    else if (op === '--check' && args.length === 2) {
      const missing = validate(JSON.parse(readSmall(args[0], 16384)), args[1])
      if (missing.length) {
        console.log('Not verified:', missing.join(', '))
        process.exitCode = 1
      } else console.log('Field report complete. Independent review required before release.')
    } else { console.error(usage); process.exitCode = 2 }
  } catch {
    // Do not echo names/paths or untrusted manifest values into terminal logs.
    console.error(op === '--prepare'
      ? 'Candidate verification failed. Check the build revision, manifest, archive and checksum.'
      : 'Field report could not be validated. Check schema, revision and values.')
    process.exitCode = 2
  }
}
