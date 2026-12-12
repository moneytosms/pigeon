import test from 'node:test'
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { mkdirSync, mkdtempSync, renameSync, rmSync, symlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { prepare, template, validate } from '../milestone-field.mjs'
const revision = 'a'.repeat(40)
function report() {
  const r = template(); r.revision = revision
  for (const d of r.devices) { d.system = 'linux'; d.packageSha256 = 'b'.repeat(64) }
  return r
}
test('An empty field checklist is incomplete, not passing proof', () => {
  assert.ok(validate(report(), revision).includes('codex.projectAnswer'))
  const r = report()
  for (const key of Object.keys(r.checks)) r.checks[key] = true
  for (const p of Object.values(r.providers)) for (const key of Object.keys(p)) p[key] = key === 'version' ? '1.2.3' : true
  assert.deepEqual(validate(r, revision), [])
})
test('Disallow secrets in arbitrary fields, metadata aliases and wrong commit', () => {
  const r = report()
  assert.throws(() => validate(r, 'c'.repeat(40)))
  assert.throws(() => validate({...r, credentials: 'sample'}, revision))
  r.devices[1].network = 'A'
  assert.throws(() => validate(r, revision))
})

const makeCandidate = (dir, system, flavor, content) => {
  const archive = 'pigeon-' + flavor + '-' + system + '-arm64.zip'
  const file = join(dir, archive)
  const sha256 = createHash('sha256').update(content).digest('hex')
  writeFileSync(file, content)
  writeFileSync(file + '.sha256', sha256 + '  ' + archive + '\n')
  return { archive, sha256 }
}
function operatorFixtures(fn) {
  const root = mkdtempSync(join(tmpdir(), 'pigeon-field-fixture-'))
  try {
    const desktopDir = join(root, 'desktop')
    const leanDir = join(root, 'lean')
    for (const d of [desktopDir, leanDir]) mkdirSync(d)
    const macDesktop = makeCandidate(desktopDir, 'macos', 'desktop', 'mac desktop fixture')
    const macLean = makeCandidate(desktopDir, 'macos', 'lean', 'mac lean fixture')
    const linuxLean = makeCandidate(leanDir, 'linux', 'lean', 'linux lean fixture')
    const manifests = (dir, packages, sha = revision) =>
      writeFileSync(join(dir, 'candidate-build.json'), JSON.stringify({ version: 1, revision: sha, packages }))
    manifests(desktopDir, { desktop: macDesktop, lean: macLean })
    manifests(leanDir, { lean: linuxLean })
    fn({ desktopDir, leanDir, macDesktop, linuxLean, manifests })
  } finally { rmSync(root, { recursive: true, force: true }) }
}
test('Preflight pins the actual desktop and lean bytes and leaves every observation blank', () => {
  operatorFixtures(({ desktopDir, leanDir, macDesktop, linuxLean }) => {
    const r = prepare(revision, desktopDir, leanDir)
    assert.deepEqual(r.devices, [
      { surface: 'desktop', network: 'A', system: 'macos', packageSha256: macDesktop.sha256 },
      { surface: 'lean', network: 'B', system: 'linux', packageSha256: linuxLean.sha256 },
    ])
    assert.deepEqual(r.checks, template().checks)
    assert.deepEqual(r.providers, template().providers)
    assert.ok(validate(r, revision).includes('namedChat'))
  })
})
test('Preflight rejects changed bytes, sidecars, revision and wrong packages', () => {
  operatorFixtures(({ desktopDir, leanDir, linuxLean, manifests }) => {
    assert.throws(() => prepare(revision, leanDir, desktopDir), /Requested package missing/)
    const zip = join(leanDir, linuxLean.archive)
    writeFileSync(zip + '.sha256', 'x')
    assert.throws(() => prepare(revision, desktopDir, leanDir), /sidecar/)
    writeFileSync(zip + '.sha256', linuxLean.sha256 + '  ' + linuxLean.archive + '\n')
    writeFileSync(zip, 'modified')
    assert.throws(() => prepare(revision, desktopDir, leanDir), /Archive does not match/)
    manifests(leanDir, { lean: linuxLean }, 'b'.repeat(40))
    assert.throws(() => prepare(revision, desktopDir, leanDir), /Build manifest revision/)
  })
})
test('Preflight refuses a linked ZIP or a path in a manifest', () => {
  operatorFixtures(({ desktopDir, leanDir, linuxLean, manifests }) => {
    const zip = join(leanDir, linuxLean.archive)
    renameSync(zip, zip + '.target')
    symlinkSync(zip + '.target', zip)
    assert.throws(() => prepare(revision, desktopDir, leanDir))
    manifests(leanDir, { lean: { ...linuxLean, archive: '../' + linuxLean.archive } })
    assert.throws(() => prepare(revision, desktopDir, leanDir), /Unexpected archive name/)
  })
})
