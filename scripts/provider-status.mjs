// A local owner may ask a known installation about its existing login. This
// entry point is not IPC: no rooms, managed sessions, prompts, tools or BYOK.
import { spawnSync } from 'node:child_process'
import { accessSync, closeSync, constants, fstatSync, lstatSync, mkdtempSync,
  openSync, readSync, realpathSync, rmSync } from 'node:fs'
import { userInfo } from 'node:os'
import { basename, dirname, isAbsolute, join, normalize } from 'node:path'

// Only the status output contract is pinned here. A matching version string
// is not a signature check and cannot authorize a model invocation.
const contracts = new Map([
  ['codex', {
    versions: ['0.170.0', '0.172.0-alpha.2'],
    pattern: /^codex-cli (\d{1,5}\.\d{1,5}\.\d{1,5}(?:-(?:alpha|beta|rc)\.\d{1,5})?)\r?\n?$/u,
    args: ['login', 'status'],
    parse(text, exit, stdout) {
      if (stdout) return null
      if (exit === 0 && /^Logged in using ChatGPT\r?\n?$/u.test(text)) return 'login_reported'
      if (exit === 1 && /^Not logged in\r?\n?$/u.test(text)) return 'sign_in_required'
      return null
    },
  }],
  ['claude', {
    versions: ['2.1.318'],
    pattern: /^(\d{1,5}\.\d{1,5}\.\d{1,5}) \(Claude Code\)\r?\n?$/u,
    args: ['auth', 'status'],
    parse(text, exit, stdout) {
      if (!stdout) return null
      // Accept only a flat object with unique, unescaped ASCII field names.
      // Never forward the profile, account details, paths or raw diagnostics.
      try {
        const data = JSON.parse(text)
        if (!data || typeof data !== 'object' || Array.isArray(data)) return null
        const keys = Object.keys(data)
        if (keys.length > 32 || !keys.every(k => /^[a-zA-Z][a-zA-Z0-9_]*$/.test(k)) ||
            keys.some(k => data[k] !== null && typeof data[k] === 'object') ||
            !Object.hasOwn(data, 'loggedIn') || !Object.hasOwn(data, 'authMethod')) return null
        // JSON.parse alone loses duplicate properties. Count raw field
        // delimiters outside strings, including keys expressed via escapes.
        const fields = text.match(/"(?:[^"\\]|\\.)*"\s*:/gu) ?? []
        if (fields.length !== keys.length || fields.some(key => key.includes('\\'))) return null
        if (exit === 0 && data.loggedIn === true && data.authMethod === 'claude.ai') return 'login_reported'
        if (exit === 1 && data.loggedIn === false && data.authMethod === 'none') return 'sign_in_required'
      } catch { /* reject noisy or malformed JSON */ }
      return null
    },
  }],
  ['agy', {
    versions: ['1.5.28'],
    pattern: /^(?:agy (?:version )?v?)?(\d{1,5}\.\d{1,5}\.\d{1,5})\r?\n?$/u,
    args: ['login', '--status'],
    // This vendor documents the exit code, not a stable text schema.
    parse: (_, exit) => exit === 0 ? 'login_reported' : exit === 1 ? 'sign_in_required' : null,
  }],
  // Account inventory is neither an active provider nor a login check. Do
  // not invoke it or accept arbitrary custom ACP executables.
  ['opencode', null],
  ['acp', null],
])

export function trustedFile(path, provider) {
  if (!isAbsolute(path) || normalize(path) !== path || basename(path) !== provider ||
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

function query(path, contract, cwd, home, versionOnly) {
  const args = versionOnly ? ['--version'] : contract.args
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
    const text = new TextDecoder('utf-8', { fatal: true }).decode(proc.stdout.length ? proc.stdout : proc.stderr)
    if (versionOnly) return proc.status === 0 ? contract.pattern.exec(text)?.[1] ?? null : null
    return contract.parse(text, proc.status, proc.stdout.length > 0)
  } finally {
    proc.stdout?.fill(0)
    proc.stderr?.fill(0)
  }
}

export function checkStatus(args) {
  const provider = contracts.has(args[0]) ? args[0] : 'unknown'
  const result = (auth, version = null) => ({ provider, version, auth, representative: 'blocked' })
  const contract = contracts.get(provider)
  if (provider === 'unknown' || provider === 'acp') return result('unsupported')
  if (args.length === 1) return result('not_checked')
  const preflight = args[3] === '--preflight'
  if (args.length !== 4 || args[1] !== '--executable' ||
      (!preflight && (args[3] !== '--check-existing-login' || !contract)) ||
      !['linux', 'darwin'].includes(process.platform)) return result('unsupported')
  const executable = args[2]
  let work
  try {
    const file = trustedFile(executable, provider)
    if (!file) return result('unsupported')
    if (preflight) return { ...result('not_checked'), executable: 'native_candidate' }
    // Do not inherit a project-supplied temporary path or reuse a directory
    // that the version check had a chance to populate.
    work = mkdtempSync(join(realpathSync('/tmp'), 'pigeon-check-'))
    const versionDir = mkdtempSync(join(work, 'version-'))
    const home = userInfo().homedir
    if (!isAbsolute(home)) return result('unavailable')
    const version = query(executable, contract, versionDir, versionDir, true)
    if (!version || trustedFile(executable, provider) !== file) return result('unknown')
    if (!contract.versions.includes(version)) return result('unsupported', version)
    const statusDir = mkdtempSync(join(work, 'status-'))
    const status = query(executable, contract, statusDir, home, false)
    if (trustedFile(executable, provider) !== file) return result('unknown')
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
