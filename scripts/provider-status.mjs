// A local owner may ask a known installation about its existing login. This
// entry point is not IPC: no rooms, managed sessions, prompts, tools or BYOK.
import { spawnSync } from 'node:child_process'
import { accessSync, closeSync, constants, fstatSync, lstatSync, mkdtempSync,
  openSync, readSync, realpathSync, rmSync } from 'node:fs'
import { userInfo } from 'node:os'
import { basename, dirname, isAbsolute, join, normalize } from 'node:path'

// Only the status output contract is pinned here. A matching version string
// is not a signature check and cannot authorize a model invocation.
const reviewed = new Set(['0.170.0', '0.172.0-alpha.2'])
const result = (auth, version = null) => ({
  provider: 'codex', version, auth, representative: 'blocked',
})

function trustedFile(path) {
  if (!isAbsolute(path) || normalize(path) !== path || basename(path) !== 'codex' ||
      path.length > 4096 || /[\x00-\x1f\x7f]/u.test(path) || realpathSync(path) !== path) return false
  const uid = process.getuid()
  // Reject shells, shims, symlinks, set-ID binaries and installations that
  // other accounts can replace. This is not code signing; owner trust required.
  let dir = dirname(path)
  for (;;) {
    const d = lstatSync(dir)
    if (!d.isDirectory() || ![0, uid].includes(d.uid) ||
        ((d.mode & 0o022) && !(d.mode & 0o1000))) return false
    if (dir === dirname(dir)) break
    dir = dirname(dir)
  }
  accessSync(path, constants.X_OK)
  const fd = openSync(path, constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK)
  try {
    const s = fstatSync(fd)
    if (!s.isFile() || ![0, uid].includes(s.uid) || (s.mode & 0o6022)) return false
    const magic = Buffer.alloc(4)
    if (readSync(fd, magic, 0, 4, 0) !== 4) return false
    const header = magic.toString('hex')
    if (process.platform === 'linux' ? header !== '7f454c46'
      : !['cffaedfe','feedfacf','cafebabe','cafebabf'].includes(header)) return false
    return [s.dev, s.ino, s.size, s.ctimeMs, s.mtimeMs].join(':')
  } finally {
    closeSync(fd)
  }
}

function query(path, args, cwd, home) {
  const proc = spawnSync(path, args, {
    cwd, env: { PATH: '/usr/bin:/bin', HOME: home, LANG: 'C', NO_COLOR: '1' },
    stdio: ['ignore', 'pipe', 'pipe'], shell: false, timeout: 4000,
    killSignal: 'SIGKILL', maxBuffer: 4096, windowsHide: true,
  })
  try {
    if (proc.error || proc.signal || !proc.stdout || !proc.stderr ||
        proc.stdout.length + proc.stderr.length > 4096) return null
    // Do not join arbitrary output across streams or return raw output. Some
    // provider versions print login diagnostics on stderr instead of stdout.
    if (proc.stdout.length && proc.stderr.length) return null
    const text = (proc.stdout.length ? proc.stdout : proc.stderr).toString('utf8')
    if (args.length === 1 && proc.status === 0) {
      return /^codex-cli (\d{1,5}\.\d{1,5}\.\d{1,5}(?:-(?:alpha|beta|rc)\.\d{1,5})?)\r?\n?$/u.exec(text)?.[1] ?? null
    }
    if (proc.stdout.length || args.length !== 2) return null
    if (proc.status === 0 && /^Logged in using ChatGPT\r?\n?$/u.test(text)) return 'login_reported'
    if (proc.status === 1 && /^Not logged in\r?\n?$/u.test(text)) return 'sign_in_required'
    return null
  } finally {
    proc.stdout?.fill(0)
    proc.stderr?.fill(0)
  }
}

export function checkStatus(args) {
  if (args.length === 1 && args[0] === 'codex') return result('not_checked')
  if (args.length !== 4 || args[0] !== 'codex' || args[1] !== '--executable' ||
      args[3] !== '--check-existing-login' ||
      !['linux', 'darwin'].includes(process.platform)) return result('unsupported')
  const executable = args[2]
  let work
  try {
    const file = trustedFile(executable)
    if (!file) return result('unsupported')
    // Do not inherit a project-supplied temporary path or reuse a directory
    // that the version check had a chance to populate.
    work = mkdtempSync(join(realpathSync('/tmp'), 'pigeon-check-'))
    const versionDir = mkdtempSync(join(work, 'version-'))
    const home = userInfo().homedir
    if (!isAbsolute(home)) return result('unavailable')
    const version = query(executable, ['--version'], versionDir, versionDir)
    if (!version || trustedFile(executable) !== file) return result('unknown')
    if (!reviewed.has(version)) return result('unsupported', version)
    const statusDir = mkdtempSync(join(work, 'status-'))
    const status = query(executable, ['login', 'status'], statusDir, home)
    if (trustedFile(executable) !== file) return result('unknown')
    return result(status ?? 'unknown', version)
  } catch {
    return result('unavailable')
  } finally {
    if (work) {
      try { rmSync(work, { recursive: true, force: true }) } catch { /* suppress paths */ }
    }
  }
}

if (import.meta.main) {
  const report = checkStatus(process.argv.slice(2))
  console.log(JSON.stringify(report))
  process.exitCode = report.auth === 'login_reported' ? 0 : report.auth === 'not_checked' ? 2 : 1
}
