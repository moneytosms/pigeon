// Offline consistency check for redacted operator observations. Never opens a
// network connection or attests that a run occurred on independent hardware.
import { readFileSync } from 'node:fs';
import { parseArgs } from 'node:util';
import { pathToFileURL } from 'node:url';

const checks = [
  'ownerApproval', 'denialBeforeAdmission', 'singleUseAfterRestart',
  'twoWayChat', 'retryStoredOnce', 'signedReceipt', 'staleLeaseDenied',
  'revokedAfterRestart', 'expiryPurged', 'forcedRelayNoDirectRoute',
  'relayOutageReported', 'providerOff',
];
const thirdPartyChecks = ['offlineCatchup', 'noHistoryBeforeAdmission', 'partitionRecovery'];

function requireThat(ok, label) {
  if (!ok) throw new Error(label);
}
function sameKeys(record, keys, label) {
  requireThat(record && typeof record === 'object' && !Array.isArray(record)
    && Object.keys(record).length === keys.length
    && keys.every(key => Object.hasOwn(record, key)), label);
}

export function blank(count) {
  requireThat(count === 2 || count === 3, 'expect two or three hosts');
  return {
    revision: '', trial: '',
    hosts: Array.from({ length: count }, (_, i) => ({
      participant: ['owner', 'guest1', 'guest2'][i],
      system: '', network: '', independentHost: false,
      direct: null, relay: null,
    })),
    observed: Object.fromEntries([...checks, ...(count === 3 ? thirdPartyChecks : [])]
      .map(check => [check, false])),
  };
}

export function validate(data, count, revision) {
  const template = blank(count);
  sameKeys(data, Object.keys(template), 'unknown or missing report fields');
  requireThat(typeof revision === 'string' && /^[0-9a-f]{40}$/.test(revision)
    && revision !== '0'.repeat(40) && data.revision === revision, 'build revision mismatch');
  requireThat(typeof data.trial === 'string' && /^[0-9a-f]{16}$/.test(data.trial), 'invalid trial label');
  requireThat(Array.isArray(data.hosts) && data.hosts.length === count, 'wrong participant count');
  const networks = new Set();
  for (const [i, host] of data.hosts.entries()) {
    sameKeys(host, Object.keys(template.hosts[i]), 'unknown or missing participant fields');
    requireThat(host.participant === template.hosts[i].participant && host.independentHost === true,
      'missing independent host declaration or unexpected participant');
    requireThat(['linux', 'macos'].includes(host.system), 'unsupported system');
    requireThat(['A','B','C'].includes(host.network), 'use only redacted network labels');
    networks.add(host.network);
    for (const mode of ['direct', 'relay']) {
      const result = host[mode];
      sameKeys(result, ['samples','p50ms','p95ms','lost','duplicates'], 'missing or unknown route measurements');
      requireThat(Number.isSafeInteger(result.samples) && result.samples >= 20
        && Number.isFinite(result.p50ms) && result.p50ms > 0 && Number.isFinite(result.p95ms)
        && result.p95ms >= result.p50ms && result.lost === 0 && result.duplicates === 0,
      'incomplete route measurements or delivery failure');
    }
  }
  requireThat(networks.size >= 2, 'need different networks');
  const expected = Object.keys(template.observed);
  sameKeys(data.observed, expected, 'unexpected or missing observations');
  for (const check of expected) requireThat(data.observed[check] === true, 'not observed: ' + check);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    const {values, positionals} = parseArgs({
      options: { template: {type:'boolean'}, hosts: {type:'string'}, revision: {type:'string'} },
      allowPositionals: true,
    });
    const count = Number(values.hosts);
    if (values.template && !positionals.length && !values.revision) {
      console.log(JSON.stringify(blank(count), null, 2));
    } else {
      requireThat(!values.template && positionals.length === 1, 'supply one local operator report');
      const data = readFileSync(positionals[0]);
      requireThat(data.length < 16384, 'oversized report');
      let report;
      try { report = JSON.parse(data); } catch { throw new Error('invalid JSON'); }
      validate(report, count, values.revision);
      console.log('Operator checklist consistent. Independent review still required; this is not proof of a field trial.');
    }
  } catch (error) {
    // Do not echo paths, raw JSON or arbitrary command-line input.
    console.error(error.code ? 'Cannot read report or options.' : error.message);
    process.exitCode = 1;
  }
}
