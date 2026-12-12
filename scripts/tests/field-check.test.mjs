import assert from 'node:assert/strict';
import { test } from 'node:test';
import { blank, validate } from '../field-check.mjs';

const revision = 'a'.repeat(40);
function synthetic(count) {
  const report = blank(count);
  report.revision = revision;
  report.trial = 'a1b2c3d4e5f6a1b2';
  report.hosts.forEach((host, i) => {
    host.system = i === 0 ? 'linux' : 'macos';
    host.network = i === 0 ? 'A' : 'B';
    host.independentHost = true;
    for (const key of ['direct', 'relay']) {
      host[key] = {samples: 20, p50ms: 15, p95ms: 22, lost: 0, duplicates: 0};
    }
  });
  for (const key of Object.keys(report.observed)) report.observed[key] = true;
  return report;
}

test('blank records block until observed, independent of CI success', () => {
  for (const count of [2, 3]) {
    assert.throws(() => validate(blank(count), count, revision));
    const report = synthetic(count);
    validate(report, count, revision);
    for (const name of Object.keys(report.observed)) {
      const missing = structuredClone(report);
      missing.observed[name] = false;
      assert.throws(() => validate(missing, count, revision));
    }
  }
});
test('two operators cannot satisfy the three-host checklist', () => {
  assert.throws(() => validate(synthetic(2), 3, revision));
  assert.throws(() => validate(synthetic(3), 3, 'b'.repeat(40)));
  for (const change of [
    r => { r.hosts[2].participant = 'guest1'; },
    r => { r.hosts[0].network = 'B'; },
    r => { r.hosts[0].independentHost = false; },
    r => { r.hosts[1].direct.samples = 1; },
    r => { r.hosts[1].direct.lost = 1; },
    r => { r.hosts[2].relay.duplicates = 1; },
    r => { r.hosts[0].relay.p95ms = 1; },
    r => { r.hosts[0].relay.p95ms = Infinity; },
    r => { r.hosts[0].address = 'not permitted'; },
    r => { r.notes = 'not permitted'; },
  ]) {
    const report = synthetic(3);
    change(report);
    assert.throws(() => validate(report, 3, revision));
  }
});
