// Offline validation only. A complete form is not evidence that a trial occurred.
import { readFileSync } from 'node:fs'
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
  const [op, file, rev, ...extra] = process.argv.slice(2)
  if (op === '--template' && !file && !rev) console.log(JSON.stringify(template(), null, 2))
  else if (op === '--check' && file && rev && !extra.length) {
    try {
      const bytes = readFileSync(file)
      if (bytes.length > 16384) throw new Error('Oversized report.')
      const missing = validate(JSON.parse(bytes.toString()), rev)
      if (missing.length) {
        console.log('Not verified:', missing.join(', '))
        process.exitCode = 1
      } else console.log('Field report complete. Independent review required before release.')
    } catch { console.error('Field report could not be validated. Check schema, revision and values.'); process.exitCode = 2 }
  } else { console.error('Usage: node scripts/milestone-field.mjs --template | --check FILE REVISION'); process.exitCode = 2 }
}
